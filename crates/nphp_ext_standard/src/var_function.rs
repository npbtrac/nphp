//! `var_export()`, `print_r()`, `serialize()` and `unserialize()`.

use std::collections::HashMap;

use nphp_ext_api::nphp_runtime::allocation_counter;
use nphp_ext_api::nphp_runtime::float_format::{format_float, format_float_with_zero_fraction};
use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeResult, ObjectHandle,
    PhpArray, PhpReference, PhpString, PhpValue, make_string_value,
};

/// The deepest nesting `unserialize()` reads by default
/// (`unserialize_max_depth`).
const DEFAULT_UNSERIALIZE_DEPTH: i64 = 4096;

/// A property key without its visibility mangling: the name, and the
/// class (`*` for protected) when it has one.
pub fn unmangle_property_key(key_bytes: &[u8]) -> (&[u8], Option<&[u8]>) {
    if let Some(mangled_rest) = key_bytes.strip_prefix(b"\0")
        && let Some(split_index) = mangled_rest.iter().position(|key_byte| *key_byte == 0)
    {
        return (
            &mangled_rest[split_index + 1..],
            Some(&mangled_rest[..split_index]),
        );
    }
    (key_bytes, None)
}

fn read_case_name(object_handle: &ObjectHandle) -> Vec<u8> {
    match object_handle.read_property(&PhpString::from("name")) {
        Some(PhpValue::String(case_name)) => case_name.get_byte_slice().to_vec(),
        _ => Vec::new(),
    }
}

/// `var_export(mixed $value, bool $return = false): ?string`
pub fn run_var_export(native_context: &mut dyn NativeContext) -> NativeResult {
    let exported_value = native_context.read_argument(0);
    let should_return = native_context.read_bool_argument(1);
    let mut export_state = ExportState {
        output_bytes: Vec::new(),
        visiting_array_items: Vec::new(),
        visiting_object_items: Vec::new(),
        serialize_precision: native_context.get_runtime_setting().serialize_precision,
    };
    export_value(native_context, &mut export_state, &exported_value, 1)?;
    if should_return {
        return Ok(make_string_value(&export_state.output_bytes));
    }
    native_context.write_output(&export_state.output_bytes);
    Ok(PhpValue::Null)
}

struct ExportState {
    output_bytes: Vec<u8>,
    visiting_array_items: Vec<usize>,
    visiting_object_items: Vec<u32>,
    serialize_precision: i32,
}

/// A string as `var_export()` writes it: single-quoted, with NUL bytes
/// spliced in as `"\0"`.
fn append_exported_string(output_bytes: &mut Vec<u8>, string_bytes: &[u8]) {
    output_bytes.push(b'\'');
    for string_byte in string_bytes {
        match string_byte {
            b'\'' | b'\\' => {
                output_bytes.push(b'\\');
                output_bytes.push(*string_byte);
            }
            0 => output_bytes.extend_from_slice(b"' . \"\\0\" . '"),
            other_byte => output_bytes.push(*other_byte),
        }
    }
    output_bytes.push(b'\'');
}

fn append_spaces(output_bytes: &mut Vec<u8>, space_count: usize) {
    output_bytes.extend(std::iter::repeat_n(b' ', space_count));
}

fn export_value(
    native_context: &mut dyn NativeContext,
    export_state: &mut ExportState,
    exported_value: &PhpValue,
    nesting_level: usize,
) -> Result<(), NativeError> {
    match exported_value {
        // php-src exports a resource as NULL, without a warning.
        PhpValue::Null | PhpValue::Uninitialized | PhpValue::Resource(_) => {
            export_state.output_bytes.extend_from_slice(b"NULL")
        }
        PhpValue::Bool(bool_value) => export_state.output_bytes.extend_from_slice(if *bool_value {
            b"true"
        } else {
            b"false"
        }),
        PhpValue::Int(int_value) => export_state
            .output_bytes
            .extend_from_slice(int_value.to_string().as_bytes()),
        PhpValue::Float(float_value) => export_state.output_bytes.extend_from_slice(
            format_float_with_zero_fraction(*float_value, export_state.serialize_precision)
                .as_bytes(),
        ),
        PhpValue::String(string_value) => append_exported_string(
            &mut export_state.output_bytes,
            string_value.get_byte_slice(),
        ),
        PhpValue::Reference(php_reference) => export_value(
            native_context,
            export_state,
            &php_reference.get_value(),
            nesting_level,
        )?,
        PhpValue::Array(array_value) => {
            if export_state
                .visiting_array_items
                .contains(&array_value.get_storage_id())
            {
                native_context.report_diagnostic(
                    nphp_ext_api::DiagnosticLevel::Warning,
                    "var_export does not handle circular references".to_string(),
                );
                export_state.output_bytes.extend_from_slice(b"NULL");
                return Ok(());
            }
            export_state
                .visiting_array_items
                .push(array_value.get_storage_id());
            if nesting_level > 1 {
                export_state.output_bytes.push(b'\n');
                append_spaces(&mut export_state.output_bytes, nesting_level - 1);
            }
            export_state.output_bytes.extend_from_slice(b"array (\n");
            for (array_key, element_value) in array_value.iterate_entry_items() {
                append_spaces(&mut export_state.output_bytes, nesting_level + 1);
                match &array_key {
                    ArrayKey::Int(int_key) => export_state
                        .output_bytes
                        .extend_from_slice(int_key.to_string().as_bytes()),
                    ArrayKey::String(string_key) => append_exported_string(
                        &mut export_state.output_bytes,
                        string_key.get_byte_slice(),
                    ),
                }
                export_state.output_bytes.extend_from_slice(b" => ");
                export_value(
                    native_context,
                    export_state,
                    element_value,
                    nesting_level + 2,
                )?;
                export_state.output_bytes.extend_from_slice(b",\n");
            }
            if nesting_level > 1 {
                append_spaces(&mut export_state.output_bytes, nesting_level - 1);
            }
            export_state.output_bytes.push(b')');
            export_state.visiting_array_items.pop();
        }
        PhpValue::Object(object_handle) => {
            if export_state
                .visiting_object_items
                .contains(&object_handle.get_object_id())
            {
                native_context.report_diagnostic(
                    nphp_ext_api::DiagnosticLevel::Warning,
                    "var_export does not handle circular references".to_string(),
                );
                export_state.output_bytes.extend_from_slice(b"NULL");
                return Ok(());
            }
            if nesting_level > 1 {
                export_state.output_bytes.push(b'\n');
                append_spaces(&mut export_state.output_bytes, nesting_level - 1);
            }
            let class_name = object_handle.get_display_class_name();
            if object_handle.is_uncomparable() {
                // An enum case.
                export_state.output_bytes.push(b'\\');
                export_state
                    .output_bytes
                    .extend_from_slice(class_name.as_bytes());
                export_state.output_bytes.extend_from_slice(b"::");
                export_state
                    .output_bytes
                    .extend_from_slice(&read_case_name(object_handle));
                return Ok(());
            }
            let is_standard_object = class_name == "stdClass";
            if is_standard_object {
                export_state
                    .output_bytes
                    .extend_from_slice(b"(object) array(\n");
            } else {
                export_state.output_bytes.push(b'\\');
                export_state
                    .output_bytes
                    .extend_from_slice(class_name.as_bytes());
                export_state
                    .output_bytes
                    .extend_from_slice(b"::__set_state(array(\n");
            }
            export_state
                .visiting_object_items
                .push(object_handle.get_object_id());
            let resolved_object = native_context.resolve_lazy_object(object_handle)?;
            let property_table = native_context.read_shown_properties(&resolved_object)?;
            for (property_key, property_value) in property_table.iterate_entry_items() {
                if matches!(property_value, PhpValue::Uninitialized) {
                    continue;
                }
                append_spaces(&mut export_state.output_bytes, nesting_level + 2);
                match &property_key {
                    ArrayKey::Int(int_key) => export_state
                        .output_bytes
                        .extend_from_slice(int_key.to_string().as_bytes()),
                    ArrayKey::String(string_key) => {
                        let (property_name, _) = unmangle_property_key(string_key.get_byte_slice());
                        append_exported_string(&mut export_state.output_bytes, property_name)
                    }
                }
                export_state.output_bytes.extend_from_slice(b" => ");
                export_value(
                    native_context,
                    export_state,
                    property_value,
                    nesting_level + 2,
                )?;
                export_state.output_bytes.extend_from_slice(b",\n");
            }
            export_state.visiting_object_items.pop();
            if nesting_level > 1 {
                append_spaces(&mut export_state.output_bytes, nesting_level - 1);
            }
            export_state
                .output_bytes
                .extend_from_slice(if is_standard_object { b")" } else { b"))" });
        }
    }
    Ok(())
}

