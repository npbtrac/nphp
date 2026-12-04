//! The `mysqli_stmt` class and the `mysqli_stmt_*()` functions (php-src's
//! `mysqli_api.c`), on a port of mysqlnd's prepared statements
//! (`mysqlnd_ps.c`, `mysqlnd_ps_codec.c`): the statement's states,
//! binding, the parameters' conversion, buffered and unbuffered fetching.

use std::cell::RefCell;
use std::rc::Rc;

use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, ObjectHandle, PhpValue,
};
use nphp_mysqlnd::mysql_protocol::{
    self, CellValue, CommandFailed, ConnectionState, ErrorInfo, FieldInfo, MysqlSession,
    ResultHeader, TypedParam,
};

use crate::link_function::{make_error_list, run_on_session};
use crate::mysqli_object::{
    MysqliCall, ObjectStatus, REPORT_INDEX, ResourceData, SharedLink, convert_affected_rows,
    convert_cell_value, convert_unsigned_count, fetch_link_resource, fetch_statement_resource,
    read_report_mode, report_error_info, report_index_use, report_link_error, store_object_slot,
    update_object_slot,
};
use crate::result_function::{ResultState, create_result_object, create_statement_warnings};

const CR_NO_PREPARE_STMT: u32 = 2030;
const CR_INVALID_PARAMETER_NO: u32 = 2034;
const CR_INVALID_BUFFER_USE: u32 = 2035;
const STATEMENT_NOT_PREPARED: &str = "Statement not prepared";

/// `MYSQLI_STMT_ATTR_*` and `MYSQLI_CURSOR_TYPE_*`.
const ATTR_UPDATE_MAX_LENGTH: i64 = 0;
const ATTR_CURSOR_TYPE: i64 = 1;
const ATTR_PREFETCH_ROWS: i64 = 2;
const CURSOR_TYPE_NO_CURSOR: i64 = 0;
const CURSOR_TYPE_READ_ONLY: i64 = 1;

/// php-src's `enum mysqlnd_stmt_state`, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum StatementPhase {
    Initialized,
    Prepared,
    Executed,
    WaitingUseOrStore,
    UseOrStoreCalled,
    UserFetching,
}

/// A parameter's binding (php-src's `MYSQLND_PARAM_BIND`): the variable
/// (a reference for `bind_param()`), the `MYSQL_TYPE_*` it was bound as,
/// and whether `send_long_data()` sent its data.
pub struct ParamBind {
    pub bound_value: PhpValue,
    pub type_code: u8,
    pub is_blob_used: bool,
}

/// A prepared statement (php-src's `MYSQLND_STMT_DATA` with mysqli's
/// `MY_STMT`).
pub struct StatementState {
    pub shared_link: SharedLink,
    pub statement_id: u32,
    pub statement_phase: StatementPhase,
    pub param_count: u32,
    /// The result set's columns (`stmt->result->meta`).
    pub field_items: Vec<FieldInfo>,
    /// `stmt->result` exists.
    pub has_result: bool,
    pub param_binds: Option<Vec<ParamBind>>,
    /// The variables `bind_result()` bound, one per column.
    pub result_binds: Option<Vec<PhpValue>>,
    /// The rows `store_result()` read, and the next one to fetch.
    pub stored_rows: Option<(Vec<Vec<CellValue>>, usize)>,
    /// The rows fetched from the line (unbuffered).
    pub unbuffered_row_count: u64,
    pub is_eof_reached: bool,
    pub error_info: ErrorInfo,
    pub affected_rows: Option<u64>,
    pub insert_id: u64,
    pub warning_count: u16,
    pub server_status: u16,
    pub update_max_length: bool,
    pub cursor_type: i64,
    /// `stmt->query`, kept for `MYSQLI_REPORT_INDEX`.
    pub query_text: Option<Vec<u8>>,
}

impl Drop for StatementState {
    fn drop(&mut self) {
        self.close_on_server();
    }
}

impl StatementState {
    fn create_statement(shared_link: SharedLink) -> Self {
        Self {
            shared_link,
            statement_id: 0,
            statement_phase: StatementPhase::Initialized,
            param_count: 0,
            field_items: Vec::new(),
            has_result: false,
            param_binds: None,
            result_binds: None,
            stored_rows: None,
            unbuffered_row_count: 0,
            is_eof_reached: false,
            error_info: ErrorInfo::create_empty(),
            affected_rows: None,
            insert_id: 0,
            warning_count: 0,
            server_status: 0,
            update_max_length: false,
            cursor_type: CURSOR_TYPE_NO_CURSOR,
            query_text: None,
        }
    }

    /// The PHP values the bindings hold, taken out (for the cycle
    /// breaking at the end of the request).
    pub fn take_bound_values(&mut self) -> Vec<PhpValue> {
        let mut bound_value_items = Vec::new();
        if let Some(param_binds) = self.param_binds.take() {
            bound_value_items.extend(
                param_binds
                    .into_iter()
                    .map(|param_bind| param_bind.bound_value),
            );
        }
        if let Some(result_binds) = self.result_binds.take() {
            bound_value_items.extend(result_binds);
        }
        bound_value_items
    }

    pub fn get_field_count(&self) -> u32 {
        self.field_items.len() as u32
    }

    /// Runs `session_action` on the connection's session; the
    /// connection's error goes to the statement when it fails.
    fn run_session_step<ResultType>(
        &mut self,
        session_action: impl FnOnce(&mut MysqlSession) -> Result<ResultType, CommandFailed>,
    ) -> Result<ResultType, CommandFailed> {
        let session_result = run_on_session(&self.shared_link, session_action);
        match session_result {
            Some(Ok(result_value)) => Ok(result_value),
            Some(Err(CommandFailed)) | None => {
                self.error_info = read_session_error(&self.shared_link);
                Err(CommandFailed)
            }
        }
    }

    fn store_client_error(&mut self, error_number: u32, error_message: &str) {
        self.error_info = ErrorInfo::create_client_error(error_number, error_message);
    }

    /// Reads off the line the rows of a result set the statement left
    /// there (php-src's `mysqlnd_stmt::flush()`), and frees the stored ones.
    fn flush_pending_rows(&mut self) {
        if self.statement_phase >= StatementPhase::WaitingUseOrStore
            && self.stored_rows.is_none()
            && !self.is_eof_reached
            && let Ok(mut link_state) = self.shared_link.try_borrow_mut()
            && let Some(mysql_session) = link_state
                .client_handle
                .as_mut()
                .and_then(|client_handle| client_handle.mysql_session.as_mut())
            && mysql_session.connection_state == ConnectionState::FetchingData
        {
            let _ = mysql_session.skip_rows();
        }
        self.is_eof_reached = true;
        self.stored_rows = None;
    }

