//! `Transliterator` and the `transliterator_*()` functions, ported from
//! php-src's `ext/intl/transliterator` on ICU's `utrans` API.

use std::ffi::c_int;

use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, ObjectHandle, PhpArray,
    PhpValue, make_string_value,
};
use nphp_icu_sys::{
    U_BUFFER_OVERFLOW_ERROR, U_STRING_NOT_TERMINATED_WARNING, U_ZERO_ERROR, UErrorCode,
    UParseError, UTransliterator, is_icu_failure,
};

use crate::icu_text::{
    U_ILLEGAL_ARGUMENT_ERROR, U_MEMORY_ALLOCATION_ERROR, convert_utf8_to_utf16,
    convert_utf16_to_utf8, get_icu_length, make_c_text,
};
use crate::intl_error::{
    IntlError, read_error_handling, read_global_state, reset_global_error,
    set_global_custom_message, set_global_error, set_global_error_code,
};
use crate::intl_object::{
    IntlObjectState, IntlPayload, IntlTarget, fetch_constructed_target, read_target_object,
};

/// The data of a `Transliterator`.
pub(crate) struct TransliteratorState {
    trans_pointer: *mut UTransliterator,
    object_error: IntlError,
}

impl Default for TransliteratorState {
    fn default() -> Self {
        TransliteratorState {
            trans_pointer: std::ptr::null_mut(),
            object_error: IntlError::default(),
        }
    }
}

impl Drop for TransliteratorState {
    fn drop(&mut self) {
        if !self.trans_pointer.is_null() {
            // SAFETY: opened by utrans_openU, utrans_openInverse or
            // utrans_clone, closed once.
            unsafe { nphp_icu_sys::utrans_close(self.trans_pointer) };
        }
    }
}

impl IntlObjectState for TransliteratorState {
    const UNCONSTRUCTED_TEXT: &'static str = "Found unconstructed transliterator";

    fn is_constructed(&self) -> bool {
        !self.trans_pointer.is_null()
    }

    fn get_object_error(&mut self) -> &mut IntlError {
        &mut self.object_error
    }

    fn clone_state(&self) -> Result<Self, String> {
        if self.trans_pointer.is_null() {
            return Err("Cannot clone uninitialized Transliterator".to_string());
        }
        let mut error_code = U_ZERO_ERROR;
        // SAFETY: the transliterator is open.
        let cloned_pointer =
            unsafe { nphp_icu_sys::utrans_clone(self.trans_pointer, &mut error_code) };
        if is_icu_failure(error_code) || cloned_pointer.is_null() {
            if !cloned_pointer.is_null() {
                // SAFETY: just cloned.
                unsafe { nphp_icu_sys::utrans_close(cloned_pointer) };
            }
            return Err("Failed to clone Transliterator".to_string());
        }
        Ok(TransliteratorState {
            trans_pointer: cloned_pointer,
            object_error: IntlError::default(),
        })
    }
}

pub(crate) fn create_transliterator_payload() -> std::rc::Rc<dyn nphp_ext_api::ObjectPayload> {
    IntlPayload::<TransliteratorState>::create_payload()
}

type TransliteratorTarget = IntlTarget<TransliteratorState>;

const TRANSLITERATOR_FORWARD: i64 = 0;
const TRANSLITERATOR_REVERSE: i64 = 1;

/// `intl_parse_error_to_string()`: where a pattern or rule failed.
fn describe_parse_error(parse_error: &UParseError) -> String {
    let mut description_parts: Vec<String> = Vec::new();
    let mut location_text = String::new();
    if parse_error.line > 0 {
        location_text = format!("on line {}", parse_error.line);
    }
    if parse_error.offset >= 0 {
        if location_text.is_empty() {
            location_text = format!("at offset {}", parse_error.offset);
        } else {
            location_text.push_str(&format!(", offset {}", parse_error.offset));
        }
    }
    if !location_text.is_empty() {
        description_parts.push(location_text);
    }
    let read_context = |context_items: &[u16]| -> Option<String> {
        let context_end = context_items
            .iter()
            .position(|context_unit| *context_unit == 0)
            .unwrap_or(context_items.len());
        if context_end == 0 {
            return None;
        }
        Some(
            String::from_utf16(&context_items[..context_end])
                .unwrap_or_else(|_| "(could not convert parser error context to UTF-8)".into()),
        )
    };
    if let Some(pre_context) = read_context(&parse_error.preContext) {
        description_parts.push(format!("after \"{pre_context}\""));
    }
    if let Some(post_context) = read_context(&parse_error.postContext) {
        description_parts.push(format!("before or at \"{post_context}\""));
    }
    if description_parts.is_empty() {
        return "no parse error".to_string();
    }
    format!("parse error {}", description_parts.join(", "))
}