/// `print_r(mixed $value, bool $return = false): string|true`
pub fn run_print_r(native_context: &mut dyn NativeContext) -> NativeResult {
    let printed_value = native_context.read_argument(0);
    let should_return = native_context.read_bool_argument(1);
    let mut print_state = PrintState {
        output_bytes: Vec::new(),
        visiting_array_items: Vec::new(),
        visiting_object_items: Vec::new(),
        precision: native_context.get_runtime_setting().precision,
    };
    print_value(native_context, &mut print_state, &printed_value, 0)?;
    if should_return {
        return Ok(make_string_value(&print_state.output_bytes));
    }
    native_context.write_output(&print_state.output_bytes);
    Ok(PhpValue::Bool(true))
}

struct PrintState {
    output_bytes: Vec<u8>,
    visiting_array_items: Vec<usize>,
    visiting_object_items: Vec<u32>,
    precision: i32,
}

fn print_value(
    native_context: &mut dyn NativeContext,
    print_state: &mut PrintState,
    printed_value: &PhpValue,
    indent_width: usize,
) -> Result<(), NativeError> {
    match printed_value {
        PhpValue::Array(array_value) => {
            print_state.output_bytes.extend_from_slice(b"Array\n");
            if print_state
                .visiting_array_items
                .contains(&array_value.get_storage_id())
            {
                print_state.output_bytes.extend_from_slice(b" *RECURSION*");
                return Ok(());
            }
            print_state
                .visiting_array_items
                .push(array_value.get_storage_id());
            print_hash(
                native_context,
                print_state,
                array_value,
                indent_width,
                false,
            )?;
            print_state.visiting_array_items.pop();
        }
        PhpValue::Object(object_handle) => {
            print_state
                .output_bytes
                .extend_from_slice(object_handle.get_display_class_name().as_bytes());
            if object_handle.is_uncomparable() {
                print_state.output_bytes.extend_from_slice(b" Enum");
                if let Some(case_value) = object_handle.read_property(&PhpString::from("value")) {
                    print_state
                        .output_bytes
                        .extend_from_slice(match case_value {
                            PhpValue::Int(_) => b":int",
                            _ => b":string",
                        });
                }
                print_state.output_bytes.push(b'\n');
            } else {
                print_state.output_bytes.extend_from_slice(b" Object\n");
            }
            if print_state
                .visiting_object_items
                .contains(&object_handle.get_object_id())
            {
                print_state.output_bytes.extend_from_slice(b" *RECURSION*");
                return Ok(());
            }
            let property_table = native_context.read_debug_properties(object_handle)?;
            print_state
                .visiting_object_items
                .push(object_handle.get_object_id());
            print_hash(
                native_context,
                print_state,
                &property_table,
                indent_width,
                true,
            )?;
            print_state.visiting_object_items.pop();
        }
        PhpValue::Reference(php_reference) => print_value(
            native_context,
            print_state,
            &php_reference.get_value(),
            indent_width,
        )?,
        PhpValue::Float(float_value) => print_state
            .output_bytes
            .extend_from_slice(format_float(*float_value, print_state.precision).as_bytes()),
        other_value => {
            let string_value = native_context.convert_to_string(other_value)?;
            print_state
                .output_bytes
                .extend_from_slice(string_value.get_byte_slice());
        }
    }
    Ok(())
}

fn print_hash(
    native_context: &mut dyn NativeContext,
    print_state: &mut PrintState,
    hash_array: &PhpArray,
    indent_width: usize,
    is_object: bool,
) -> Result<(), NativeError> {
    append_spaces(&mut print_state.output_bytes, indent_width);
    print_state.output_bytes.extend_from_slice(b"(\n");
    for (array_key, element_value) in hash_array.iterate_entry_items() {
        append_spaces(&mut print_state.output_bytes, indent_width + 4);
        print_state.output_bytes.push(b'[');
        match &array_key {
            ArrayKey::Int(int_key) => print_state
                .output_bytes
                .extend_from_slice(int_key.to_string().as_bytes()),
            ArrayKey::String(string_key) if is_object => {
                let (property_name, class_part) =
                    unmangle_property_key(string_key.get_byte_slice());
                print_state.output_bytes.extend_from_slice(property_name);
                match class_part {
                    Some(b"*") => print_state.output_bytes.extend_from_slice(b":protected"),
                    Some(class_name) => {
                        print_state.output_bytes.push(b':');
                        print_state.output_bytes.extend_from_slice(class_name);
                        print_state.output_bytes.extend_from_slice(b":private");
                    }
                    None => {}
                }
            }
            ArrayKey::String(string_key) => print_state
                .output_bytes
                .extend_from_slice(string_key.get_byte_slice()),
        }
        print_state.output_bytes.extend_from_slice(b"] => ");
        print_value(native_context, print_state, element_value, indent_width + 8)?;
        print_state.output_bytes.push(b'\n');
    }
    append_spaces(&mut print_state.output_bytes, indent_width);
    print_state.output_bytes.extend_from_slice(b")\n");
    Ok(())
}

