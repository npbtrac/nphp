//! The `mysqli_result` class and its functions (php-src's
//! `php_mysqli_fetch_into_hash()`, `mysqli_fetch_*()`,
//! `mysqli_result_iterator.c`), mysqlnd's buffered and unbuffered result
//! sets (`mysqlnd_result.c`), and `mysqli_warning` (`mysqli_warning.c`).

use std::cell::RefCell;
use std::rc::Rc;

use nphp_ext_api::{
    ArrayKey, DiagnosticLevel, IterationCursor, NativeContext, NativeContextShortcut, NativeError,
    NativeResult, ObjectHandle, PhpArray, PhpString, PhpValue,
};
use nphp_mysqlnd::mysql_protocol::{
    self, CellValue, CommandFailed, ConnectionState, ErrorInfo, FieldInfo,
};

use crate::link_function::{STORE_RESULT, USE_RESULT, send_link_query};
use crate::mysqli_object::{
    MysqliCall, ObjectStatus, REPORT_ERROR, REPORT_INDEX, ResourceData, ResourceDataCopy,
    SharedLink, WarningEntry, convert_cell_value, convert_unsigned_count, fetch_link_resource,
    fetch_object_resource, fetch_result_resource, read_report_mode, report_index_use,
    report_link_error, store_object_slot, update_object_slot,
};
use crate::statement_function::StatementState;

/// `MYSQLI_ASSOC`, `MYSQLI_NUM` and `MYSQLI_BOTH`.
pub const FETCH_ASSOC: i64 = 1;
pub const FETCH_NUM: i64 = 2;
pub const FETCH_BOTH: i64 = 3;

/// Where a result's rows come from.
pub enum RowSource {
    /// Read into memory (`store_result()`, `get_result()`): mysqlnd's
    /// `current_row` counts the rows fetched, `row_count + 1` past the end.
    Buffered {
        row_items: Vec<Vec<CellValue>>,
        current_row: usize,
    },
    /// Read from the line as they are fetched (`use_result()`).
    Unbuffered {
        shared_link: SharedLink,
        row_count: u64,
        is_eof_reached: bool,
        /// The binary protocol (a statement's rows).
        is_binary: bool,
    },
}

/// A result set (php-src's `MYSQLND_RES`).
pub struct ResultState {
    pub field_items: Vec<FieldInfo>,
    pub row_source: RowSource,
    /// `meta->current_field`.
    pub current_field: usize,
    /// The byte lengths of the last row fetched.
    pub last_lengths: Option<Vec<usize>>,
    /// `result->conn`: the link whose errors a fetch reports.
    pub owner_link: Option<SharedLink>,
}

impl Drop for ResultState {
    fn drop(&mut self) {
        self.skip_unread_rows();
    }
}

impl ResultState {
    pub fn create_buffered(
        field_items: Vec<FieldInfo>,
        row_items: Vec<Vec<CellValue>>,
        owner_link: Option<SharedLink>,
    ) -> Self {
        Self {
            field_items,
            row_source: RowSource::Buffered {
                row_items,
                current_row: 0,
            },
            current_field: 0,
            last_lengths: None,
            owner_link,
        }
    }

    pub fn create_unbuffered(field_items: Vec<FieldInfo>, shared_link: SharedLink) -> Self {
        Self {
            field_items,
            row_source: RowSource::Unbuffered {
                shared_link: shared_link.clone(),
                row_count: 0,
                is_eof_reached: false,
                is_binary: false,
            },
            current_field: 0,
            last_lengths: None,
            owner_link: Some(shared_link),
        }
    }

    pub fn is_unbuffered(&self) -> bool {
        matches!(self.row_source, RowSource::Unbuffered { .. })
    }

    pub fn is_eof_reached(&self) -> bool {
        match &self.row_source {
            RowSource::Unbuffered { is_eof_reached, .. } => *is_eof_reached,
            RowSource::Buffered { .. } => true,
        }
    }

    /// `mysql_num_rows()`.
    pub fn get_row_count(&self) -> u64 {
        match &self.row_source {
            RowSource::Buffered { row_items, .. } => row_items.len() as u64,
            RowSource::Unbuffered { row_count, .. } => *row_count,
        }
    }

