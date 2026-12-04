//! The session serializers (`session.serialize_handler`): `php`
//! (`name|value` pairs), `php_binary` (a length byte, the name, the
//! value) and `php_serialize` (`serialize($_SESSION)`), from php-src's
//! `PS_SERIALIZER_*_FUNC`s.
//!
//! Each value is written and read by the standard extension's
//! `serialize()` and `unserialize()`, sharing one state across the
//! variables, as php-src shares one `var_hash`.

use nphp_ext_api::{
    ArrayKey, NativeContext, NativeError, PhpArray, PhpReference, PhpString, PhpValue,
};
use nphp_ext_standard::{SharedValueSerializer, SharedValueUnserializer};

use crate::session_state::report_session_warning;

/// `PS_DELIMITER`.
const NAME_DELIMITER: u8 = b'|';
/// `PS_BIN_MAX`: the longest name `php_binary` writes.
const BINARY_NAME_LIMIT: usize = 127;

/// A serializer (`ps_serializer`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SerializerKind {
    /// `php_serialize`: `serialize($_SESSION)`.
    SerializeArray,
    /// `php`: `name|value` pairs.
    PipeDelimited,
    /// `php_binary`: a length byte, the name, the value.
    LengthPrefixed,
}

impl SerializerKind {
    /// The serializer of a `session.serialize_handler` value (any case).
    pub(crate) fn find_serializer(serializer_name: &[u8]) -> Option<Self> {
        if serializer_name.eq_ignore_ascii_case(b"php_serialize") {
            Some(SerializerKind::SerializeArray)
        } else if serializer_name.eq_ignore_ascii_case(b"php") {
            Some(SerializerKind::PipeDelimited)
        } else if serializer_name.eq_ignore_ascii_case(b"php_binary") {
            Some(SerializerKind::LengthPrefixed)
        } else {
            None
        }
    }
}

/// Encodes `$_SESSION` (its cell); `None` when nothing is written
/// (php-src returns no string for an empty session, or after the `php`
/// serializer refused a name with `|`).
pub(crate) fn encode_session_data(
    native_context: &mut dyn NativeContext,
    serializer_kind: SerializerKind,
    session_cell: &PhpReference,
) -> Result<Option<PhpString>, NativeError> {
    let mut output_bytes = Vec::new();
    let mut value_serializer = SharedValueSerializer::new(native_context);
    if serializer_kind == SerializerKind::SerializeArray {
        let session_value = session_cell.get_value();
        value_serializer.append_value(native_context, &session_value, &mut output_bytes)?;
        return Ok(Some(PhpString::from(output_bytes)));
    }
    // A copy of the array, to protect against changes made while it is
    // written (`__serialize()`); each value is read again from the live
    // array (`PS_ENCODE_LOOP`).
    let PhpValue::Array(session_array) = session_cell.get_value() else {
        return Ok(None);
    };
    for (entry_key, _) in session_array.iterate_entry_items() {
        let key_bytes = match &entry_key {
            ArrayKey::Int(int_key) => {
                report_session_warning(native_context, &format!("Skipping numeric key {int_key}"));
                continue;
            }
            ArrayKey::String(string_key) => string_key.get_byte_slice().to_vec(),
        };
        let current_value = match session_cell.get_value() {
            PhpValue::Array(live_array) => live_array.get_value(&entry_key).cloned(),
            _ => None,
        };
        let Some(current_value) = current_value else {
            continue;
        };
        match serializer_kind {
            SerializerKind::PipeDelimited => {
                output_bytes.extend_from_slice(&key_bytes);
                if key_bytes.contains(&NAME_DELIMITER) {
                    let shown_bytes = &key_bytes[..key_bytes
                        .iter()
                        .position(|key_byte| *key_byte == 0)
                        .unwrap_or(key_bytes.len())];
                    report_session_warning(
                        native_context,
                        &format!(
                            "Failed to write session data. Data contains invalid key \"{}\"",
                            String::from_utf8_lossy(shown_bytes)
                        ),
                    );
                    return Ok(None);
                }
                output_bytes.push(NAME_DELIMITER);
            }
            SerializerKind::LengthPrefixed => {
                if key_bytes.len() > BINARY_NAME_LIMIT {
                    continue;
                }
                output_bytes.push(key_bytes.len() as u8);
                output_bytes.extend_from_slice(&key_bytes);
            }
            SerializerKind::SerializeArray => {}
        }
        value_serializer.append_value(native_context, &current_value, &mut output_bytes)?;
    }
    if output_bytes.is_empty() {
        return Ok(None);
    }
    Ok(Some(PhpString::from(output_bytes)))
}