/// What `serialize()` has numbered so far: PHP numbers every value it
/// writes, and writes `r:n;` for an object seen before and `R:n;` for a
/// reference seen before.
#[derive(Default)]
struct SerializeState {
    value_count: i64,
    object_number_map: HashMap<u32, i64>,
    reference_items: Vec<(PhpReference, i64)>,
}

/// `serialize(mixed $value): string`
pub fn run_serialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let serialized_value = native_context.read_argument(0);
    let mut output_bytes = Vec::new();
    let mut serialize_state = SerializeState::default();
    let serialize_precision = native_context.get_runtime_setting().serialize_precision;
    serialize_value(
        native_context,
        &mut serialize_state,
        &serialized_value,
        &mut output_bytes,
        serialize_precision,
    )?;
    Ok(make_string_value(&output_bytes))
}

/// php-src's `php_var_serialize()` with one `php_serialize_data_t` kept
/// across several values: the session serializers write each variable of
/// `$_SESSION` in turn, and a value seen in an earlier one is written as a
/// back-reference (`r:n;`, `R:n;`) counted across all of them.
pub struct SharedValueSerializer {
    serialize_state: SerializeState,
    serialize_precision: i32,
}

impl SharedValueSerializer {
    pub fn new(native_context: &dyn NativeContext) -> Self {
        Self {
            serialize_state: SerializeState::default(),
            serialize_precision: native_context.get_runtime_setting().serialize_precision,
        }
    }

    /// Appends one value, as `serialize()` writes it.
    pub fn append_value(
        &mut self,
        native_context: &mut dyn NativeContext,
        serialized_value: &PhpValue,
        output_bytes: &mut Vec<u8>,
    ) -> Result<(), NativeError> {
        serialize_value(
            native_context,
            &mut self.serialize_state,
            serialized_value,
            output_bytes,
            self.serialize_precision,
        )
    }
}

/// php-src's `php_var_unserialize()` with one `php_unserialize_data_t`
/// kept across several values read one after the other from the same
/// bytes (the session decoders): an `R:n;` or `r:n;` may point at a value
/// read before, and the `__unserialize()` and `__wakeup()` calls wait for
/// [`Self::finish_values`]. Malformed data gives no warning (the caller
/// decides).
pub struct SharedValueUnserializer<'source> {
    unserialize_state: UnserializeState<'source>,
    root_items: Vec<PhpReference>,
}

impl<'source> SharedValueUnserializer<'source> {
    pub fn new(source_bytes: &'source [u8]) -> Self {
        Self {
            unserialize_state: UnserializeState {
                source_bytes,
                read_offset: 0,
                value_items: Vec::new(),
                allowed_class: AllowedClass::Every,
                maximum_depth: DEFAULT_UNSERIALIZE_DEPTH,
                pending_call_items: Vec::new(),
                failed_message: None,
            },
            root_items: Vec::new(),
        }
    }

    /// Where the next value starts.
    pub fn get_read_offset(&self) -> usize {
        self.unserialize_state.read_offset
    }

    /// Moves to `read_offset` (past a variable's name).
    pub fn set_read_offset(&mut self, read_offset: usize) {
        self.unserialize_state.read_offset =
            read_offset.min(self.unserialize_state.source_bytes.len());
    }

    /// Reads the value at the read offset; false when it is malformed.
    /// The values read are kept, in order, for [`Self::finish_values`].
    pub fn read_next_value(
        &mut self,
        native_context: &mut dyn NativeContext,
    ) -> Result<bool, NativeError> {
        match read_serialized_value(native_context, &mut self.unserialize_state, 0)? {
            Some(root_cell) => {
                self.root_items.push(root_cell);
                Ok(true)
            }
            None => Ok(false),
        }
    }

    /// Makes the delayed `__unserialize()` and `__wakeup()` calls (when
    /// `should_wake` is set: not after malformed data), then returns the
    /// values read, in order. A value another one refers to with `R:`
    /// stays a reference, so both keep sharing it.
    pub fn finish_values(
        mut self,
        native_context: &mut dyn NativeContext,
        should_wake: bool,
    ) -> Result<Vec<PhpValue>, NativeError> {
        if should_wake {
            for (object_handle, data_array) in
                std::mem::take(&mut self.unserialize_state.pending_call_items)
            {
                match data_array {
                    Some(data_array) => {
                        native_context.call_method(
                            &object_handle,
                            "__unserialize",
                            vec![PhpValue::Array(data_array)],
                        )?;
                    }
                    None => {
                        native_context.call_method(&object_handle, "__wakeup", Vec::new())?;
                    }
                }
            }
        }
        let root_items = std::mem::take(&mut self.root_items);
        drop(self);
        Ok(root_items
            .into_iter()
            .map(|root_cell| {
                let inner_value = unwrap_single_reference(root_cell.get_value());
                if root_cell.get_binding_count() > 1 {
                    root_cell.set_value(inner_value);
                    PhpValue::Reference(root_cell)
                } else {
                    inner_value
                }
            })
            .collect())
    }
}

fn append_serialized_string(output_bytes: &mut Vec<u8>, string_bytes: &[u8]) {
    output_bytes.extend_from_slice(format!("s:{}:\"", string_bytes.len()).as_bytes());
    output_bytes.extend_from_slice(string_bytes);
    output_bytes.extend_from_slice(b"\";");
}

fn append_serialized_key(output_bytes: &mut Vec<u8>, array_key: &ArrayKey) {
    match array_key {
        ArrayKey::Int(int_key) => {
            output_bytes.extend_from_slice(format!("i:{int_key};").as_bytes())
        }
        ArrayKey::String(string_key) => {
            append_serialized_string(output_bytes, string_key.get_byte_slice())
        }
    }
}