    /// `mysql_fetch_lengths()`.
    pub fn read_lengths(&self) -> Option<Vec<usize>> {
        match &self.row_source {
            RowSource::Buffered {
                row_items,
                current_row,
            } => {
                if *current_row == 0 || *current_row > row_items.len() {
                    None
                } else {
                    Some(measure_row_lengths(&row_items[*current_row - 1]))
                }
            }
            RowSource::Unbuffered { .. } => self.last_lengths.clone(),
        }
    }

    /// `mysql_data_seek()`.
    pub fn seek_row(&mut self, row_offset: usize) {
        if let RowSource::Buffered { current_row, .. } = &mut self.row_source {
            *current_row = row_offset;
        }
    }

    /// mysqlnd's `fetch_row`: the next row, `None` past the last one,
    /// `Err` when reading it failed (the link's error).
    pub fn fetch_next_row(&mut self) -> Result<Option<Vec<CellValue>>, CommandFailed> {
        match &mut self.row_source {
            RowSource::Buffered {
                row_items,
                current_row,
            } => {
                if *current_row < row_items.len() {
                    let row_cells = row_items[*current_row].clone();
                    *current_row += 1;
                    Ok(Some(row_cells))
                } else {
                    *current_row = row_items.len() + 1;
                    Ok(None)
                }
            }
            RowSource::Unbuffered {
                shared_link,
                row_count,
                is_eof_reached,
                is_binary,
            } => {
                if *is_eof_reached {
                    return Ok(None);
                }
                let mut link_state = shared_link.borrow_mut();
                let Some(mysql_session) = link_state
                    .client_handle
                    .as_mut()
                    .and_then(|client_handle| client_handle.mysql_session.as_mut())
                else {
                    return Err(CommandFailed);
                };
                match mysql_session.read_row_packet()? {
                    Some(row_packet) => {
                        let decoded_row = if *is_binary {
                            mysql_protocol::decode_binary_row(&row_packet, &self.field_items)
                        } else {
                            mysql_session.decode_text_row(&row_packet, &self.field_items)
                        };
                        let Some(row_cells) = decoded_row else {
                            mysql_session.error_info = ErrorInfo::create_client_error(
                                mysql_protocol::CR_MALFORMED_PACKET,
                                "Malformed packet",
                            );
                            return Err(CommandFailed);
                        };
                        *row_count += 1;
                        self.last_lengths = Some(measure_row_lengths(&row_cells));
                        Ok(Some(row_cells))
                    }
                    None => {
                        *is_eof_reached = true;
                        mysql_session.affected_rows = Some(*row_count);
                        Ok(None)
                    }
                }
            }
        }
    }

    /// Reads the rest of an unbuffered result off the line (php-src's
    /// `skip_result()`, which freeing the result runs).
    pub fn skip_unread_rows(&mut self) {
        if let RowSource::Unbuffered {
            shared_link,
            is_eof_reached,
            ..
        } = &mut self.row_source
            && !*is_eof_reached
        {
            *is_eof_reached = true;
            if let Ok(mut link_state) = shared_link.try_borrow_mut()
                && let Some(mysql_session) = link_state
                    .client_handle
                    .as_mut()
                    .and_then(|client_handle| client_handle.mysql_session.as_mut())
                && mysql_session.connection_state == ConnectionState::FetchingData
            {
                let _ = mysql_session.skip_rows();
            }
        }
    }
}

/// The byte length of each value of a row as the text protocol sends it.
fn measure_row_lengths(row_cells: &[CellValue]) -> Vec<usize> {
    row_cells
        .iter()
        .map(|cell_value| match cell_value {
            CellValue::Null => 0,
            CellValue::Int(int_value) => int_value.to_string().len(),
            CellValue::Float(float_value) => float_value.to_string().len(),
            CellValue::Bytes(byte_value) => byte_value.len(),
        })
        .collect()
}