fn check_direction(
    native_context: &mut dyn NativeContext,
    trans_direction: i64,
) -> Result<(), NativeError> {
    if trans_direction == TRANSLITERATOR_FORWARD || trans_direction == TRANSLITERATOR_REVERSE {
        return Ok(());
    }
    Err(native_context.create_argument_error(
        "ValueError",
        2,
        "direction",
        "must be either Transliterator::FORWARD or Transliterator::REVERSE",
    ))
}

/// `transliterator_object_construct()`: a new object around the
/// transliterator, with its `id`; `Err` with the error code when the ID
/// can't be converted.
fn wrap_transliterator(
    native_context: &mut dyn NativeContext,
    trans_pointer: *mut UTransliterator,
) -> Result<Result<ObjectHandle, UErrorCode>, NativeError> {
    let object_handle = match native_context.create_bare_object("Transliterator") {
        Ok(object_handle) => object_handle,
        Err(native_error) => {
            // SAFETY: the transliterator is not owned by anything yet.
            unsafe { nphp_icu_sys::utrans_close(trans_pointer) };
            return Err(native_error);
        }
    };
    let Some(intl_target) = TransliteratorTarget::find_target(&object_handle) else {
        // SAFETY: see above.
        unsafe { nphp_icu_sys::utrans_close(trans_pointer) };
        return Err(NativeError::create_throw(
            "Error",
            "Found unconstructed transliterator",
        ));
    };
    intl_target.borrow_state().trans_pointer = trans_pointer;
    let mut id_length = 0;
    // SAFETY: the transliterator is open; the ID lives as long as it.
    let id_pointer = unsafe { nphp_icu_sys::utrans_getUnicodeID(trans_pointer, &mut id_length) };
    let id_items = if id_pointer.is_null() || id_length <= 0 {
        &[][..]
    } else {
        // SAFETY: ICU returns id_length units.
        unsafe { std::slice::from_raw_parts(id_pointer, id_length as usize) }
    };
    let id_bytes = match convert_utf16_to_utf8(id_items) {
        Ok(id_bytes) => id_bytes,
        Err(error_code) => return Ok(Err(error_code)),
    };
    native_context
        .get_engine_inspector()
        .write_scoped_property(
            &object_handle,
            b"Transliterator",
            b"id",
            make_string_value(&id_bytes),
            false,
        )?;
    Ok(Ok(object_handle))
}

/// `create_transliterator()`: the object, or `None` with the errors set.
fn create_from_id(
    native_context: &mut dyn NativeContext,
    id_bytes: &[u8],
    trans_direction: i64,
) -> Result<Option<ObjectHandle>, NativeError> {
    reset_global_error(native_context);
    check_direction(native_context, trans_direction)?;
    let id_items = match convert_utf8_to_utf16(id_bytes) {
        Ok(id_items) => id_items,
        Err(error_code) => {
            set_global_error(
                native_context,
                error_code,
                "String conversion of id to UTF-16 failed",
            );
            return Ok(None);
        }
    };
    nphp_icu_sys::load_icu_data();
    let mut parse_error = UParseError::default();
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the ID stays alive for the call; there are no rules.
    let trans_pointer = unsafe {
        nphp_icu_sys::utrans_openU(
            id_items.as_ptr(),
            get_icu_length(&id_items),
            trans_direction as c_int,
            std::ptr::null(),
            -1,
            &mut parse_error,
            &mut error_code,
        )
    };
    if is_icu_failure(error_code) || trans_pointer.is_null() {
        if !trans_pointer.is_null() {
            // SAFETY: opened above.
            unsafe { nphp_icu_sys::utrans_close(trans_pointer) };
        }
        let error_code = if is_icu_failure(error_code) {
            error_code
        } else {
            U_MEMORY_ALLOCATION_ERROR
        };
        let shown_id = make_c_text(id_bytes);
        set_global_error(
            native_context,
            error_code,
            &format!(
                "unable to open ICU transliterator with id \"{}\"",
                String::from_utf8_lossy(shown_id.as_bytes())
            ),
        );
        return Ok(None);
    }
    match wrap_transliterator(native_context, trans_pointer)? {
        Ok(object_handle) => Ok(Some(object_handle)),
        Err(error_code) => {
            set_global_error(
                native_context,
                error_code,
                "internal constructor call failed",
            );
            Ok(None)
        }
    }
}