fn serialize_value(
    native_context: &mut dyn NativeContext,
    serialize_state: &mut SerializeState,
    serialized_value: &PhpValue,
    output_bytes: &mut Vec<u8>,
    serialize_precision: i32,
) -> Result<(), NativeError> {
    serialize_state.value_count += 1;
    let plain_value = match serialized_value {
        PhpValue::Reference(php_reference) => {
            if let Some((_, value_number)) = serialize_state
                .reference_items
                .iter()
                .find(|(seen_reference, _)| seen_reference.is_same_reference(php_reference))
            {
                serialize_state.value_count -= 1;
                output_bytes.extend_from_slice(format!("R:{value_number};").as_bytes());
                return Ok(());
            }
            serialize_state
                .reference_items
                .push((php_reference.clone(), serialize_state.value_count));
            let inner_value = php_reference.get_value();
            if let PhpValue::Object(object_handle) = &inner_value {
                serialize_state
                    .object_number_map
                    .entry(object_handle.get_object_id())
                    .or_insert(serialize_state.value_count);
            }
            inner_value
        }
        other_value => other_value.clone(),
    };
    match &plain_value {
        PhpValue::Null | PhpValue::Uninitialized => output_bytes.extend_from_slice(b"N;"),
        PhpValue::Resource(_) => output_bytes.extend_from_slice(b"i:0;"),
        PhpValue::Bool(bool_value) => {
            output_bytes.extend_from_slice(if *bool_value { b"b:1;" } else { b"b:0;" })
        }
        PhpValue::Int(int_value) => {
            output_bytes.extend_from_slice(format!("i:{int_value};").as_bytes())
        }
        PhpValue::Float(float_value) => {
            output_bytes.extend_from_slice(b"d:");
            output_bytes
                .extend_from_slice(format_float(*float_value, serialize_precision).as_bytes());
            output_bytes.push(b';');
        }
        PhpValue::String(string_value) => {
            append_serialized_string(output_bytes, string_value.get_byte_slice())
        }
        PhpValue::Array(array_value) => {
            output_bytes.extend_from_slice(format!("a:{}:{{", array_value.get_length()).as_bytes());
            for (array_key, element_value) in array_value.iterate_entry_items() {
                append_serialized_key(output_bytes, &array_key);
                serialize_value(
                    native_context,
                    serialize_state,
                    element_value,
                    output_bytes,
                    serialize_precision,
                )?;
            }
            output_bytes.push(b'}');
        }
        PhpValue::Reference(_) => unreachable!("resolved above"),
        PhpValue::Object(object_handle) => {
            if !serialized_value.is_reference() {
                if let Some(value_number) = serialize_state
                    .object_number_map
                    .get(&object_handle.get_object_id())
                {
                    output_bytes.extend_from_slice(format!("r:{value_number};").as_bytes());
                    return Ok(());
                }
                serialize_state
                    .object_number_map
                    .insert(object_handle.get_object_id(), serialize_state.value_count);
            }
            serialize_object(
                native_context,
                serialize_state,
                object_handle,
                output_bytes,
                serialize_precision,
            )?;
        }
    }
    Ok(())
}

fn serialize_object(
    native_context: &mut dyn NativeContext,
    serialize_state: &mut SerializeState,
    object_handle: &ObjectHandle,
    output_bytes: &mut Vec<u8>,
    serialize_precision: i32,
) -> Result<(), NativeError> {
    let class_name = object_handle.get_class_name();
    let display_name = object_handle.get_display_class_name();
    if object_handle.is_uncomparable() {
        let mut case_text = display_name.as_bytes().to_vec();
        case_text.push(b':');
        case_text.extend_from_slice(&read_case_name(object_handle));
        output_bytes.extend_from_slice(format!("E:{}:\"", case_text.len()).as_bytes());
        output_bytes.extend_from_slice(&case_text);
        output_bytes.extend_from_slice(b"\";");
        return Ok(());
    }
    if class_name.get_byte_slice().contains(&0)
        || is_unserializable_class(display_name.to_ascii_lowercase().as_bytes())
        || native_context.is_instance_of(object_handle, "SimpleXMLElement")
    {
        let shown_name = if class_name.get_byte_slice().contains(&0) {
            "class@anonymous".to_string()
        } else {
            display_name.clone()
        };
        return Err(NativeError::create_throw(
            "Exception",
            format!("Serialization of '{shown_name}' is not allowed"),
        ));
    }
    // An incomplete class keeps the name it was read with.
    let mut written_name = display_name.as_bytes().to_vec();
    if display_name == "__PHP_Incomplete_Class"
        && let Some(PhpValue::String(original_name)) =
            object_handle.read_property(&PhpString::from("__PHP_Incomplete_Class_Name"))
    {
        written_name = original_name.get_byte_slice().to_vec();
    }
    if native_context.has_method(object_handle, "__serialize") {
        let data_value = native_context.call_method(object_handle, "__serialize", Vec::new())?;
        let PhpValue::Array(data_array) = data_value else {
            return Err(NativeError::create_type_error(format!(
                "{display_name}::__serialize() must return an array"
            )));
        };
        output_bytes.extend_from_slice(format!("O:{}:\"", written_name.len()).as_bytes());
        output_bytes.extend_from_slice(&written_name);
        output_bytes.extend_from_slice(format!("\":{}:{{", data_array.get_length()).as_bytes());
        for (array_key, element_value) in data_array.iterate_entry_items() {
            append_serialized_key(output_bytes, &array_key);
            serialize_value(
                native_context,
                serialize_state,
                element_value,
                output_bytes,
                serialize_precision,
            )?;
        }
        output_bytes.push(b'}');
        return Ok(());
    }
    if native_context.is_instance_of(object_handle, "Serializable") {
        let data_value = native_context.call_method(object_handle, "serialize", Vec::new())?;
        match data_value {
            PhpValue::String(data_text) => {
                output_bytes.extend_from_slice(format!("C:{}:\"", written_name.len()).as_bytes());
                output_bytes.extend_from_slice(&written_name);
                output_bytes
                    .extend_from_slice(format!("\":{}:{{", data_text.get_length()).as_bytes());
                output_bytes.extend_from_slice(data_text.get_byte_slice());
                output_bytes.push(b'}');
            }
            PhpValue::Null => output_bytes.extend_from_slice(b"N;"),
            _ => {
                return Err(NativeError::create_throw(
                    "Exception",
                    format!("{display_name}::serialize() must return a string or NULL"),
                ));
            }
        }
        return Ok(());
    }
    let mut property_table = read_serialized_properties(native_context, object_handle)?;
    if display_name == "__PHP_Incomplete_Class" {
        property_table.remove_value(&ArrayKey::String(PhpString::from(
            "__PHP_Incomplete_Class_Name",
        )));
    }
    if native_context.has_method(object_handle, "__sleep") {
        let sleep_value = native_context.call_method(object_handle, "__sleep", Vec::new())?;
        let PhpValue::Array(name_array) = sleep_value else {
            native_context.report_diagnostic(
                nphp_ext_api::DiagnosticLevel::Warning,
                "serialize(): __sleep should return an array only containing the names of instance-variables to serialize".to_string(),
            );
            output_bytes.extend_from_slice(b"N;");
            return Ok(());
        };
        let mut chosen_items: Vec<(PhpString, PhpValue)> = Vec::new();
        for (_, name_value) in name_array.iterate_entry_items() {
            let PhpValue::String(property_name) = name_value.resolve_reference() else {
                native_context.report_diagnostic(
                    nphp_ext_api::DiagnosticLevel::Warning,
                    format!("serialize(): {display_name}::__sleep() should return an array only containing the names of instance-variables to serialize"),
                );
                continue;
            };
            let mut candidate_keys = vec![property_name.clone()];
            let mut protected_key = b"\0*\0".to_vec();
            protected_key.extend_from_slice(property_name.get_byte_slice());
            candidate_keys.push(PhpString::from(protected_key));
            let mut private_key = vec![0u8];
            private_key.extend_from_slice(class_name.get_byte_slice());
            private_key.push(0);
            private_key.extend_from_slice(property_name.get_byte_slice());
            candidate_keys.push(PhpString::from(private_key));
            let found_item = candidate_keys.into_iter().find_map(|candidate_key| {
                property_table
                    .get_value(&ArrayKey::String(candidate_key.clone()))
                    .filter(|property_value| !matches!(property_value, PhpValue::Uninitialized))
                    .map(|property_value| (candidate_key, property_value.clone()))
            });
            match found_item {
                Some(found_item) => chosen_items.push(found_item),
                None => native_context.report_diagnostic(
                    nphp_ext_api::DiagnosticLevel::Warning,
                    format!(
                        "serialize(): \"{}\" returned as member variable from __sleep() but does not exist",
                        property_name.convert_to_lossy_text()
                    ),
                ),
            }
        }
        output_bytes.extend_from_slice(format!("O:{}:\"", written_name.len()).as_bytes());
        output_bytes.extend_from_slice(&written_name);
        output_bytes.extend_from_slice(format!("\":{}:{{", chosen_items.len()).as_bytes());
        for (property_key, property_value) in chosen_items {
            append_serialized_string(output_bytes, property_key.get_byte_slice());
            serialize_value(
                native_context,
                serialize_state,
                &property_value,
                output_bytes,
                serialize_precision,
            )?;
        }
        output_bytes.push(b'}');
        return Ok(());
    }
    let property_items: Vec<(ArrayKey, PhpValue)> = property_table
        .iterate_entry_items()
        .filter(|(_, property_value)| !matches!(property_value, PhpValue::Uninitialized))
        .map(|(property_key, property_value)| (property_key, property_value.clone()))
        .collect();
    output_bytes.extend_from_slice(format!("O:{}:\"", written_name.len()).as_bytes());
    output_bytes.extend_from_slice(&written_name);
    output_bytes.extend_from_slice(format!("\":{}:{{", property_items.len()).as_bytes());
    for (property_key, property_value) in property_items {
        append_serialized_key(output_bytes, &property_key);
        serialize_value(
            native_context,
            serialize_state,
            &property_value,
            output_bytes,
            serialize_precision,
        )?;
    }
    output_bytes.push(b'}');
    Ok(())
}