/// Decodes session data into `$_SESSION` (its cell); false when the data
/// is malformed (the variables read before the error stay).
pub(crate) fn decode_session_data(
    native_context: &mut dyn NativeContext,
    serializer_kind: SerializerKind,
    data_bytes: &[u8],
    session_cell: &PhpReference,
) -> Result<bool, NativeError> {
    let mut value_unserializer = SharedValueUnserializer::new(data_bytes);
    if serializer_kind == SerializerKind::SerializeArray {
        let is_read =
            !data_bytes.is_empty() && value_unserializer.read_next_value(native_context)?;
        let value_items = value_unserializer.finish_values(native_context, is_read)?;
        let session_value = match value_items.into_iter().next() {
            Some(read_value) if is_read && !matches!(read_value, PhpValue::Null) => {
                read_value.resolve_reference()
            }
            _ => PhpValue::Array(PhpArray::create_empty()),
        };
        session_cell.set_value(session_value);
        return Ok(is_read || data_bytes.is_empty());
    }
    let mut name_items: Vec<Vec<u8>> = Vec::new();
    let mut is_complete = true;
    // A bad name length in `php_binary` data stops before the variables
    // are checked for numeric keys (`php_session_normalize_vars()`).
    let mut should_normalize = true;
    let mut read_offset = 0;
    while read_offset < data_bytes.len() {
        let value_start = match serializer_kind {
            SerializerKind::LengthPrefixed => {
                let name_length = usize::from(data_bytes[read_offset] & 0x7f);
                if read_offset + name_length >= data_bytes.len() {
                    is_complete = false;
                    should_normalize = false;
                    break;
                }
                name_items
                    .push(data_bytes[read_offset + 1..read_offset + 1 + name_length].to_vec());
                read_offset + 1 + name_length
            }
            _ => {
                let Some(delimiter_offset) = data_bytes[read_offset..]
                    .iter()
                    .position(|data_byte| *data_byte == NAME_DELIMITER)
                else {
                    is_complete = false;
                    break;
                };
                name_items.push(data_bytes[read_offset..read_offset + delimiter_offset].to_vec());
                read_offset + delimiter_offset + 1
            }
        };
        value_unserializer.set_read_offset(value_start);
        if !value_unserializer.read_next_value(native_context)? {
            name_items.pop();
            is_complete = false;
            break;
        }
        read_offset = value_unserializer.get_read_offset();
    }
    let value_items = value_unserializer.finish_values(native_context, true)?;
    // `php_set_session_var()`: only into an array. The old values are
    // dropped once the cell holds the new array (a destructor may read it).
    // The name is the key as it is, even when numeric (`zend_hash_update()`).
    if let PhpValue::Array(mut session_array) = session_cell.get_value() {
        for (name_bytes, read_value) in name_items.into_iter().zip(value_items) {
            session_array.set_value(ArrayKey::String(PhpString::from(name_bytes)), read_value);
        }
        session_cell.set_value(PhpValue::Array(session_array));
    }
    if should_normalize && let PhpValue::Array(session_array) = session_cell.get_value() {
        for (entry_key, _) in session_array.iterate_entry_items() {
            if let ArrayKey::Int(int_key) = entry_key {
                report_session_warning(native_context, &format!("Skipping numeric key {int_key}"));
            }
        }
    }
    Ok(is_complete)
}