/// A new `mysqli_result` object over a result (`MYSQLI_RETVAL_RESOURCE`).
pub fn create_result_object(
    native_context: &mut dyn NativeContext,
    result_state: ResultState,
) -> Result<ObjectHandle, NativeError> {
    let result_object = native_context.create_bare_object("mysqli_result")?;
    store_object_slot(
        &result_object,
        ObjectStatus::Valid,
        ResourceData::Result(Rc::new(RefCell::new(result_state))),
    );
    Ok(result_object)
}

/// `mysqli_result::__construct()`.
pub fn run_result_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let this_object = native_context.get_this_object().ok_or_else(|| {
        NativeError::create_throw("Error", "Using $this when not in object context")
    })?;
    let PhpValue::Object(link_object) = native_context.read_argument(0).resolve_reference() else {
        return Ok(PhpValue::Null);
    };
    let result_mode = if native_context.is_argument_passed(1) {
        native_context.read_int_argument(1)
    } else {
        STORE_RESULT
    };
    let (_, shared_link) = fetch_link_resource(&link_object, ObjectStatus::Valid)?;
    let result_state = match result_mode {
        STORE_RESULT => crate::link_function::store_link_result(&shared_link),
        USE_RESULT => crate::link_function::use_link_result(&shared_link),
        _ => {
            return Err(native_context.create_argument_error(
                "ValueError",
                2,
                "result_mode",
                "must be either MYSQLI_STORE_RESULT or MYSQLI_USE_RESULT",
            ));
        }
    };
    let Some(result_state) = result_state else {
        report_link_error(native_context, &shared_link)?;
        return Ok(PhpValue::Bool(false));
    };
    if read_report_mode(native_context) & REPORT_INDEX != 0 {
        let server_status = crate::link_function::run_on_session(&shared_link, |mysql_session| {
            mysql_session.server_status
        })
        .unwrap_or(0);
        report_index_use(native_context, b"from previous query", server_status)?;
    }
    store_object_slot(
        &this_object,
        ObjectStatus::Valid,
        ResourceData::Result(Rc::new(RefCell::new(result_state))),
    );
    Ok(PhpValue::Null)
}

/// php-src's `php_mysqli_fetch_into_hash_aux()`: the next row as an array
/// (`NUM`, `ASSOC` or both), null past the end, false on an error.
pub fn fetch_row_value(
    native_context: &mut dyn NativeContext,
    result_cell: &Rc<RefCell<ResultState>>,
    fetch_mode: i64,
) -> NativeResult {
    let owner_link = result_cell.borrow().owner_link.clone();
    if let Some(owner_link) = &owner_link
        && let Some(client_handle) = owner_link.borrow_mut().client_handle.as_mut()
    {
        client_handle.store_error_info(ErrorInfo::create_empty());
    }
    let fetch_result = result_cell.borrow_mut().fetch_next_row();
    let row_value = match fetch_result {
        Ok(Some(row_cells)) => {
            let result_state = result_cell.borrow();
            PhpValue::Array(make_row_array(
                &result_state.field_items,
                &row_cells,
                fetch_mode,
            ))
        }
        Ok(None) => PhpValue::Null,
        Err(CommandFailed) => PhpValue::Bool(false),
    };
    if read_report_mode(native_context) & REPORT_ERROR != 0
        && let Some(owner_link) = &owner_link
    {
        report_link_error(native_context, owner_link)?;
    }
    Ok(row_value)
}

/// php-src's `mysqlnd_res::fetch_into()`'s array: per column, its number
/// (if `NUM`), then its name (if `ASSOC`, a numeric name as an int key).
pub fn make_row_array(
    field_items: &[FieldInfo],
    row_cells: &[CellValue],
    fetch_mode: i64,
) -> PhpArray {
    let mut row_array = PhpArray::create_empty();
    for (field_index, (field_info, cell_value)) in field_items.iter().zip(row_cells).enumerate() {
        let php_value = convert_cell_value(cell_value);
        if fetch_mode & FETCH_NUM != 0 {
            let number_key = ArrayKey::Int(field_index as i64);
            if !row_array.contains_key(&number_key) {
                row_array.set_value(number_key, php_value.clone());
            }
        }
        if fetch_mode & FETCH_ASSOC != 0 {
            row_array.set_value(
                ArrayKey::create_from_string(PhpString::from(field_info.column_name.as_slice())),
                php_value,
            );
        }
    }
    row_array
}