/// Which classes `unserialize()` may create objects of.
enum AllowedClass {
    Every,
    NoneAllowed,
    Listed(Vec<Vec<u8>>),
}

/// A value read by `unserialize()` that may still become the target of
/// an `R:` reference: every value lives in a reference cell until the
/// end, and cells nothing else shares are unwrapped then.
struct UnserializeState<'source> {
    source_bytes: &'source [u8],
    read_offset: usize,
    value_items: Vec<PhpReference>,
    allowed_class: AllowedClass,
    maximum_depth: i64,
    /// `__unserialize()` and `__wakeup()` calls, made after everything is
    /// read.
    pending_call_items: Vec<(ObjectHandle, Option<PhpArray>)>,
    failed_message: Option<String>,
}

/// `unserialize(string $data, array $options = []): mixed`
pub fn run_unserialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let option_array = native_context.read_array_argument(1);
    let mut allowed_class = AllowedClass::Every;
    let mut maximum_depth = DEFAULT_UNSERIALIZE_DEPTH;
    if let Some(allowed_value) =
        option_array.get_value(&ArrayKey::String(PhpString::from("allowed_classes")))
    {
        allowed_class = match allowed_value.resolve_reference() {
            PhpValue::Bool(true) => AllowedClass::Every,
            PhpValue::Bool(false) => AllowedClass::NoneAllowed,
            PhpValue::Array(name_array) => {
                let mut name_items = Vec::new();
                for (_, name_value) in name_array.iterate_entry_items() {
                    match name_value.resolve_reference() {
                        PhpValue::String(class_name) => {
                            name_items.push(class_name.get_byte_slice().to_ascii_lowercase())
                        }
                        other_value => {
                            return Err(NativeError::create_type_error(format!(
                                "unserialize(): Option \"allowed_classes\" must be an array of class names, {} given",
                                other_value.get_type_name()
                            )));
                        }
                    }
                }
                AllowedClass::Listed(name_items)
            }
            other_value => {
                return Err(NativeError::create_type_error(format!(
                    "unserialize(): Option \"allowed_classes\" must be an array or of type bool, {} given",
                    other_value.get_type_name()
                )));
            }
        };
    }
    if let Some(depth_value) =
        option_array.get_value(&ArrayKey::String(PhpString::from("max_depth")))
    {
        match depth_value.resolve_reference() {
            PhpValue::Int(depth_limit) if depth_limit >= 0 => {
                maximum_depth = if depth_limit == 0 {
                    i64::MAX
                } else {
                    depth_limit
                }
            }
            PhpValue::Int(_) => {
                return Err(NativeError::create_value_error(
                    "unserialize(): Option \"max_depth\" must be greater than or equal to 0",
                ));
            }
            other_value => {
                return Err(NativeError::create_type_error(format!(
                    "unserialize(): Option \"max_depth\" must be of type int, {} given",
                    other_value.get_type_name()
                )));
            }
        }
    }
    let source_bytes = source_text.get_byte_slice();
    let mut unserialize_state = UnserializeState {
        source_bytes,
        read_offset: 0,
        value_items: Vec::new(),
        allowed_class,
        maximum_depth,
        pending_call_items: Vec::new(),
        failed_message: None,
    };
    if source_bytes.is_empty() {
        return Ok(PhpValue::Bool(false));
    }
    let read_result = read_serialized_value(native_context, &mut unserialize_state, 0);
    let root_cell = match read_result {
        Ok(Some(root_cell)) => root_cell,
        Ok(None) => {
            let warning_text = unserialize_state.failed_message.take().unwrap_or_else(|| {
                format!(
                    "Error at offset {} of {} bytes",
                    unserialize_state.read_offset,
                    source_bytes.len()
                )
            });
            native_context.report_warning(&warning_text);
            return Ok(PhpValue::Bool(false));
        }
        Err(native_error) => return Err(native_error),
    };
    for (object_handle, data_array) in std::mem::take(&mut unserialize_state.pending_call_items) {
        match data_array {
            Some(data_array) => {
                native_context.call_method(
                    &object_handle,
                    "__unserialize",
                    vec![PhpValue::Array(data_array)],
                )?;
            }
            None => {
                native_context.call_method(&object_handle, "__wakeup", Vec::new())?;
            }
        }
    }
    if unserialize_state.read_offset < source_bytes.len() {
        native_context.report_warning(&format!(
            "Extra data starting at offset {} of {} bytes",
            unserialize_state.read_offset,
            source_bytes.len()
        ));
    }
    let root_value = root_cell.get_value();
    drop(unserialize_state);
    Ok(unwrap_single_reference(root_value))
}