    /// php-src's `mysqlnd_stmt::flush()`: the rows and the further result
    /// sets (a procedure's) left on the line are read off.
    fn flush_all_results(&mut self) {
        self.flush_pending_rows();
        if self.statement_id != 0
            && self.has_result
            && let Ok(mut link_state) = self.shared_link.try_borrow_mut()
            && let Some(mysql_session) = link_state
                .client_handle
                .as_mut()
                .and_then(|client_handle| client_handle.mysql_session.as_mut())
            && mysql_session.connection_state == ConnectionState::NextResultPending
        {
            let _ = mysql_session.skip_results();
        }
    }

    /// php-src's `mysqlnd_stmt::net_close()`: `flush()`, then
    /// `COM_STMT_CLOSE`.
    fn close_on_server(&mut self) {
        self.flush_all_results();
        if self.statement_id != 0
            && let Ok(mut link_state) = self.shared_link.try_borrow_mut()
            && let Some(mysql_session) = link_state
                .client_handle
                .as_mut()
                .and_then(|client_handle| client_handle.mysql_session.as_mut())
        {
            mysql_session.close_statement(self.statement_id);
        }
        self.statement_id = 0;
    }

    /// `mysqlnd_stmt::prepare()`.
    pub fn prepare_statement(&mut self, query_bytes: &[u8]) -> Result<(), CommandFailed> {
        self.affected_rows = None;
        self.error_info = ErrorInfo::create_empty();
        if let Some(client_handle) = self.shared_link.borrow_mut().client_handle.as_mut()
            && let Some(mysql_session) = client_handle.mysql_session.as_mut()
        {
            mysql_session.affected_rows = None;
            mysql_session.error_info = ErrorInfo::create_empty();
        }
        if self.statement_phase > StatementPhase::Initialized {
            // A new statement replaces the previous one.
            self.close_on_server();
            let shared_link = self.shared_link.clone();
            let update_max_length = self.update_max_length;
            let cursor_type = self.cursor_type;
            let previous_state =
                std::mem::replace(self, StatementState::create_statement(shared_link));
            self.update_max_length = update_max_length;
            self.cursor_type = cursor_type;
            drop(previous_state);
        }
        let prepared_info =
            self.run_session_step(|mysql_session| mysql_session.prepare_statement(query_bytes))?;
        // php-src's `mysqlnd_stmt_read_prepare_response()`:
        // `UPSERT_STATUS_RESET()`, then the warnings.
        self.affected_rows = Some(0);
        self.insert_id = 0;
        self.server_status = 0;
        self.warning_count = run_on_session(&self.shared_link, |mysql_session| {
            mysql_session.warning_count
        })
        .unwrap_or(0);
        self.statement_id = prepared_info.statement_id;
        self.param_count = u32::from(prepared_info.param_count);
        self.has_result = !prepared_info.field_items.is_empty();
        self.field_items = prepared_info.field_items;
        self.statement_phase = StatementPhase::Prepared;
        Ok(())
    }

    /// The parameters as mysqlnd sends them (php-src's
    /// `mysqlnd_stmt_execute_prepare_param_types()`,
    /// `..._calculate_param_values_size()` and
    /// `..._store_param_values()`).
    fn convert_param_items(
        &mut self,
        native_context: &mut dyn NativeContext,
    ) -> Result<Vec<TypedParam>, NativeError> {
        let mut typed_items = Vec::new();
        let Some(param_binds) = self.param_binds.as_mut() else {
            return Ok(typed_items);
        };
        for param_bind in param_binds.iter_mut() {
            let param_value = param_bind.bound_value.resolve_reference();
            let type_code = param_bind.type_code;
            if matches!(param_value, PhpValue::Null) {
                typed_items.push(TypedParam::Null(type_code));
                continue;
            }
            let typed_param = match type_code {
                mysql_protocol::TYPE_DOUBLE => {
                    TypedParam::Double(native_context.convert_to_float(&param_value))
                }
                mysql_protocol::TYPE_LONGLONG => match param_value {
                    PhpValue::Int(int_value) => TypedParam::LongLong(int_value),
                    other_value => {
                        let mut diagnostic_items = Vec::new();
                        let float_value =
                            nphp_ext_api::nphp_runtime::value_conversion::convert_to_float(
                                &other_value,
                                &mut diagnostic_items,
                            );
                        if float_value >= i64::MAX as f64 || float_value < i64::MIN as f64 {
                            TypedParam::Bytes(
                                mysql_protocol::TYPE_VAR_STRING,
                                native_context
                                    .convert_to_string(&other_value)?
                                    .get_byte_slice()
                                    .to_vec(),
                            )
                        } else {
                            TypedParam::LongLong(
                                nphp_ext_api::nphp_runtime::value_conversion::convert_to_int(
                                    &other_value,
                                    &mut diagnostic_items,
                                ),
                            )
                        }
                    }
                },
                mysql_protocol::TYPE_LONG_BLOB => {
                    let is_blob_used = param_bind.is_blob_used;
                    param_bind.is_blob_used = false;
                    TypedParam::LongBlob(is_blob_used)
                }
                _ => TypedParam::Bytes(
                    mysql_protocol::TYPE_VAR_STRING,
                    native_context
                        .convert_to_string(&param_value)?
                        .get_byte_slice()
                        .to_vec(),
                ),
            };
            typed_items.push(typed_param);
        }
        Ok(typed_items)
    }