/// The result of a call's `mysqli_result` object.
fn fetch_call_result(
    native_context: &mut dyn NativeContext,
) -> Result<(MysqliCall, Rc<RefCell<ResultState>>), NativeError> {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let result_cell = fetch_result_resource(&mysqli_call.target_object)?;
    Ok((mysqli_call, result_cell))
}

/// php-src's `php_mysqli_fetch_into_hash()` for the array functions.
fn fetch_into_array(
    native_context: &mut dyn NativeContext,
    fixed_mode: Option<i64>,
) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let fetch_mode = match fixed_mode {
        Some(fixed_mode) => fixed_mode,
        None if mysqli_call.is_passed(native_context, 0) => mysqli_call.read_int(native_context, 0),
        None => FETCH_BOTH,
    };
    let result_cell = fetch_result_resource(&mysqli_call.target_object)?;
    if !(FETCH_ASSOC..=FETCH_BOTH).contains(&fetch_mode) {
        return Err(mysqli_call.create_value_error(
            native_context,
            2,
            "mode",
            "must be one of MYSQLI_NUM, MYSQLI_ASSOC, or MYSQLI_BOTH",
        ));
    }
    fetch_row_value(native_context, &result_cell, fetch_mode)
}

/// `mysqli_fetch_array()`.
pub fn run_fetch_array(native_context: &mut dyn NativeContext) -> NativeResult {
    fetch_into_array(native_context, None)
}

/// `mysqli_fetch_assoc()`.
pub fn run_fetch_assoc(native_context: &mut dyn NativeContext) -> NativeResult {
    fetch_into_array(native_context, Some(FETCH_ASSOC))
}

/// `mysqli_fetch_row()`.
pub fn run_fetch_row(native_context: &mut dyn NativeContext) -> NativeResult {
    fetch_into_array(native_context, Some(FETCH_NUM))
}

/// `mysqli_fetch_object()`.
pub fn run_fetch_object(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let class_name = match mysqli_call.read_value(native_context, 0) {
        PhpValue::String(class_name) => class_name.convert_to_lossy_text(),
        _ => "stdClass".to_string(),
    };
    let constructor_arguments = match mysqli_call.read_value(native_context, 1) {
        PhpValue::Array(argument_array) => argument_array,
        _ => PhpArray::create_empty(),
    };
    let class_description = native_context
        .get_engine_inspector()
        .describe_class(class_name.as_bytes(), true)?;
    let Some(class_description) = class_description else {
        return Err(NativeError::create_type_error(format!(
            "{}(): Argument #{} ($class) must be a valid class name, {class_name} given",
            native_context.get_function_name(),
            mysqli_call.get_argument_number(2)
        )));
    };
    let declared_name = class_description.class_name.convert_to_lossy_text();
    if class_description.is_explicit_abstract
        || class_description.has_abstract_method
        || !matches!(
            class_description.class_kind,
            nphp_ext_api::ClassKind::PlainClass
        )
    {
        return Err(NativeError::create_throw(
            "Error",
            format!("Class {declared_name} cannot be instantiated"),
        ));
    }
    let result_cell = fetch_result_resource(&mysqli_call.target_object)?;
    let row_value = fetch_row_value(native_context, &result_cell, FETCH_ASSOC)?;
    let PhpValue::Array(row_array) = row_value else {
        return Ok(row_value);
    };
    let row_object = native_context.create_bare_object(&declared_name)?;
    let has_plain_properties = class_description.property_name_items.is_empty()
        && !class_description
            .method_name_items
            .iter()
            .any(|method_name| method_name.get_byte_slice().eq_ignore_ascii_case(b"__set"));
    for (row_key, row_cell) in row_array.iterate_entry_items() {
        let property_name = match row_key {
            ArrayKey::Int(int_key) => PhpString::from(int_key.to_string()),
            ArrayKey::String(string_key) => string_key,
        };
        if has_plain_properties {
            row_object.write_property(property_name, row_cell.clone());
        } else {
            native_context
                .get_engine_inspector()
                .write_scoped_property(
                    &row_object,
                    declared_name.as_bytes(),
                    property_name.get_byte_slice(),
                    row_cell.clone(),
                    false,
                )?;
        }
    }
    if class_description.constructor_name.is_some() {
        let mut argument_items = Vec::new();
        for (_, argument_value) in constructor_arguments.iterate_entry_items() {
            argument_items.push(argument_value.clone());
        }
        native_context.call_method(&row_object, "__construct", argument_items)?;
    } else if !constructor_arguments.is_empty() {
        return Err(mysqli_call.create_value_error(
            native_context,
            3,
            "constructor_args",
            &format!(
                "must be empty when the specified class ({declared_name}) does not have a constructor"
            ),
        ));
    }
    Ok(PhpValue::Object(row_object))
}