/// Unwraps the reference cells `unserialize()` made that nothing else
/// shares, in arrays (objects' properties are unwrapped as they are set).
fn unwrap_single_reference(php_value: PhpValue) -> PhpValue {
    match php_value {
        PhpValue::Reference(php_reference) if php_reference.get_binding_count() <= 1 => {
            unwrap_single_reference(php_reference.get_value())
        }
        PhpValue::Array(array_value) => {
            if !array_value.iterate_entry_items().any(|(_, element_value)| {
                element_value.is_reference() || matches!(element_value, PhpValue::Array(_))
            }) {
                return PhpValue::Array(array_value);
            }
            let mut result_array = PhpArray::create_empty();
            for (array_key, element_value) in array_value.iterate_entry_items() {
                result_array.set_value(array_key, unwrap_single_reference(element_value.clone()));
            }
            PhpValue::Array(result_array)
        }
        other_value => other_value,
    }
}

impl UnserializeState<'_> {
    fn read_byte(&self) -> Option<u8> {
        self.source_bytes.get(self.read_offset).copied()
    }

    fn expect_byte(&mut self, expected_byte: u8) -> Option<()> {
        if self.read_byte() == Some(expected_byte) {
            self.read_offset += 1;
            Some(())
        } else {
            None
        }
    }

    /// Digits (with a sign) up to `terminator_byte`.
    fn read_integer_until(&mut self, terminator_byte: u8) -> Option<i64> {
        let start_offset = self.read_offset;
        if matches!(self.read_byte(), Some(b'-' | b'+')) {
            self.read_offset += 1;
        }
        while self
            .read_byte()
            .is_some_and(|digit_byte| digit_byte.is_ascii_digit())
        {
            self.read_offset += 1;
        }
        let digit_text =
            std::str::from_utf8(&self.source_bytes[start_offset..self.read_offset]).ok()?;
        let parsed_value = digit_text.parse::<i64>().ok()?;
        self.expect_byte(terminator_byte)?;
        Some(parsed_value)
    }

    fn read_length_prefixed_bytes(&mut self) -> Option<Vec<u8>> {
        let byte_length = self.read_integer_until(b':')?;
        if byte_length < 0 {
            return None;
        }
        self.expect_byte(b'"')?;
        let end_offset = self.read_offset.checked_add(byte_length as usize)?;
        let string_bytes = self
            .source_bytes
            .get(self.read_offset..end_offset)?
            .to_vec();
        self.read_offset = end_offset;
        self.expect_byte(b'"')?;
        Some(string_bytes)
    }

    fn is_class_allowed(&self, lower_name: &[u8]) -> bool {
        match &self.allowed_class {
            AllowedClass::Every => true,
            AllowedClass::NoneAllowed => false,
            AllowedClass::Listed(name_items) => name_items
                .iter()
                .any(|allowed_name| allowed_name == lower_name),
        }
    }
}

/// Reads one value; `Ok(None)` for malformed data (the caller warns).
fn read_serialized_value(
    native_context: &mut dyn NativeContext,
    unserialize_state: &mut UnserializeState<'_>,
    nesting_depth: i64,
) -> Result<Option<PhpReference>, NativeError> {
    // php-src's reader stops when an allocation fails at `memory_limit`.
    if allocation_counter::has_pending_limit_error() {
        return Err(NativeError::create_limit_error());
    }
    let value_start = unserialize_state.read_offset;
    let Some(type_byte) = unserialize_state.read_byte() else {
        return Ok(None);
    };
    if type_byte == b'N' {
        unserialize_state.read_offset += 1;
        if unserialize_state.expect_byte(b';').is_none() {
            return Ok(None);
        }
        return Ok(Some(push_value(unserialize_state, PhpValue::Null)));
    }
    unserialize_state.read_offset += 1;
    if unserialize_state.expect_byte(b':').is_none() {
        unserialize_state.read_offset = value_start;
        return Ok(None);
    }
    let read_value = match type_byte {
        b'b' => match unserialize_state.read_integer_until(b';') {
            Some(0) => Some(PhpValue::Bool(false)),
            Some(1) => Some(PhpValue::Bool(true)),
            _ => None,
        },
        b'i' => unserialize_state
            .read_integer_until(b';')
            .map(PhpValue::Int),
        b'd' => {
            let number_start = unserialize_state.read_offset;
            while unserialize_state
                .read_byte()
                .is_some_and(|number_byte| number_byte != b';')
            {
                unserialize_state.read_offset += 1;
            }
            let number_text = std::str::from_utf8(
                &unserialize_state.source_bytes[number_start..unserialize_state.read_offset],
            )
            .unwrap_or("");
            let parsed_value = match number_text {
                "INF" => Some(f64::INFINITY),
                "-INF" => Some(f64::NEG_INFINITY),
                "NAN" => Some(f64::NAN),
                other_text => other_text.parse::<f64>().ok(),
            };
            match (parsed_value, unserialize_state.expect_byte(b';')) {
                (Some(float_value), Some(())) => Some(PhpValue::Float(float_value)),
                _ => None,
            }
        }
        b's' => {
            // The error offsets follow php-src's reader.
            let Some(byte_length) = unserialize_state.read_integer_until(b':') else {
                unserialize_state.read_offset = value_start;
                return Ok(None);
            };
            if byte_length < 0 || unserialize_state.expect_byte(b'"').is_none() {
                unserialize_state.read_offset = value_start;
                return Ok(None);
            }
            let content_start = unserialize_state.read_offset;
            if unserialize_state.source_bytes.len() - content_start < byte_length as usize {
                unserialize_state.read_offset = value_start + 2;
                return Ok(None);
            }
            unserialize_state.read_offset += byte_length as usize;
            if unserialize_state.expect_byte(b'"').is_none() {
                return Ok(None);
            }
            if unserialize_state.expect_byte(b';').is_none() {
                return Ok(None);
            }
            Some(make_string_value(
                &unserialize_state.source_bytes
                    [content_start..content_start + byte_length as usize],
            ))
        }
        b'S' => {
            native_context.report_deprecation("Unserializing the 'S' format is deprecated");
            read_escaped_string(unserialize_state)
                .map(|string_bytes| make_string_value(&string_bytes))
        }
        b'R' | b'r' => {
            let Some(value_number) = unserialize_state.read_integer_until(b';') else {
                unserialize_state.read_offset = value_start;
                return Ok(None);
            };
            if value_number < 1 || value_number as usize > unserialize_state.value_items.len() {
                return Ok(None);
            }
            let target_cell = unserialize_state.value_items[value_number as usize - 1].clone();
            if type_byte == b'R' {
                // A reference: the same cell, not numbered again.
                return Ok(Some(target_cell));
            }
            Some(target_cell.get_value())
        }
        b'a' => {
            if nesting_depth > unserialize_state.maximum_depth {
                unserialize_state.failed_message = Some(format!(
                    "Maximum depth of {} exceeded. The depth limit can be changed using the max_depth unserialize() option or the unserialize_max_depth ini setting",
                    unserialize_state.maximum_depth
                ));
                return Ok(None);
            }
            let Some(element_count) = unserialize_state.read_integer_until(b':') else {
                unserialize_state.read_offset = value_start;
                return Ok(None);
            };
            if element_count < 0 || unserialize_state.expect_byte(b'{').is_none() {
                unserialize_state.read_offset = value_start;
                return Ok(None);
            }
            let array_cell =
                push_value(unserialize_state, PhpValue::Array(PhpArray::create_empty()));
            let mut built_array = PhpArray::create_empty();
            for _ in 0..element_count {
                let Some(array_key) = read_serialized_key(unserialize_state) else {
                    return Ok(None);
                };
                let Some(element_cell) =
                    read_serialized_value(native_context, unserialize_state, nesting_depth + 1)?
                else {
                    return Ok(None);
                };
                built_array.set_value(array_key, PhpValue::Reference(element_cell));
            }
            if unserialize_state.expect_byte(b'}').is_none() {
                return Ok(None);
            }
            array_cell.set_value(PhpValue::Array(built_array));
            return Ok(Some(array_cell));
        }
        b'O' | b'C' => {
            return read_serialized_object(
                native_context,
                unserialize_state,
                type_byte,
                value_start,
                nesting_depth,
            );
        }
        b'E' => {
            let Some(case_text) = unserialize_state.read_length_prefixed_bytes() else {
                unserialize_state.read_offset = value_start;
                return Ok(None);
            };
            if unserialize_state.expect_byte(b';').is_none() {
                return Ok(None);
            }
            let case_text = String::from_utf8_lossy(&case_text).into_owned();
            let Some((class_name, case_name)) = case_text.split_once(':') else {
                native_context.report_warning("Invalid enum name '' (missing colon)");
                unserialize_state.read_offset = value_start;
                return Ok(None);
            };
            if native_context.find_class_name(class_name, true).is_none() {
                native_context.report_warning(&format!("Class '{class_name}' not found"));
                return Ok(None);
            }
            if !native_context.is_enum_class(class_name) {
                native_context.report_warning(&format!("Class '{class_name}' is not an enum"));
                unserialize_state.read_offset = value_start;
                return Ok(None);
            }
            match native_context.read_class_constant(class_name, case_name) {
                Ok(case_value @ PhpValue::Object(_)) => Some(case_value),
                _ => {
                    native_context
                        .report_warning(&format!("Undefined constant {class_name}::{case_name}"));
                    return Ok(None);
                }
            }
        }
        _ => None,
    };
    match read_value {
        Some(read_value) => Ok(Some(push_value(unserialize_state, read_value))),
        None => {
            unserialize_state.read_offset = value_start;
            Ok(None)
        }
    }
}