    /// `mysqlnd_stmt::execute()`: `Ok(false)` when it failed (the
    /// statement's error).
    pub fn execute_statement(
        &mut self,
        native_context: &mut dyn NativeContext,
    ) -> Result<bool, NativeError> {
        self.affected_rows = None;
        if self.has_result
            && self.statement_phase >= StatementPhase::Prepared
            && self.get_field_count() > 0
        {
            self.flush_all_results();
            self.statement_phase = StatementPhase::Prepared;
        } else if self.statement_phase < StatementPhase::Prepared {
            self.store_client_error(
                mysql_protocol::CR_COMMANDS_OUT_OF_SYNC,
                mysql_protocol::OUT_OF_SYNC_MESSAGE,
            );
            return Ok(false);
        }
        if self.param_count > 0 {
            let Some(param_binds) = &self.param_binds else {
                self.store_client_error(
                    mysql_protocol::CR_PARAMS_NOT_BOUND,
                    "No data supplied for parameters in prepared statement",
                );
                return Ok(false);
            };
            let unbound_count = param_binds
                .iter()
                .filter(|param_bind| matches!(param_bind.bound_value, PhpValue::Uninitialized))
                .count();
            if unbound_count > 0 {
                self.store_client_error(
                    mysql_protocol::CR_PARAMS_NOT_BOUND,
                    &format!(
                        "No data supplied for {unbound_count} parameter{} in prepared statement",
                        if unbound_count > 1 { "s" } else { "" }
                    ),
                );
                return Ok(false);
            }
        }
        let typed_items = self.convert_param_items(native_context)?;
        let statement_id = self.statement_id;
        let execute_result = self.run_session_step(|mysql_session| {
            mysql_session.execute_typed_statement(statement_id, &typed_items)
        });
        Ok(self.read_execute_response(execute_result))
    }

    /// php-src's `mysqlnd_stmt_execute_parse_response()`.
    fn read_execute_response(
        &mut self,
        execute_result: Result<ResultHeader, CommandFailed>,
    ) -> bool {
        self.stored_rows = None;
        self.unbuffered_row_count = 0;
        self.is_eof_reached = false;
        match execute_result {
            Err(CommandFailed) => {
                self.affected_rows = run_on_session(&self.shared_link, |mysql_session| {
                    mysql_session.affected_rows
                })
                .flatten();
                self.statement_phase = StatementPhase::Prepared;
                false
            }
            Ok(result_header) => {
                self.error_info = ErrorInfo::create_empty();
                if let Some((warning_count, affected_rows, server_status, last_insert_id)) =
                    run_on_session(&self.shared_link, |mysql_session| {
                        (
                            mysql_session.warning_count,
                            mysql_session.affected_rows,
                            mysql_session.server_status,
                            mysql_session.last_insert_id,
                        )
                    })
                {
                    self.warning_count = warning_count;
                    self.affected_rows = affected_rows;
                    self.server_status = server_status;
                    self.insert_id = last_insert_id;
                }
                self.statement_phase = StatementPhase::Executed;
                match result_header {
                    ResultHeader::Upsert => {
                        // `stmt->field_count = conn->field_count`.
                        self.is_eof_reached = true;
                        self.field_items.clear();
                    }
                    ResultHeader::ResultSet(field_items) => {
                        if let Some(result_binds) = self.result_binds.as_mut() {
                            result_binds.resize(field_items.len(), PhpValue::Uninitialized);
                        }
                        self.field_items = field_items;
                        self.has_result = true;
                        self.statement_phase = StatementPhase::WaitingUseOrStore;
                    }
                }
                true
            }
        }
    }

    /// The rows of the result set on the line, read into memory.
    fn read_line_rows(&mut self) -> Result<Vec<Vec<CellValue>>, CommandFailed> {
        let field_items = self.field_items.clone();
        self.run_session_step(|mysql_session| {
            let mut row_items = Vec::new();
            while let Some(row_packet) = mysql_session.read_row_packet()? {
                match mysql_protocol::decode_binary_row(&row_packet, &field_items) {
                    Some(row_cells) => row_items.push(row_cells),
                    None => {
                        mysql_session.error_info = ErrorInfo::create_client_error(
                            mysql_protocol::CR_MALFORMED_PACKET,
                            "Malformed packet",
                        );
                        return Err(CommandFailed);
                    }
                }
            }
            mysql_session.affected_rows = Some(row_items.len() as u64);
            Ok(row_items)
        })
    }

    /// Whether the statement's result set is waiting on the line
    /// (php-src's `mysqlnd_stmt_check_state()`).
    fn is_result_waiting(&self) -> bool {
        self.statement_phase == StatementPhase::WaitingUseOrStore
            && run_on_session(&self.shared_link, |mysql_session| {
                mysql_session.connection_state == ConnectionState::FetchingData
            })
            .unwrap_or(false)
    }

    /// `mysqlnd_stmt::store_result()` (true for a statement without a
    /// result set, as `mysqlnd_stmt_store_result()` is).
    pub fn store_statement_result(&mut self) -> bool {
        if self.get_field_count() == 0 {
            return true;
        }
        if !self.has_result {
            return false;
        }
        if !self.is_result_waiting() {
            self.store_client_error(
                mysql_protocol::CR_COMMANDS_OUT_OF_SYNC,
                mysql_protocol::OUT_OF_SYNC_MESSAGE,
            );
            return false;
        }
        self.error_info = ErrorInfo::create_empty();
        match self.read_line_rows() {
            Ok(row_items) => {
                self.affected_rows = Some(row_items.len() as u64);
                self.stored_rows = Some((row_items, 0));
                self.is_eof_reached = true;
                self.statement_phase = StatementPhase::UseOrStoreCalled;
                true
            }
            Err(CommandFailed) => {
                self.statement_phase = StatementPhase::Prepared;
                false
            }
        }
    }

    /// `mysqlnd_stmt::get_result()`: the result set as a buffered result.
    pub fn take_statement_result(&mut self) -> Option<ResultState> {
        if !self.has_result || self.get_field_count() == 0 {
            return None;
        }
        if !self.is_result_waiting() {
            self.store_client_error(
                mysql_protocol::CR_COMMANDS_OUT_OF_SYNC,
                mysql_protocol::OUT_OF_SYNC_MESSAGE,
            );
            return None;
        }
        self.error_info = ErrorInfo::create_empty();
        let row_result = self.read_line_rows();
        self.statement_phase = StatementPhase::Prepared;
        self.is_eof_reached = true;
        let row_items = row_result.ok()?;
        self.affected_rows = Some(row_items.len() as u64);
        Some(ResultState::create_buffered(
            self.field_items.clone(),
            row_items,
            Some(self.shared_link.clone()),
        ))
    }