/// `Transliterator::create(string $id, int $direction = Transliterator::FORWARD): ?Transliterator`
pub(crate) fn run_transliterator_create(native_context: &mut dyn NativeContext) -> NativeResult {
    let id_text = native_context.read_string_argument(0);
    let trans_direction = native_context.read_int_argument(1);
    Ok(
        match create_from_id(native_context, id_text.get_byte_slice(), trans_direction)? {
            Some(object_handle) => PhpValue::Object(object_handle),
            None => PhpValue::Null,
        },
    )
}

/// `Transliterator::createFromRules(string $rules, int $direction = Transliterator::FORWARD): ?Transliterator`
pub(crate) fn run_transliterator_create_from_rules(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    reset_global_error(native_context);
    let rule_text = native_context.read_string_argument(0);
    let trans_direction = native_context.read_int_argument(1);
    check_direction(native_context, trans_direction)?;
    let rule_items = match convert_utf8_to_utf16(rule_text.get_byte_slice()) {
        Ok(rule_items) => rule_items,
        Err(error_code) => {
            set_global_error(
                native_context,
                error_code,
                "String conversion of rules to UTF-16 failed",
            );
            return Ok(PhpValue::Null);
        }
    };
    nphp_icu_sys::load_icu_data();
    let id_items: Vec<u16> = "RulesTransPHP".encode_utf16().collect();
    let mut parse_error = UParseError::default();
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the ID and the rules stay alive for the call.
    let trans_pointer = unsafe {
        nphp_icu_sys::utrans_openU(
            id_items.as_ptr(),
            get_icu_length(&id_items),
            trans_direction as c_int,
            rule_items.as_ptr(),
            get_icu_length(&rule_items),
            &mut parse_error,
            &mut error_code,
        )
    };
    set_global_error_code(native_context, error_code);
    if is_icu_failure(error_code) || trans_pointer.is_null() {
        if !trans_pointer.is_null() {
            // SAFETY: opened above.
            unsafe { nphp_icu_sys::utrans_close(trans_pointer) };
        }
        set_global_custom_message(
            native_context,
            &format!(
                "unable to create ICU transliterator from rules ({})",
                describe_parse_error(&parse_error)
            ),
        );
        return Ok(PhpValue::Null);
    }
    match wrap_transliterator(native_context, trans_pointer)? {
        Ok(object_handle) => Ok(PhpValue::Object(object_handle)),
        Err(error_code) => {
            set_global_error(
                native_context,
                error_code,
                "internal constructor call failed",
            );
            Ok(PhpValue::Null)
        }
    }
}

/// `Transliterator::createInverse(): ?Transliterator`
pub(crate) fn run_transliterator_create_inverse(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    let (intl_target, _) = fetch_constructed_target::<TransliteratorState>(native_context)?;
    let trans_pointer = intl_target.borrow_state().trans_pointer;
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: the transliterator is open.
    let inverse_pointer =
        unsafe { nphp_icu_sys::utrans_openInverse(trans_pointer, &mut error_code) };
    if is_icu_failure(error_code) || inverse_pointer.is_null() {
        if !inverse_pointer.is_null() {
            // SAFETY: opened above.
            unsafe { nphp_icu_sys::utrans_close(inverse_pointer) };
        }
        let error_code = if is_icu_failure(error_code) {
            error_code
        } else {
            U_MEMORY_ALLOCATION_ERROR
        };
        set_global_error(
            native_context,
            error_code,
            "could not create inverse ICU transliterator",
        );
        return Ok(PhpValue::Null);
    }
    set_global_error_code(native_context, U_ZERO_ERROR);
    match wrap_transliterator(native_context, inverse_pointer)? {
        Ok(object_handle) => Ok(PhpValue::Object(object_handle)),
        Err(error_code) => {
            set_global_error(
                native_context,
                error_code,
                "internal constructor call failed",
            );
            Ok(PhpValue::Null)
        }
    }
}