/// `mysqli_fetch_column()`.
pub fn run_fetch_column(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let column_number = if mysqli_call.is_passed(native_context, 0) {
        mysqli_call.read_int(native_context, 0)
    } else {
        0
    };
    let result_cell = fetch_result_resource(&mysqli_call.target_object)?;
    if column_number < 0 {
        return Err(mysqli_call.create_value_error(
            native_context,
            2,
            "column",
            "must be greater than or equal to 0",
        ));
    }
    if column_number as usize >= result_cell.borrow().field_items.len() {
        return Err(mysqli_call.create_value_error(
            native_context,
            2,
            "column",
            "must be less than the number of fields for this result set",
        ));
    }
    match fetch_row_value(native_context, &result_cell, FETCH_NUM)? {
        PhpValue::Array(row_array) => Ok(row_array
            .get_value(&ArrayKey::Int(column_number))
            .cloned()
            .unwrap_or(PhpValue::Null)),
        _ => Ok(PhpValue::Bool(false)),
    }
}

/// `mysqli_fetch_all()`.
pub fn run_fetch_all(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let fetch_mode = if mysqli_call.is_passed(native_context, 0) {
        mysqli_call.read_int(native_context, 0)
    } else {
        FETCH_NUM
    };
    let result_cell = fetch_result_resource(&mysqli_call.target_object)?;
    if fetch_mode == 0 || fetch_mode & !FETCH_BOTH != 0 {
        return Err(mysqli_call.create_value_error(
            native_context,
            2,
            "mode",
            "must be one of MYSQLI_NUM, MYSQLI_ASSOC, or MYSQLI_BOTH",
        ));
    }
    let mut all_rows = PhpArray::create_empty();
    while let PhpValue::Array(row_array) =
        fetch_row_value(native_context, &result_cell, fetch_mode)?
    {
        let _ = all_rows.push_value(PhpValue::Array(row_array));
    }
    Ok(PhpValue::Array(all_rows))
}

/// `mysqli_num_rows()`.
pub fn run_num_rows(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, result_cell) = fetch_call_result(native_context)?;
    let result_state = result_cell.borrow();
    if result_state.is_unbuffered() && !result_state.is_eof_reached() {
        return Err(NativeError::create_throw(
            "Error",
            "mysqli_num_rows() cannot be used in MYSQLI_USE_RESULT mode",
        ));
    }
    Ok(convert_unsigned_count(result_state.get_row_count()))
}

/// `mysqli_num_fields()`.
pub fn run_num_fields(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, result_cell) = fetch_call_result(native_context)?;
    Ok(PhpValue::Int(result_cell.borrow().field_items.len() as i64))
}