    /// `mysqlnd_stmt::fetch()`: `Ok(Some(true))` for a row, `Ok(None)` at
    /// the end, `Ok(Some(false))` on an error.
    pub fn fetch_statement_row(&mut self) -> Option<bool> {
        if !self.has_result || self.statement_phase < StatementPhase::WaitingUseOrStore {
            self.store_client_error(
                mysql_protocol::CR_COMMANDS_OUT_OF_SYNC,
                mysql_protocol::OUT_OF_SYNC_MESSAGE,
            );
            return Some(false);
        }
        if self.statement_phase == StatementPhase::WaitingUseOrStore {
            // The default: an unbuffered fetch from the line.
            if !self.is_result_waiting() {
                self.store_client_error(
                    mysql_protocol::CR_COMMANDS_OUT_OF_SYNC,
                    mysql_protocol::OUT_OF_SYNC_MESSAGE,
                );
                return Some(false);
            }
            self.statement_phase = StatementPhase::UseOrStoreCalled;
        }
        self.statement_phase = StatementPhase::UserFetching;
        self.error_info = ErrorInfo::create_empty();
        let row_cells = if let Some((row_items, next_row)) = self.stored_rows.as_mut() {
            if *next_row < row_items.len() {
                *next_row += 1;
                Some(row_items[*next_row - 1].clone())
            } else {
                None
            }
        } else if self.is_eof_reached {
            None
        } else {
            let field_items = self.field_items.clone();
            let read_result =
                self.run_session_step(|mysql_session| match mysql_session.read_row_packet()? {
                    Some(row_packet) => {
                        match mysql_protocol::decode_binary_row(&row_packet, &field_items) {
                            Some(row_cells) => Ok(Some(row_cells)),
                            None => {
                                mysql_session.error_info = ErrorInfo::create_client_error(
                                    mysql_protocol::CR_MALFORMED_PACKET,
                                    "Malformed packet",
                                );
                                Err(CommandFailed)
                            }
                        }
                    }
                    None => Ok(None),
                });
            match read_result {
                Ok(Some(row_cells)) => {
                    self.unbuffered_row_count += 1;
                    Some(row_cells)
                }
                Ok(None) => {
                    self.is_eof_reached = true;
                    if let Some((warning_count, server_status)) =
                        run_on_session(&self.shared_link, |mysql_session| {
                            (mysql_session.warning_count, mysql_session.server_status)
                        })
                    {
                        self.warning_count = warning_count;
                        self.server_status = server_status;
                    }
                    None
                }
                Err(CommandFailed) => return Some(false),
            }
        };
        let row_cells = row_cells?;
        if let Some(result_binds) = &self.result_binds {
            for (bound_value, cell_value) in result_binds.iter().zip(&row_cells) {
                if let PhpValue::Reference(bound_reference) = bound_value {
                    bound_reference.set_value(convert_cell_value(cell_value));
                }
            }
        }
        Some(true)
    }

    /// `mysqlnd_stmt::free_result()`.
    pub fn free_statement_result(&mut self) {
        if self.statement_phase < StatementPhase::WaitingUseOrStore {
            return;
        }
        self.flush_pending_rows();
        self.unbuffered_row_count = 0;
        self.statement_phase = StatementPhase::Prepared;
    }

    /// `mysqlnd_stmt::reset()`: rows left on the line are read off (the
    /// stored ones stay usable), then `COM_STMT_RESET`.
    pub fn reset_statement(&mut self) -> bool {
        self.error_info = ErrorInfo::create_empty();
        if self.statement_id == 0 {
            return true;
        }
        if let Some(param_binds) = self.param_binds.as_mut() {
            for param_bind in param_binds.iter_mut() {
                param_bind.is_blob_used = false;
            }
        }
        // php-src's `mysqlnd_stmt::flush()`.
        if self.statement_phase == StatementPhase::WaitingUseOrStore {
            self.statement_phase = StatementPhase::UserFetching;
        }
        if self.stored_rows.is_none() {
            self.flush_all_results();
        }
        let is_ready = run_on_session(&self.shared_link, |mysql_session| {
            mysql_session.connection_state == ConnectionState::Ready
        })
        .unwrap_or(false);
        let mut reset_result = true;
        if is_ready {
            let statement_id = self.statement_id;
            reset_result = self
                .run_session_step(|mysql_session| mysql_session.reset_statement(statement_id))
                .is_ok();
        }
        if let Some((affected_rows, server_status, last_insert_id, warning_count)) =
            run_on_session(&self.shared_link, |mysql_session| {
                (
                    mysql_session.affected_rows,
                    mysql_session.server_status,
                    mysql_session.last_insert_id,
                    mysql_session.warning_count,
                )
            })
        {
            self.affected_rows = affected_rows;
            self.server_status = server_status;
            self.insert_id = last_insert_id;
            self.warning_count = warning_count;
        }
        reset_result
    }

    /// `mysqlnd_stmt::send_long_data()`.
    pub fn send_long_data(&mut self, param_number: i64, data_bytes: &[u8]) -> bool {
        self.error_info = ErrorInfo::create_empty();
        if self.statement_phase < StatementPhase::Prepared {
            self.store_client_error(CR_NO_PREPARE_STMT, STATEMENT_NOT_PREPARED);
            return false;
        }
        let Some(param_binds) = &self.param_binds else {
            self.store_client_error(
                mysql_protocol::CR_COMMANDS_OUT_OF_SYNC,
                mysql_protocol::OUT_OF_SYNC_MESSAGE,
            );
            return false;
        };
        if param_number as u64 >= u64::from(self.param_count) {
            self.store_client_error(CR_INVALID_PARAMETER_NO, "Invalid parameter number");
            return false;
        }
        if param_binds[param_number as usize].type_code != mysql_protocol::TYPE_LONG_BLOB {
            self.store_client_error(
                CR_INVALID_BUFFER_USE,
                "Can't send long data for non-string/non-binary data types",
            );
            return false;
        }
        let is_ready = run_on_session(&self.shared_link, |mysql_session| {
            mysql_session.connection_state == ConnectionState::Ready
        })
        .unwrap_or(false);
        if !is_ready {
            return false;
        }
        if let Some(param_binds) = self.param_binds.as_mut() {
            param_binds[param_number as usize].is_blob_used = true;
        }
        let statement_id = self.statement_id;
        self.run_session_step(|mysql_session| {
            mysql_session.send_long_data(statement_id, param_number as u16, data_bytes)
        })
        .is_ok()
    }

    /// `mysql_stmt_num_rows()`.
    pub fn get_row_count(&self) -> u64 {
        match &self.stored_rows {
            Some((row_items, _)) => row_items.len() as u64,
            None => self.unbuffered_row_count,
        }
    }
}

/// The connection's current error.
fn read_session_error(shared_link: &SharedLink) -> ErrorInfo {
    shared_link
        .borrow()
        .client_handle
        .as_ref()
        .map(|client_handle| client_handle.read_error_info().clone())
        .unwrap_or_else(|| {
            ErrorInfo::create_client_error(
                mysql_protocol::CR_SERVER_GONE_ERROR,
                mysql_protocol::SERVER_GONE_MESSAGE,
            )
        })
}