/// `Transliterator::listIDs(): array|false`
pub(crate) fn run_transliterator_list_ids(native_context: &mut dyn NativeContext) -> NativeResult {
    reset_global_error(native_context);
    nphp_icu_sys::load_icu_data();
    let mut error_code = U_ZERO_ERROR;
    // SAFETY: returns an enumeration the caller closes.
    let id_enumeration = unsafe { nphp_icu_sys::utrans_openIDs(&mut error_code) };
    set_global_error_code(native_context, error_code);
    if is_icu_failure(error_code) || id_enumeration.is_null() {
        if !id_enumeration.is_null() {
            // SAFETY: opened above.
            unsafe { nphp_icu_sys::uenum_close(id_enumeration) };
        }
        set_global_custom_message(
            native_context,
            "Failed to obtain registered transliterators",
        );
        return Ok(PhpValue::Bool(false));
    }
    let mut id_array = PhpArray::create_empty();
    loop {
        let mut id_length = 0;
        // SAFETY: the enumeration is open; the item lives until the next
        // call.
        let id_pointer =
            unsafe { nphp_icu_sys::uenum_unext(id_enumeration, &mut id_length, &mut error_code) };
        if id_pointer.is_null() {
            break;
        }
        let id_items = if id_length <= 0 {
            &[][..]
        } else {
            // SAFETY: ICU returns id_length units.
            unsafe { std::slice::from_raw_parts(id_pointer, id_length as usize) }
        };
        match convert_utf16_to_utf8(id_items) {
            Ok(id_bytes) => {
                if id_array.push_value(make_string_value(&id_bytes)).is_err() {
                    break;
                }
            }
            Err(conversion_error) => {
                error_code = conversion_error;
                break;
            }
        }
    }
    // SAFETY: opened above, closed once.
    unsafe { nphp_icu_sys::uenum_close(id_enumeration) };
    set_global_error_code(native_context, error_code);
    if is_icu_failure(error_code) {
        set_global_custom_message(
            native_context,
            "Failed to build array of registered transliterators",
        );
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Array(id_array))
}