/// `mysqli_data_seek()`.
pub fn run_data_seek(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let row_offset = mysqli_call.read_int(native_context, 0);
    if row_offset < 0 {
        return Err(mysqli_call.create_value_error(
            native_context,
            2,
            "offset",
            "must be greater than or equal to 0",
        ));
    }
    let result_cell = fetch_result_resource(&mysqli_call.target_object)?;
    let mut result_state = result_cell.borrow_mut();
    if result_state.is_unbuffered() {
        return Err(NativeError::create_throw(
            "Error",
            if mysqli_call.is_method() {
                "mysqli_result::data_seek() cannot be used in MYSQLI_USE_RESULT mode"
            } else {
                "mysqli_data_seek() cannot be used in MYSQLI_USE_RESULT mode"
            },
        ));
    }
    if row_offset as u64 >= result_state.get_row_count() {
        return Ok(PhpValue::Bool(false));
    }
    result_state.seek_row(row_offset as usize);
    Ok(PhpValue::Bool(true))
}

/// `mysqli_fetch_lengths()`.
pub fn run_fetch_lengths(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, result_cell) = fetch_call_result(native_context)?;
    Ok(match result_cell.borrow().read_lengths() {
        Some(length_items) => PhpValue::Array(make_length_array(&length_items)),
        None => PhpValue::Bool(false),
    })
}

pub fn make_length_array(length_items: &[usize]) -> PhpArray {
    PhpArray::create_list(
        length_items
            .iter()
            .map(|byte_length| PhpValue::Int(*byte_length as i64))
            .collect(),
    )
}

/// php-src's `php_add_field_properties()`: a column's metadata object.
pub fn create_field_object(
    native_context: &mut dyn NativeContext,
    field_info: &FieldInfo,
) -> Result<ObjectHandle, NativeError> {
    let field_object = native_context.create_bare_object("stdClass")?;
    let text_value = |byte_value: &[u8]| PhpValue::String(byte_value.into());
    for (property_name, property_value) in [
        ("name", text_value(&field_info.column_name)),
        ("orgname", text_value(&field_info.original_column_name)),
        ("table", text_value(&field_info.table_name)),
        ("orgtable", text_value(&field_info.original_table_name)),
        ("def", PhpValue::from("")),
        ("db", text_value(&field_info.database_name)),
        ("catalog", PhpValue::from("def")),
        ("max_length", PhpValue::Int(0)),
        ("length", PhpValue::Int(i64::from(field_info.column_length))),
        (
            "charsetnr",
            PhpValue::Int(i64::from(field_info.charset_number)),
        ),
        ("flags", PhpValue::Int(i64::from(field_info.field_flags))),
        ("type", PhpValue::Int(i64::from(field_info.field_type))),
        (
            "decimals",
            PhpValue::Int(i64::from(field_info.decimal_count)),
        ),
    ] {
        field_object.write_property(PhpString::from(property_name), property_value);
    }
    Ok(field_object)
}

/// `mysqli_fetch_field()`.
pub fn run_fetch_field(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, result_cell) = fetch_call_result(native_context)?;
    let field_info = {
        let mut result_state = result_cell.borrow_mut();
        let current_field = result_state.current_field;
        match result_state.field_items.get(current_field).cloned() {
            Some(field_info) => {
                result_state.current_field += 1;
                field_info
            }
            None => return Ok(PhpValue::Bool(false)),
        }
    };
    Ok(PhpValue::Object(create_field_object(
        native_context,
        &field_info,
    )?))
}

/// `mysqli_fetch_fields()`.
pub fn run_fetch_fields(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, result_cell) = fetch_call_result(native_context)?;
    let field_items = result_cell.borrow().field_items.clone();
    let mut field_array = PhpArray::create_empty();
    for field_info in &field_items {
        let field_object = create_field_object(native_context, field_info)?;
        let _ = field_array.push_value(PhpValue::Object(field_object));
    }
    Ok(PhpValue::Array(field_array))
}

/// `mysqli_fetch_field_direct()`.
pub fn run_fetch_field_direct(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let field_offset = mysqli_call.read_int(native_context, 0);
    if field_offset < 0 {
        return Err(mysqli_call.create_value_error(
            native_context,
            2,
            "index",
            "must be greater than or equal to 0",
        ));
    }
    let result_cell = fetch_result_resource(&mysqli_call.target_object)?;
    let field_info = result_cell
        .borrow()
        .field_items
        .get(field_offset as usize)
        .cloned();
    let Some(field_info) = field_info else {
        return Err(mysqli_call.create_value_error(
            native_context,
            2,
            "index",
            "must be less than the number of fields for this result set",
        ));
    };
    Ok(PhpValue::Object(create_field_object(
        native_context,
        &field_info,
    )?))
}