/// The statement of a call's `mysqli_stmt` object.
fn fetch_call_statement(
    native_context: &mut dyn NativeContext,
    required_status: ObjectStatus,
) -> Result<(MysqliCall, Rc<RefCell<StatementState>>), NativeError> {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let statement_cell = fetch_statement_resource(&mysqli_call.target_object, required_status)?;
    Ok((mysqli_call, statement_cell))
}

/// Reports a statement's error (`MYSQLI_REPORT_STMT_ERROR`).
fn report_statement_cell(
    native_context: &mut dyn NativeContext,
    statement_cell: &Rc<RefCell<StatementState>>,
) -> Result<(), NativeError> {
    let error_info = statement_cell.borrow().error_info.clone();
    report_error_info(native_context, &error_info)
}

fn create_statement_object(
    native_context: &mut dyn NativeContext,
    statement_state: StatementState,
    object_status: ObjectStatus,
) -> Result<ObjectHandle, NativeError> {
    let statement_object = native_context.create_bare_object("mysqli_stmt")?;
    store_object_slot(
        &statement_object,
        object_status,
        ResourceData::Statement(Rc::new(RefCell::new(statement_state))),
    );
    Ok(statement_object)
}

/// `mysqli_stmt_init()`.
pub fn run_stmt_init(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let (_, shared_link) = fetch_link_resource(&mysqli_call.target_object, ObjectStatus::Valid)?;
    let statement_object = create_statement_object(
        native_context,
        StatementState::create_statement(shared_link),
        ObjectStatus::Initialized,
    )?;
    Ok(PhpValue::Object(statement_object))
}

/// `mysqli_stmt::__construct()`.
pub fn run_stmt_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let this_object = native_context.get_this_object().ok_or_else(|| {
        NativeError::create_throw("Error", "Using $this when not in object context")
    })?;
    let PhpValue::Object(link_object) = native_context.read_argument(0).resolve_reference() else {
        return Ok(PhpValue::Null);
    };
    let query_bytes = native_context
        .read_optional_string_argument(1)
        .map(|query_text| query_text.get_byte_slice().to_vec());
    let (_, shared_link) = fetch_link_resource(&link_object, ObjectStatus::Valid)?;
    let statement_cell = Rc::new(RefCell::new(StatementState::create_statement(shared_link)));
    store_object_slot(
        &this_object,
        ObjectStatus::Initialized,
        ResourceData::Statement(statement_cell.clone()),
    );
    if let Some(query_bytes) = query_bytes {
        if statement_cell
            .borrow_mut()
            .prepare_statement(&query_bytes)
            .is_err()
        {
            report_statement_cell(native_context, &statement_cell)?;
            return Ok(PhpValue::Bool(false));
        }
        set_object_status(&this_object, ObjectStatus::Valid);
    }
    Ok(PhpValue::Null)
}

fn set_object_status(target_object: &ObjectHandle, object_status: ObjectStatus) {
    update_object_slot(target_object, |object_slot| {
        if let Some(resource_slot) = object_slot {
            resource_slot.object_status = object_status;
        }
    });
}

/// `mysqli_prepare()`.
pub fn run_prepare(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let query_bytes = mysqli_call.read_bytes(native_context, 0);
    let (_, shared_link) = fetch_link_resource(&mysqli_call.target_object, ObjectStatus::Valid)?;
    let mut statement_state = StatementState::create_statement(shared_link.clone());
    if statement_state.prepare_statement(&query_bytes).is_err() {
        // Closing the statement keeps the connection's error.
        let error_info = statement_state.error_info.clone();
        drop(statement_state);
        if let Some(client_handle) = shared_link.borrow_mut().client_handle.as_mut() {
            client_handle.store_error_info(error_info);
        }
        report_link_error(native_context, &shared_link)?;
        return Ok(PhpValue::Bool(false));
    }
    if !query_bytes.is_empty() && read_report_mode(native_context) & REPORT_INDEX != 0 {
        statement_state.query_text = Some(query_bytes);
    }
    let statement_object =
        create_statement_object(native_context, statement_state, ObjectStatus::Valid)?;
    Ok(PhpValue::Object(statement_object))
}

/// `mysqli_stmt_prepare()`.
pub fn run_stmt_prepare(native_context: &mut dyn NativeContext) -> NativeResult {
    let (mysqli_call, statement_cell) =
        fetch_call_statement(native_context, ObjectStatus::Initialized)?;
    let query_bytes = mysqli_call.read_bytes(native_context, 0);
    if statement_cell
        .borrow_mut()
        .prepare_statement(&query_bytes)
        .is_err()
    {
        report_statement_cell(native_context, &statement_cell)?;
        return Ok(PhpValue::Bool(false));
    }
    set_object_status(&mysqli_call.target_object, ObjectStatus::Valid);
    Ok(PhpValue::Bool(true))
}

/// The `MYSQL_TYPE_*` of a `bind_param()` type letter.
fn find_bind_type(type_letter: u8) -> Option<u8> {
    Some(match type_letter {
        b'd' => mysql_protocol::TYPE_DOUBLE,
        b'i' => mysql_protocol::TYPE_LONGLONG,
        b'b' => mysql_protocol::TYPE_LONG_BLOB,
        b's' => mysql_protocol::TYPE_VAR_STRING,
        _ => return None,
    })
}

/// The variadic `...$vars` argument's values.
fn read_variadic_values(
    native_context: &dyn NativeContext,
    parameter_index: usize,
) -> Vec<PhpValue> {
    match native_context.read_argument(parameter_index) {
        PhpValue::Array(variadic_array) => variadic_array
            .iterate_entry_items()
            .map(|(_, variadic_value)| variadic_value.clone())
            .collect(),
        _ => Vec::new(),
    }
}