/// `Transliterator::transliterate(string $string, int $start = 0, int $end = -1): string|false`
/// and `transliterator_transliterate(Transliterator|string $transliterator, ...)`.
pub(crate) fn run_transliterator_transliterate(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    reset_global_error(native_context);
    let is_method = native_context.get_this_object().is_some();
    let argument_offset = usize::from(!is_method);
    let object_handle = if let Some(this_object) = native_context.get_this_object() {
        this_object
    } else {
        match native_context.read_argument(0).resolve_reference() {
            PhpValue::Object(object_handle) => object_handle,
            id_value => {
                let id_text = native_context.convert_to_string(&id_value)?;
                match create_from_id(
                    native_context,
                    id_text.get_byte_slice(),
                    TRANSLITERATOR_FORWARD,
                )? {
                    Some(object_handle) => object_handle,
                    None => {
                        let has_exception = read_error_handling(native_context).1;
                        if !has_exception {
                            let error_message = read_global_state(native_context)
                                .global_error
                                .get_error_message();
                            native_context.report_warning(&format!(
                                "Could not create transliterator with ID \"{}\" ({error_message})",
                                String::from_utf8_lossy(
                                    make_c_text(id_text.get_byte_slice()).as_bytes()
                                )
                            ));
                        }
                        return Ok(PhpValue::Bool(false));
                    }
                }
            }
        }
    };
    let source_text = native_context.read_string_argument(argument_offset);
    let start_index = if native_context.is_argument_passed(argument_offset + 1) {
        native_context.read_int_argument(argument_offset + 1)
    } else {
        0
    };
    let limit_index = if native_context.is_argument_passed(argument_offset + 2) {
        native_context.read_int_argument(argument_offset + 2)
    } else {
        -1
    };
    let start_number = argument_offset + 2;
    let end_number = argument_offset + 3;
    if limit_index < -1 {
        return Err(native_context.create_argument_error(
            "ValueError",
            end_number,
            "end",
            "must be greater than or equal to -1",
        ));
    }
    if start_index < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            start_number,
            "start",
            "must be greater than or equal to 0",
        ));
    }
    if limit_index != -1 && start_index > limit_index {
        return Err(native_context.create_argument_error(
            "ValueError",
            start_number,
            "start",
            &format!("must be less than or equal to argument #{end_number} ($end)"),
        ));
    }
    let Some(intl_target) = TransliteratorTarget::find_target(&object_handle) else {
        return Err(NativeError::create_throw(
            "Error",
            "Found unconstructed transliterator",
        ));
    };
    intl_target.borrow_state().object_error.reset_error();
    if !intl_target.borrow_state().is_constructed() {
        return Err(NativeError::create_throw(
            "Error",
            "Found unconstructed transliterator",
        ));
    }
    let source_items = match convert_utf8_to_utf16(source_text.get_byte_slice()) {
        Ok(source_items) => source_items,
        Err(error_code) => {
            intl_target.set_error_code(error_code);
            intl_target.check_status(
                native_context,
                "String conversion of string to UTF-16 failed",
            );
            return Ok(PhpValue::Bool(false));
        }
    };
    set_global_error_code(native_context, U_ZERO_ERROR);
    let source_length = source_items.len() as i64;
    if start_index > source_length || (limit_index != -1 && limit_index > source_length) {
        intl_target.set_both_error(
            native_context,
            U_ILLEGAL_ARGUMENT_ERROR,
            &format!(
                "Neither \"start\" nor the \"end\" arguments can exceed the number of UTF-16 code units (in this case, {source_length})"
            ),
        );
        return Ok(PhpValue::Bool(false));
    }
    let trans_pointer = intl_target.borrow_state().trans_pointer;
    let mut result_capacity = source_items.len() + 1;
    let result_items = loop {
        let mut result_buffer = vec![0u16; result_capacity];
        result_buffer[..source_items.len()].copy_from_slice(&source_items);
        let mut result_length = get_icu_length(&source_items);
        let mut temp_limit = if limit_index == -1 {
            result_length
        } else {
            limit_index as i32
        };
        let mut error_code = U_ZERO_ERROR;
        // SAFETY: the buffer holds result_capacity units, the first
        // result_length of them the text.
        unsafe {
            nphp_icu_sys::utrans_transUChars(
                trans_pointer,
                result_buffer.as_mut_ptr(),
                &mut result_length,
                result_capacity.min(i32::MAX as usize) as i32,
                start_index as i32,
                &mut temp_limit,
                &mut error_code,
            )
        };
        if error_code == U_BUFFER_OVERFLOW_ERROR && result_length >= 0 {
            let needed_capacity = result_length as usize + 1;
            if needed_capacity <= result_capacity || needed_capacity > i32::MAX as usize {
                error_code = U_MEMORY_ALLOCATION_ERROR;
            } else {
                result_capacity = needed_capacity;
                continue;
            }
        }
        if error_code == U_STRING_NOT_TERMINATED_WARNING || !is_icu_failure(error_code) {
            let result_end = (result_length.max(0) as usize).min(result_buffer.len());
            result_buffer.truncate(result_end);
            break result_buffer;
        }
        intl_target.set_error_code(error_code);
        set_global_error_code(native_context, error_code);
        intl_target.set_both_custom_message(native_context, "transliteration failed");
        return Ok(PhpValue::Bool(false));
    };
    match convert_utf16_to_utf8(&result_items) {
        Ok(result_bytes) => Ok(make_string_value(&result_bytes)),
        Err(error_code) => {
            intl_target.set_error_code(error_code);
            intl_target.check_status(native_context, "Error converting value to UTF-8");
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `Transliterator::__construct()` (private: never runs from PHP code).
pub(crate) fn run_transliterator_construct(
    _native_context: &mut dyn NativeContext,
) -> NativeResult {
    Err(NativeError::create_throw(
        "Exception",
        "An object of this type cannot be created with the new operator.",
    ))
}

/// `Transliterator::getErrorCode(): int`
pub(crate) fn run_transliterator_get_error_code(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    reset_global_error(native_context);
    let (object_handle, _) = read_target_object(native_context);
    let error_code = TransliteratorTarget::find_target(&object_handle)
        .map(|intl_target| intl_target.get_error_code())
        .unwrap_or(0);
    Ok(PhpValue::Int(i64::from(error_code)))
}

/// `Transliterator::getErrorMessage(): string`
pub(crate) fn run_transliterator_get_error_message(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    reset_global_error(native_context);
    let (object_handle, _) = read_target_object(native_context);
    let error_message = TransliteratorTarget::find_target(&object_handle)
        .map(|intl_target| intl_target.borrow_state().object_error.get_error_message())
        .unwrap_or_else(|| "U_ZERO_ERROR".to_string());
    Ok(make_string_value(error_message.as_bytes()))
}