fn push_value(unserialize_state: &mut UnserializeState<'_>, read_value: PhpValue) -> PhpReference {
    let value_cell = PhpReference::create_reference(read_value);
    unserialize_state.value_items.push(value_cell.clone());
    value_cell
}

/// `S:3:"a\62c";`: a string with `\xx` hex escapes.
fn read_escaped_string(unserialize_state: &mut UnserializeState<'_>) -> Option<Vec<u8>> {
    let byte_length = unserialize_state.read_integer_until(b':')?;
    unserialize_state.expect_byte(b'"')?;
    let mut string_bytes = Vec::new();
    while (string_bytes.len() as i64) < byte_length {
        let current_byte = unserialize_state.read_byte()?;
        unserialize_state.read_offset += 1;
        if current_byte == b'\\' {
            let hex_slice = unserialize_state
                .source_bytes
                .get(unserialize_state.read_offset..unserialize_state.read_offset + 2)?;
            let hex_text = std::str::from_utf8(hex_slice).ok()?;
            string_bytes.push(u8::from_str_radix(hex_text, 16).ok()?);
            unserialize_state.read_offset += 2;
        } else {
            string_bytes.push(current_byte);
        }
    }
    unserialize_state.expect_byte(b'"')?;
    unserialize_state.expect_byte(b';')?;
    Some(string_bytes)
}

fn read_serialized_key(unserialize_state: &mut UnserializeState<'_>) -> Option<ArrayKey> {
    let key_start = unserialize_state.read_offset;
    let type_byte = unserialize_state.read_byte()?;
    unserialize_state.read_offset += 1;
    if unserialize_state.expect_byte(b':').is_none() {
        unserialize_state.read_offset = key_start;
        return None;
    }
    let read_key = match type_byte {
        b'i' => unserialize_state
            .read_integer_until(b';')
            .map(ArrayKey::Int),
        b's' => {
            let key_bytes = unserialize_state.read_length_prefixed_bytes();
            match (key_bytes, unserialize_state.expect_byte(b';')) {
                (Some(key_bytes), Some(())) => {
                    Some(ArrayKey::create_from_string(PhpString::from(key_bytes)))
                }
                _ => None,
            }
        }
        b'S' => read_escaped_string(unserialize_state)
            .map(|key_bytes| ArrayKey::create_from_string(PhpString::from(key_bytes))),
        _ => None,
    };
    if read_key.is_none() {
        unserialize_state.read_offset = key_start;
    }
    read_key
}

/// The properties `serialize()` writes: a lazy object's once it is
/// initialized, unless it was made with
/// `ReflectionClass::SKIP_INITIALIZATION_ON_SERIALIZE` (then the ones
/// already set).
fn read_serialized_properties(
    native_context: &mut dyn NativeContext,
    object_handle: &ObjectHandle,
) -> Result<PhpArray, NativeError> {
    if let Some(nphp_ext_api::LazyState::Uninitialized {
        option_bits,
        lazy_key_items,
        ..
    }) = object_handle.get_lazy_state()
        && option_bits & SKIP_INITIALIZATION_ON_SERIALIZE_OPTION != 0
    {
        let mut property_table = object_handle.get_property_table();
        for lazy_key in lazy_key_items {
            property_table.remove_value(&ArrayKey::String(lazy_key));
        }
        return Ok(property_table);
    }
    Ok(native_context
        .resolve_lazy_object(object_handle)?
        .get_property_table())
}

/// `ReflectionClass::SKIP_INITIALIZATION_ON_SERIALIZE`.
const SKIP_INITIALIZATION_ON_SERIALIZE_OPTION: i64 = 8;