/// `mysqli_stmt_bind_param()`.
pub fn run_stmt_bind_param(native_context: &mut dyn NativeContext) -> NativeResult {
    let (mysqli_call, statement_cell) = fetch_call_statement(native_context, ObjectStatus::Valid)?;
    let type_bytes = mysqli_call.read_bytes(native_context, 0);
    let variable_items = read_variadic_values(native_context, mysqli_call.argument_offset + 1);
    if type_bytes.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            mysqli_call.get_argument_number(2),
            "types",
            "must not be empty",
        ));
    }
    if type_bytes.len() != variable_items.len() {
        return Err(NativeError::create_throw(
            "ArgumentCountError",
            "The number of elements in the type definition string must match the number of bind variables",
        ));
    }
    if type_bytes.len() as u32 != statement_cell.borrow().param_count {
        return Err(NativeError::create_throw(
            "ArgumentCountError",
            "The number of variables must match the number of parameters in the prepared statement",
        ));
    }
    let mut param_binds = Vec::with_capacity(variable_items.len());
    for (type_letter, variable_value) in type_bytes.iter().zip(variable_items) {
        let Some(type_code) = find_bind_type(*type_letter) else {
            return Err(mysqli_call.create_value_error(
                native_context,
                2,
                "types",
                "must only contain the \"b\", \"d\", \"i\", \"s\" type specifiers",
            ));
        };
        param_binds.push(ParamBind {
            bound_value: variable_value,
            type_code,
            is_blob_used: false,
        });
    }
    let bind_result = {
        let mut statement_state = statement_cell.borrow_mut();
        if statement_state.statement_phase < StatementPhase::Prepared {
            statement_state.store_client_error(CR_NO_PREPARE_STMT, STATEMENT_NOT_PREPARED);
            false
        } else {
            statement_state.error_info = ErrorInfo::create_empty();
            if statement_state.param_count > 0 {
                statement_state.param_binds = Some(param_binds);
            }
            true
        }
    };
    report_statement_cell(native_context, &statement_cell)?;
    Ok(PhpValue::Bool(bind_result))
}

/// `mysqli_stmt_bind_result()`.
pub fn run_stmt_bind_result(native_context: &mut dyn NativeContext) -> NativeResult {
    let (mysqli_call, statement_cell) = fetch_call_statement(native_context, ObjectStatus::Valid)?;
    let variable_items = read_variadic_values(native_context, mysqli_call.argument_offset);
    if variable_items.len() as u32 != statement_cell.borrow().get_field_count() {
        return Err(NativeError::create_throw(
            "ArgumentCountError",
            "Number of bind variables doesn't match number of fields in prepared statement",
        ));
    }
    let mut statement_state = statement_cell.borrow_mut();
    if statement_state.statement_phase < StatementPhase::Prepared {
        statement_state.store_client_error(CR_NO_PREPARE_STMT, STATEMENT_NOT_PREPARED);
        return Ok(PhpValue::Bool(false));
    }
    statement_state.error_info = ErrorInfo::create_empty();
    if statement_state.get_field_count() > 0 {
        statement_state.result_binds = Some(variable_items);
    }
    Ok(PhpValue::Bool(true))
}

/// `mysqli_stmt_execute()` (and the deprecated `mysqli_execute()`).
pub fn run_stmt_execute(native_context: &mut dyn NativeContext) -> NativeResult {
    let (mysqli_call, statement_cell) = fetch_call_statement(native_context, ObjectStatus::Valid)?;
    let mut execute_value = PhpValue::Bool(true);
    if let PhpValue::Array(param_array) = mysqli_call.read_value(native_context, 0) {
        if !param_array.is_packed_list() && !is_list_array(&param_array) {
            return Err(mysqli_call.create_value_error(
                native_context,
                2,
                "params",
                "must be a list array",
            ));
        }
        let param_count = statement_cell.borrow().param_count;
        if param_array.get_length() as u32 != param_count {
            return Err(mysqli_call.create_value_error(
                native_context,
                2,
                "params",
                &format!(
                    "must consist of exactly {param_count} elements, {} present",
                    param_array.get_length()
                ),
            ));
        }
        bind_value_list(&statement_cell, &param_array);
    }
    let execute_result = statement_cell
        .borrow_mut()
        .execute_statement(native_context)?;
    if !execute_result {
        report_statement_cell(native_context, &statement_cell)?;
        execute_value = PhpValue::Bool(false);
    }
    if read_report_mode(native_context) & REPORT_INDEX != 0 {
        let (query_text, server_status) = {
            let statement_state = statement_cell.borrow();
            (
                statement_state.query_text.clone().unwrap_or_default(),
                statement_state.server_status,
            )
        };
        report_index_use(native_context, &query_text, server_status)?;
    }
    Ok(execute_value)
}

/// php-src's `zend_array_is_list()`.
fn is_list_array(param_array: &nphp_ext_api::PhpArray) -> bool {
    param_array
        .iterate_entry_items()
        .enumerate()
        .all(|(expected_index, (array_key, _))| {
            matches!(array_key, nphp_ext_api::ArrayKey::Int(int_key) if int_key == expected_index as i64)
        })
}

/// Binds the values of a list as strings (bind-in-execute).
fn bind_value_list(
    statement_cell: &Rc<RefCell<StatementState>>,
    param_array: &nphp_ext_api::PhpArray,
) {
    let param_binds = param_array
        .iterate_entry_items()
        .map(|(_, param_value)| ParamBind {
            bound_value: param_value.resolve_reference(),
            type_code: mysql_protocol::TYPE_VAR_STRING,
            is_blob_used: false,
        })
        .collect::<Vec<_>>();
    let mut statement_state = statement_cell.borrow_mut();
    if statement_state.param_count > 0 {
        statement_state.param_binds = Some(param_binds);
    }
}