/// `mysqli_field_seek()`.
pub fn run_field_seek(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let field_number = mysqli_call.read_int(native_context, 0);
    if field_number < 0 {
        return Err(mysqli_call.create_value_error(
            native_context,
            2,
            "index",
            "must be greater than or equal to 0",
        ));
    }
    let result_cell = fetch_result_resource(&mysqli_call.target_object)?;
    if field_number as usize >= result_cell.borrow().field_items.len() {
        return Err(mysqli_call.create_value_error(
            native_context,
            2,
            "index",
            "must be less than the number of fields for this result set",
        ));
    }
    result_cell.borrow_mut().current_field = field_number as usize;
    Ok(PhpValue::Bool(true))
}

/// `mysqli_field_tell()`.
pub fn run_field_tell(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, result_cell) = fetch_call_result(native_context)?;
    Ok(PhpValue::Int(result_cell.borrow().current_field as i64))
}

/// `mysqli_free_result()`, `mysqli_result::close()` and `::free()`.
pub fn run_free_result(native_context: &mut dyn NativeContext) -> NativeResult {
    let (mysqli_call, result_cell) = fetch_call_result(native_context)?;
    result_cell.borrow_mut().skip_unread_rows();
    update_object_slot(&mysqli_call.target_object, |object_slot| {
        *object_slot = None
    });
    Ok(PhpValue::Null)
}

/// `mysqli_result::getIterator()`.
pub fn run_get_iterator(native_context: &mut dyn NativeContext) -> NativeResult {
    let this_object = native_context.get_this_object().ok_or_else(|| {
        NativeError::create_throw("Error", "Using $this when not in object context")
    })?;
    let iterator_object = nphp_ext_api::create_internal_iterator(
        native_context,
        Box::new(ResultCursor::create_cursor(this_object)),
    )?;
    Ok(PhpValue::Object(iterator_object))
}

/// php-src's `php_mysqli_result_iterator`: rows as associative arrays,
/// keyed from 0.
pub struct ResultCursor {
    result_object: ObjectHandle,
    current_row: PhpValue,
    row_number: i64,
}

impl ResultCursor {
    pub fn create_cursor(result_object: ObjectHandle) -> Self {
        Self {
            result_object,
            current_row: PhpValue::Null,
            row_number: -1,
        }
    }
}

impl IterationCursor for ResultCursor {
    fn rewind_cursor(&mut self, native_context: &mut dyn NativeContext) -> Result<(), NativeError> {
        let result_cell = fetch_result_resource(&self.result_object)?;
        {
            let mut result_state = result_cell.borrow_mut();
            if result_state.is_unbuffered() {
                if result_state.is_eof_reached() {
                    drop(result_state);
                    native_context.report_diagnostic(
                        DiagnosticLevel::Warning,
                        "Data fetched with MYSQLI_USE_RESULT can be iterated only once".to_string(),
                    );
                    return Ok(());
                }
            } else {
                result_state.seek_row(0);
            }
        }
        self.row_number = -1;
        self.move_cursor_forward(native_context)
    }

    fn is_cursor_valid(
        &mut self,
        _native_context: &mut dyn NativeContext,
    ) -> Result<bool, NativeError> {
        Ok(matches!(self.current_row, PhpValue::Array(_)))
    }

    fn read_cursor_value(&mut self, _native_context: &mut dyn NativeContext) -> NativeResult {
        Ok(self.current_row.clone())
    }

    fn read_cursor_key(&mut self, _native_context: &mut dyn NativeContext) -> NativeResult {
        Ok(PhpValue::Int(self.row_number))
    }

    fn move_cursor_forward(
        &mut self,
        native_context: &mut dyn NativeContext,
    ) -> Result<(), NativeError> {
        let result_cell = fetch_result_resource(&self.result_object)?;
        self.current_row = fetch_row_value(native_context, &result_cell, FETCH_ASSOC)?;
        if matches!(self.current_row, PhpValue::Array(_)) {
            self.row_number += 1;
        }
        Ok(())
    }
}