/// Built-in classes php-src marks `@not-serializable`
/// (`ZEND_ACC_NOT_SERIALIZABLE`), by lowercase name.
fn is_unserializable_class(lower_name: &[u8]) -> bool {
    matches!(
        lower_name,
        b"closure"
            | b"generator"
            | b"fiber"
            | b"internaliterator"
            | b"weakreference"
            | b"weakmap"
            | b"reflectionclass"
            | b"reflectionobject"
            | b"reflectionmethod"
            | b"reflectionfunction"
            | b"reflectionparameter"
            | b"reflectiontype"
            | b"reflectionnamedtype"
            | b"reflectionuniontype"
            | b"reflectionintersectiontype"
            | b"reflectionproperty"
            | b"reflectionclassconstant"
            | b"reflectionextension"
            | b"reflectionzendextension"
            | b"reflectionreference"
            | b"reflectionattribute"
            | b"reflectionenum"
            | b"reflectionenumunitcase"
            | b"reflectionenumbackedcase"
            | b"reflectiongenerator"
            | b"reflectionfiber"
            | b"reflectionconstant"
            | b"inflatecontext"
            | b"deflatecontext"
            | b"xmlparser"
            | b"ftp\\connection"
            | b"curlhandle"
            | b"curlmultihandle"
            | b"curlsharehandle"
            | b"curlsharepersistenthandle"
            | b"curlfile"
            | b"opensslcertificate"
            | b"opensslcertificatesigningrequest"
            | b"opensslasymmetrickey"
            | b"finfo"
            | b"gdimage"
            | b"gdfont"
            | b"simplexmlelement"
            | b"simplexmliterator"
            | b"spoofchecker"
    )
}

fn read_serialized_object(
    native_context: &mut dyn NativeContext,
    unserialize_state: &mut UnserializeState<'_>,
    type_byte: u8,
    value_start: usize,
    nesting_depth: i64,
) -> Result<Option<PhpReference>, NativeError> {
    if nesting_depth > unserialize_state.maximum_depth {
        unserialize_state.failed_message = Some(format!(
            "Maximum depth of {} exceeded. The depth limit can be changed using the max_depth unserialize() option or the unserialize_max_depth ini setting",
            unserialize_state.maximum_depth
        ));
        return Ok(None);
    }
    let Some(class_bytes) = unserialize_state.read_length_prefixed_bytes() else {
        unserialize_state.read_offset = value_start;
        return Ok(None);
    };
    if unserialize_state.expect_byte(b':').is_none() {
        unserialize_state.read_offset = value_start;
        return Ok(None);
    }
    let class_text = String::from_utf8_lossy(&class_bytes).into_owned();
    let lower_name = class_bytes.to_ascii_lowercase();
    let is_allowed = unserialize_state.is_class_allowed(&lower_name);
    let found_name = if is_allowed {
        native_context.find_class_name(&class_text, true)
    } else {
        None
    };
    if let Some(found_name) = &found_name
        && is_unserializable_class(&found_name.get_byte_slice().to_ascii_lowercase())
    {
        return Err(NativeError::create_throw(
            "Exception",
            format!(
                "Unserialization of '{}' is not allowed",
                found_name.convert_to_lossy_text()
            ),
        ));
    }
    let object_handle = match &found_name {
        Some(found_name) => {
            native_context.create_bare_object(&found_name.convert_to_lossy_text())?
        }
        None => {
            let incomplete_object = native_context.create_bare_object("__PHP_Incomplete_Class")?;
            incomplete_object.write_property(
                PhpString::from("__PHP_Incomplete_Class_Name"),
                PhpValue::String(PhpString::from(class_bytes.clone())),
            );
            incomplete_object
        }
    };
    let object_cell = push_value(unserialize_state, PhpValue::Object(object_handle.clone()));
    if type_byte == b'C' {
        let Some(data_length) = unserialize_state.read_integer_until(b':') else {
            return Ok(None);
        };
        if data_length < 0 || unserialize_state.expect_byte(b'{').is_none() {
            return Ok(None);
        }
        let data_end = unserialize_state.read_offset + data_length as usize;
        let Some(data_bytes) = unserialize_state
            .source_bytes
            .get(unserialize_state.read_offset..data_end)
        else {
            return Ok(None);
        };
        let data_bytes = data_bytes.to_vec();
        unserialize_state.read_offset = data_end;
        if unserialize_state.expect_byte(b'}').is_none() {
            return Ok(None);
        }
        if found_name.is_some() {
            if !native_context.is_instance_of(&object_handle, "Serializable") {
                native_context.report_warning(&format!(
                    "Erroneous data format for unserializing '{class_text}'"
                ));
                return Ok(None);
            }
            native_context.call_method(
                &object_handle,
                "unserialize",
                vec![make_string_value(&data_bytes)],
            )?;
        }
        return Ok(Some(object_cell));
    }
    let Some(property_count) = unserialize_state.read_integer_until(b':') else {
        return Ok(None);
    };
    if property_count < 0 || unserialize_state.expect_byte(b'{').is_none() {
        return Ok(None);
    }
    let has_unserialize =
        found_name.is_some() && native_context.has_method(&object_handle, "__unserialize");
    let mut data_array = PhpArray::create_empty();
    for _ in 0..property_count {
        let Some(property_key) = read_serialized_key(unserialize_state) else {
            return Ok(None);
        };
        let Some(property_cell) =
            read_serialized_value(native_context, unserialize_state, nesting_depth + 1)?
        else {
            return Ok(None);
        };
        data_array.set_value(property_key, PhpValue::Reference(property_cell));
    }
    if unserialize_state.expect_byte(b'}').is_none() {
        return Ok(None);
    }
    if has_unserialize {
        unserialize_state
            .pending_call_items
            .push((object_handle, Some(data_array)));
        return Ok(Some(object_cell));
    }
    for (property_key, property_value) in data_array.iterate_entry_items() {
        let property_name = match property_key {
            ArrayKey::Int(int_key) => PhpString::from(int_key.to_string()),
            ArrayKey::String(string_key) => string_key,
        };
        let stored_value = match property_value {
            PhpValue::Reference(property_cell) if property_cell.get_binding_count() <= 2 => {
                native_context.check_unserialized_property(
                    &object_handle,
                    &property_name,
                    property_cell.get_value(),
                )?
            }
            other_value => other_value.clone(),
        };
        let property_name =
            native_context.find_unserialized_property_key(&object_handle, &property_name);
        object_handle.write_property(property_name, stored_value);
    }
    if found_name.is_some() && native_context.has_method(&object_handle, "__wakeup") {
        unserialize_state
            .pending_call_items
            .push((object_handle, None));
    }
    Ok(Some(object_cell))
}