/// `mysqli_execute_query()`.
pub fn run_execute_query(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let query_bytes = mysqli_call.read_bytes(native_context, 0);
    let param_value = mysqli_call.read_value(native_context, 1);
    let (_, shared_link) = fetch_link_resource(&mysqli_call.target_object, ObjectStatus::Valid)?;
    let statement_cell = Rc::new(RefCell::new(StatementState::create_statement(
        shared_link.clone(),
    )));
    // php-src's `close_stmt_and_copy_errors()`.
    let close_with_errors = |statement_cell: Rc<RefCell<StatementState>>| {
        let (error_info, affected_rows) = {
            let statement_state = statement_cell.borrow();
            (
                statement_state.error_info.clone(),
                run_on_session(&statement_state.shared_link, |mysql_session| {
                    mysql_session.affected_rows
                })
                .flatten(),
            )
        };
        drop(statement_cell);
        if let Some(client_handle) = shared_link.borrow_mut().client_handle.as_mut() {
            client_handle.store_error_info(error_info);
            if let Some(mysql_session) = client_handle.mysql_session.as_mut() {
                mysql_session.affected_rows = affected_rows;
            }
        }
    };
    if statement_cell
        .borrow_mut()
        .prepare_statement(&query_bytes)
        .is_err()
    {
        report_statement_cell(native_context, &statement_cell)?;
        close_with_errors(statement_cell);
        return Ok(PhpValue::Bool(false));
    }
    if !query_bytes.is_empty() && read_report_mode(native_context) & REPORT_INDEX != 0 {
        statement_cell.borrow_mut().query_text = Some(query_bytes.clone());
    }
    if let PhpValue::Array(param_array) = &param_value {
        if !is_list_array(param_array) {
            return Err(mysqli_call.create_value_error(
                native_context,
                3,
                "params",
                "must be a list array",
            ));
        }
        let param_count = statement_cell.borrow().param_count;
        if param_array.get_length() as u32 != param_count {
            return Err(mysqli_call.create_value_error(
                native_context,
                3,
                "params",
                &format!(
                    "must consist of exactly {param_count} elements, {} present",
                    param_array.get_length()
                ),
            ));
        }
        bind_value_list(&statement_cell, param_array);
    }
    let execute_result = statement_cell
        .borrow_mut()
        .execute_statement(native_context)?;
    let is_index_reported = read_report_mode(native_context) & REPORT_INDEX != 0;
    if !execute_result {
        report_statement_cell(native_context, &statement_cell)?;
        if is_index_reported {
            let server_status = statement_cell.borrow().server_status;
            report_index_use(native_context, &query_bytes, server_status)?;
        }
        close_with_errors(statement_cell);
        return Ok(PhpValue::Bool(false));
    }
    if statement_cell.borrow().get_field_count() == 0 {
        close_with_errors(statement_cell);
        return Ok(PhpValue::Bool(true));
    }
    if is_index_reported {
        let server_status = statement_cell.borrow().server_status;
        report_index_use(native_context, &query_bytes, server_status)?;
    }
    let result_state = statement_cell.borrow_mut().take_statement_result();
    let Some(result_state) = result_state else {
        report_statement_cell(native_context, &statement_cell)?;
        close_with_errors(statement_cell);
        return Ok(PhpValue::Bool(false));
    };
    let result_object = create_result_object(native_context, result_state)?;
    close_with_errors(statement_cell);
    Ok(PhpValue::Object(result_object))
}

/// `mysqli_stmt_fetch()`.
pub fn run_stmt_fetch(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, statement_cell) = fetch_call_statement(native_context, ObjectStatus::Valid)?;
    let fetch_result = statement_cell.borrow_mut().fetch_statement_row();
    match fetch_result {
        Some(true) => Ok(PhpValue::Bool(true)),
        None => Ok(PhpValue::Null),
        Some(false) => {
            report_statement_cell(native_context, &statement_cell)?;
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `mysqli_stmt_store_result()`.
pub fn run_stmt_store_result(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, statement_cell) = fetch_call_statement(native_context, ObjectStatus::Valid)?;
    if !statement_cell.borrow_mut().store_statement_result() {
        report_statement_cell(native_context, &statement_cell)?;
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(true))
}

/// `mysqli_stmt_get_result()`.
pub fn run_stmt_get_result(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, statement_cell) = fetch_call_statement(native_context, ObjectStatus::Valid)?;
    let result_state = statement_cell.borrow_mut().take_statement_result();
    let Some(result_state) = result_state else {
        report_statement_cell(native_context, &statement_cell)?;
        return Ok(PhpValue::Bool(false));
    };
    Ok(PhpValue::Object(create_result_object(
        native_context,
        result_state,
    )?))
}

/// `mysqli_stmt_result_metadata()`.
pub fn run_stmt_result_metadata(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, statement_cell) = fetch_call_statement(native_context, ObjectStatus::Valid)?;
    let field_items = {
        let statement_state = statement_cell.borrow();
        if statement_state.get_field_count() == 0 || !statement_state.has_result {
            None
        } else {
            Some(statement_state.field_items.clone())
        }
    };
    let Some(field_items) = field_items else {
        report_statement_cell(native_context, &statement_cell)?;
        return Ok(PhpValue::Bool(false));
    };
    Ok(PhpValue::Object(create_result_object(
        native_context,
        ResultState::create_buffered(field_items, Vec::new(), None),
    )?))
}

/// `mysqli_stmt_free_result()`.
pub fn run_stmt_free_result(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, statement_cell) = fetch_call_statement(native_context, ObjectStatus::Valid)?;
    statement_cell.borrow_mut().free_statement_result();
    Ok(PhpValue::Null)
}

/// `mysqli_stmt_reset()`.
pub fn run_stmt_reset(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, statement_cell) = fetch_call_statement(native_context, ObjectStatus::Valid)?;
    Ok(PhpValue::Bool(
        statement_cell.borrow_mut().reset_statement(),
    ))
}

/// `mysqli_stmt_close()`.
pub fn run_stmt_close(native_context: &mut dyn NativeContext) -> NativeResult {
    let (mysqli_call, statement_cell) = fetch_call_statement(native_context, ObjectStatus::Valid)?;
    statement_cell.borrow_mut().close_on_server();
    update_object_slot(&mysqli_call.target_object, |object_slot| {
        *object_slot = None
    });
    Ok(PhpValue::Bool(true))
}

/// `mysqli_stmt_data_seek()`.
pub fn run_stmt_data_seek(native_context: &mut dyn NativeContext) -> NativeResult {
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
    let statement_cell = fetch_statement_resource(&mysqli_call.target_object, ObjectStatus::Valid)?;
    if let Some((row_items, next_row)) = statement_cell.borrow_mut().stored_rows.as_mut() {
        *next_row = (row_offset as usize).min(row_items.len());
    }
    Ok(PhpValue::Null)
}

/// `mysqli_stmt_send_long_data()`.
pub fn run_stmt_send_long_data(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let param_number = mysqli_call.read_int(native_context, 0);
    let data_bytes = mysqli_call.read_bytes(native_context, 1);
    let statement_cell = fetch_statement_resource(&mysqli_call.target_object, ObjectStatus::Valid)?;
    if param_number < 0 {
        return Err(mysqli_call.create_value_error(
            native_context,
            2,
            "param_num",
            "must be greater than or equal to 0",
        ));
    }
    Ok(PhpValue::Bool(
        statement_cell
            .borrow_mut()
            .send_long_data(param_number, &data_bytes),
    ))
}

/// `mysqli_stmt_more_results()`.
pub fn run_stmt_more_results(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, statement_cell) = fetch_call_statement(native_context, ObjectStatus::Valid)?;
    let shared_link = statement_cell.borrow().shared_link.clone();
    Ok(PhpValue::Bool(
        run_on_session(&shared_link, |mysql_session| {
            mysql_session.has_more_results()
        })
        .unwrap_or(false),
    ))
}