// ---- warnings ----

/// php-src's `php_get_warnings()`: `SHOW WARNINGS` on the link; `None`
/// when the query fails or there is none.
pub fn read_link_warnings(shared_link: &SharedLink) -> Option<Vec<WarningEntry>> {
    if !send_link_query(shared_link, b"SHOW WARNINGS") {
        return None;
    }
    let field_items = {
        let mut link_state = shared_link.borrow_mut();
        link_state
            .client_handle
            .as_mut()?
            .pending_field_items
            .take()?
    };
    let mut result_state = ResultState::create_unbuffered(field_items, shared_link.clone());
    let mut warning_items = Vec::new();
    while let Ok(Some(row_cells)) = result_state.fetch_next_row() {
        let warning_number = match row_cells.get(1) {
            Some(CellValue::Int(int_value)) => *int_value,
            Some(CellValue::Bytes(byte_value)) => String::from_utf8_lossy(byte_value)
                .trim()
                .parse::<i64>()
                .unwrap_or(0),
            _ => 0,
        };
        let warning_message = match row_cells.get(2) {
            Some(CellValue::Bytes(byte_value)) => byte_value.clone(),
            Some(CellValue::Int(int_value)) => int_value.to_string().into_bytes(),
            Some(CellValue::Float(float_value)) => float_value.to_string().into_bytes(),
            _ => Vec::new(),
        };
        warning_items.push(WarningEntry {
            warning_message,
            warning_number,
        });
    }
    if warning_items.is_empty() {
        None
    } else {
        Some(warning_items)
    }
}

/// A `mysqli_warning` object over the link's warnings, or false.
pub fn create_warning_object(
    native_context: &mut dyn NativeContext,
    shared_link: &SharedLink,
) -> NativeResult {
    let Some(warning_items) = read_link_warnings(shared_link) else {
        return Ok(PhpValue::Bool(false));
    };
    let warning_object = native_context.create_bare_object("mysqli_warning")?;
    store_object_slot(
        &warning_object,
        ObjectStatus::Valid,
        ResourceData::Warning(Rc::new(warning_items), 0),
    );
    Ok(PhpValue::Object(warning_object))
}

/// `mysqli_warning::__construct()`.
pub fn run_warning_construct(_native_context: &mut dyn NativeContext) -> NativeResult {
    Err(NativeError::create_throw(
        "Error",
        "Cannot directly construct mysqli_warning",
    ))
}

/// `mysqli_warning::next()`.
pub fn run_warning_next(native_context: &mut dyn NativeContext) -> NativeResult {
    let this_object = native_context.get_this_object().ok_or_else(|| {
        NativeError::create_throw("Error", "Using $this when not in object context")
    })?;
    let has_slot =
        update_object_slot(&this_object, |object_slot| object_slot.is_some()).unwrap_or(false);
    if !has_slot {
        return Ok(PhpValue::Bool(false));
    }
    let (_, resource_copy) = fetch_object_resource(&this_object, ObjectStatus::Valid)?;
    let ResourceDataCopy::Warning(warning_items, warning_index) = resource_copy else {
        return Ok(PhpValue::Bool(false));
    };
    if warning_index + 1 < warning_items.len() {
        update_object_slot(&this_object, |object_slot| {
            if let Some(resource_slot) = object_slot {
                resource_slot.resource_data =
                    ResourceData::Warning(warning_items.clone(), warning_index + 1);
            }
        });
        return Ok(PhpValue::Bool(true));
    }
    Ok(PhpValue::Bool(false))
}

/// `mysqli_stmt_get_warnings()` (the statement's connection's warnings).
pub fn create_statement_warnings(
    native_context: &mut dyn NativeContext,
    statement_state: &StatementState,
) -> NativeResult {
    if statement_state.warning_count == 0 {
        return Ok(PhpValue::Bool(false));
    }
    let shared_link = statement_state.shared_link.clone();
    create_warning_object(native_context, &shared_link)
}
