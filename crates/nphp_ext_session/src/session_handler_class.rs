//! The `SessionHandler` class (php-src's `mod_user_class.c`): its methods
//! call the save handler module that was in use before
//! `session_set_save_handler()` (`PS(default_mod)`), so a user handler
//! can extend the files handler.

use nphp_ext_api::NativeContextShortcut;
use nphp_ext_api::{NativeContext, NativeResult, PhpString, PhpValue};

use crate::save_module::{
    close_save_module, collect_save_module_garbage, create_save_module_sid, destroy_save_module,
    open_save_module, read_save_module, write_save_module,
};
use crate::session_state::{
    SaveModule, SessionStatus, begin_session_call, get_session_state, has_pending_exception,
    read_session_global, read_session_status, report_session_warning, throw_session_error,
};

/// `SessionHandler::open(string $path, string $name): bool`.
pub(crate) fn run_handler_open(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    let save_path = native_context.read_string_argument(0);
    let session_name = native_context.read_string_argument(1);
    let Some(default_module) = check_handler_sanity(native_context) else {
        return Ok(PhpValue::Null);
    };
    let is_opened = open_save_module(
        native_context,
        default_module,
        save_path.get_byte_slice(),
        session_name.get_byte_slice(),
    );
    if is_opened {
        get_session_state(native_context).is_user_open = true;
    }
    Ok(PhpValue::Bool(is_opened))
}

/// `SessionHandler::close(): bool`.
pub(crate) fn run_handler_close(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    let default_module = match check_handler_open(native_context) {
        Ok(default_module) => default_module,
        Err(return_value) => return Ok(return_value),
    };
    get_session_state(native_context).is_user_open = false;
    Ok(PhpValue::Bool(close_save_module(
        native_context,
        default_module,
    )))
}

/// `SessionHandler::read(string $id): string|false`.
pub(crate) fn run_handler_read(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    let session_key = native_context.read_string_argument(0);
    let default_module = match check_handler_open(native_context) {
        Ok(default_module) => default_module,
        Err(return_value) => return Ok(return_value),
    };
    Ok(
        read_save_module(native_context, default_module, &session_key)
            .map_or(PhpValue::Bool(false), PhpValue::String),
    )
}

/// `SessionHandler::write(string $id, string $data): bool`.
pub(crate) fn run_handler_write(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    let session_key = native_context.read_string_argument(0);
    let session_data = native_context.read_string_argument(1);
    let default_module = match check_handler_open(native_context) {
        Ok(default_module) => default_module,
        Err(return_value) => return Ok(return_value),
    };
    Ok(PhpValue::Bool(write_save_module(
        native_context,
        default_module,
        &session_key,
        &session_data,
    )))
}

/// `SessionHandler::destroy(string $id): bool`.
pub(crate) fn run_handler_destroy(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    let session_key = native_context.read_string_argument(0);
    let default_module = match check_handler_open(native_context) {
        Ok(default_module) => default_module,
        Err(return_value) => return Ok(return_value),
    };
    Ok(PhpValue::Bool(destroy_save_module(
        native_context,
        default_module,
        &session_key,
    )))
}

/// `SessionHandler::gc(int $max_lifetime): int|false`.
pub(crate) fn run_handler_gc(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    let max_lifetime = native_context.read_int_argument(0);
    let default_module = match check_handler_open(native_context) {
        Ok(default_module) => default_module,
        Err(return_value) => return Ok(return_value),
    };
    let deleted_count = collect_save_module_garbage(native_context, default_module, max_lifetime);
    if deleted_count == -1 {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Int(deleted_count))
}

/// `SessionHandler::create_sid(): string`.
pub(crate) fn run_handler_create_sid(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    let Some(default_module) = check_handler_sanity(native_context) else {
        return Ok(PhpValue::Null);
    };
    match create_save_module_sid(native_context, default_module) {
        Some(new_id) => Ok(PhpValue::String(new_id)),
        None => {
            if !has_pending_exception(native_context) {
                throw_session_error(
                    native_context,
                    format!(
                        "Failed to create session ID: {}",
                        default_module.get_module_name()
                    ),
                );
            }
            Ok(PhpValue::String(PhpString::create_empty()))
        }
    }
}

/// `PS_SANITY_CHECK`: the module to call, or `None` with an `Error`
/// pending.
fn check_handler_sanity(native_context: &mut dyn NativeContext) -> Option<SaveModule> {
    if read_session_status() != SessionStatus::Active {
        throw_session_error(native_context, "Session is not active".to_string());
        return None;
    }
    // The user module never is the default one: it would call itself.
    match read_session_global().default_module {
        Some(SaveModule::FilesModule) => Some(SaveModule::FilesModule),
        _ => {
            throw_session_error(
                native_context,
                "Cannot call default session handler".to_string(),
            );
            None
        }
    }
}

/// `PS_SANITY_CHECK_IS_OPEN`: also warns when `open()` didn't run.
fn check_handler_open(native_context: &mut dyn NativeContext) -> Result<SaveModule, PhpValue> {
    let default_module = check_handler_sanity(native_context).ok_or(PhpValue::Null)?;
    if !get_session_state(native_context).is_user_open {
        report_session_warning(native_context, "Parent session handler is not open");
        return Err(PhpValue::Bool(false));
    }
    Ok(default_module)
}