/// `mysqli_stmt_next_result()`.
pub fn run_stmt_next_result(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, statement_cell) = fetch_call_statement(native_context, ObjectStatus::Valid)?;
    let next_result = {
        let mut statement_state = statement_cell.borrow_mut();
        let is_pending = run_on_session(&statement_state.shared_link, |mysql_session| {
            mysql_session.connection_state == ConnectionState::NextResultPending
                && mysql_session.has_more_results()
        })
        .unwrap_or(false);
        if !statement_state.has_result || !is_pending {
            false
        } else {
            statement_state.free_statement_result();
            let header_result = statement_state.run_session_step(|mysql_session| {
                mysql_session
                    .move_next_result()
                    .map(|result_header| result_header.unwrap_or(ResultHeader::Upsert))
            });
            statement_state.read_execute_response(header_result)
        }
    };
    if !next_result {
        report_statement_cell(native_context, &statement_cell)?;
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(true))
}

/// `mysqli_stmt_attr_set()`.
pub fn run_stmt_attr_set(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let attribute_number = mysqli_call.read_int(native_context, 0);
    let attribute_value = mysqli_call.read_int(native_context, 1);
    let statement_cell = fetch_statement_resource(&mysqli_call.target_object, ObjectStatus::Valid)?;
    match attribute_number {
        ATTR_UPDATE_MAX_LENGTH => {
            if attribute_value != 0 && attribute_value != 1 {
                return Err(mysqli_call.create_value_error(
                    native_context,
                    3,
                    "value",
                    "must be 0 or 1 for attribute MYSQLI_STMT_ATTR_UPDATE_MAX_LENGTH",
                ));
            }
            statement_cell.borrow_mut().update_max_length = attribute_value != 0;
        }
        ATTR_CURSOR_TYPE => {
            if attribute_value != CURSOR_TYPE_NO_CURSOR && attribute_value != CURSOR_TYPE_READ_ONLY
            {
                return Err(mysqli_call.create_value_error(
                    native_context,
                    3,
                    "value",
                    "must be one of the MYSQLI_CURSOR_TYPE_* constants for attribute MYSQLI_STMT_ATTR_CURSOR_TYPE",
                ));
            }
            statement_cell.borrow_mut().cursor_type = attribute_value;
        }
        _ => {
            return Err(mysqli_call.create_value_error(
                native_context,
                2,
                "attribute",
                "must be either MYSQLI_STMT_ATTR_UPDATE_MAX_LENGTH or MYSQLI_STMT_ATTR_CURSOR_TYPE",
            ));
        }
    }
    Ok(PhpValue::Bool(true))
}

/// `mysqli_stmt_attr_get()`.
pub fn run_stmt_attr_get(native_context: &mut dyn NativeContext) -> NativeResult {
    let mysqli_call = MysqliCall::read_call(native_context)?;
    let attribute_number = mysqli_call.read_int(native_context, 0);
    let statement_cell = fetch_statement_resource(&mysqli_call.target_object, ObjectStatus::Valid)?;
    let statement_state = statement_cell.borrow();
    Ok(PhpValue::Int(match attribute_number {
        ATTR_UPDATE_MAX_LENGTH => i64::from(statement_state.update_max_length),
        ATTR_CURSOR_TYPE => statement_state.cursor_type,
        ATTR_PREFETCH_ROWS => 1,
        _ => {
            drop(statement_state);
            return Err(mysqli_call.create_value_error(
                native_context,
                2,
                "attribute",
                "must be either MYSQLI_STMT_ATTR_UPDATE_MAX_LENGTH or MYSQLI_STMT_ATTR_CURSOR_TYPE",
            ));
        }
    }))
}

/// `mysqli_stmt_affected_rows()`.
pub fn run_stmt_affected_rows(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, statement_cell) = fetch_call_statement(native_context, ObjectStatus::Valid)?;
    Ok(convert_affected_rows(statement_cell.borrow().affected_rows))
}

/// `mysqli_stmt_insert_id()`.
pub fn run_stmt_insert_id(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, statement_cell) = fetch_call_statement(native_context, ObjectStatus::Valid)?;
    Ok(convert_unsigned_count(statement_cell.borrow().insert_id))
}

/// `mysqli_stmt_num_rows()`.
pub fn run_stmt_num_rows(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, statement_cell) = fetch_call_statement(native_context, ObjectStatus::Valid)?;
    Ok(convert_unsigned_count(
        statement_cell.borrow().get_row_count(),
    ))
}

/// `mysqli_stmt_param_count()`.
pub fn run_stmt_param_count(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, statement_cell) = fetch_call_statement(native_context, ObjectStatus::Valid)?;
    Ok(PhpValue::Int(i64::from(
        statement_cell.borrow().param_count,
    )))
}

/// `mysqli_stmt_field_count()`.
pub fn run_stmt_field_count(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, statement_cell) = fetch_call_statement(native_context, ObjectStatus::Valid)?;
    Ok(PhpValue::Int(i64::from(
        statement_cell.borrow().get_field_count(),
    )))
}

/// `mysqli_stmt_errno()`.
pub fn run_stmt_errno(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, statement_cell) = fetch_call_statement(native_context, ObjectStatus::Initialized)?;
    Ok(PhpValue::Int(i64::from(
        statement_cell.borrow().error_info.error_number,
    )))
}

/// `mysqli_stmt_error()`.
pub fn run_stmt_error(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, statement_cell) = fetch_call_statement(native_context, ObjectStatus::Initialized)?;
    Ok(PhpValue::String(
        statement_cell
            .borrow()
            .error_info
            .error_message
            .as_slice()
            .into(),
    ))
}

/// `mysqli_stmt_error_list()`.
pub fn run_stmt_error_list(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, statement_cell) = fetch_call_statement(native_context, ObjectStatus::Initialized)?;
    Ok(make_error_list(&statement_cell.borrow().error_info))
}

/// `mysqli_stmt_sqlstate()`.
pub fn run_stmt_sqlstate(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, statement_cell) = fetch_call_statement(native_context, ObjectStatus::Valid)?;
    Ok(PhpValue::from(
        statement_cell.borrow().error_info.sql_state.as_str(),
    ))
}

/// `mysqli_stmt_get_warnings()`.
pub fn run_stmt_get_warnings(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, statement_cell) = fetch_call_statement(native_context, ObjectStatus::Valid)?;
    let statement_state = statement_cell.borrow();
    create_statement_warnings(native_context, &statement_state)
}
