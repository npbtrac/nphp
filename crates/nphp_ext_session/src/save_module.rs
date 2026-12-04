//! The save handler modules behind one interface (php-src's `ps_module`
//! and `PS(mod)->s_*` calls): the `files` module, and the `user` module
//! that calls the handlers of `session_set_save_handler()` (php-src's
//! `mod_user.c`).

use nphp_ext_api::php_stream::describe_value_name;
use nphp_ext_api::{DiagnosticLevel, NativeContext, NativeError, PhpString, PhpValue};

use crate::files_module::{
    close_files_module, collect_files_garbage, create_files_sid, destroy_files_module,
    open_files_module, read_files_module, update_files_timestamp, validate_files_sid,
    write_files_module,
};
use crate::session_core::create_session_id;
use crate::session_state::{
    SaveModule, get_session_state, has_pending_exception, keep_session_error,
    report_session_diagnostic, report_session_warning, throw_session_error,
};

/// Which user handler to call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UserHandlerKind {
    OpenSession,
    CloseSession,
    ReadData,
    WriteData,
    DestroySession,
    CollectGarbage,
    CreateId,
    ValidateId,
    UpdateTimestamp,
}

/// `s_open`.
pub(crate) fn open_save_module(
    native_context: &mut dyn NativeContext,
    save_module: SaveModule,
    save_path: &[u8],
    session_name: &[u8],
) -> bool {
    match save_module {
        SaveModule::FilesModule => open_files_module(native_context, save_path),
        SaveModule::UserModule => {
            let return_value = call_user_handler(
                native_context,
                UserHandlerKind::OpenSession,
                vec![
                    PhpValue::String(PhpString::from(save_path)),
                    PhpValue::String(PhpString::from(session_name)),
                ],
            );
            get_session_state(native_context).is_user_implemented = true;
            check_bool_return(native_context, return_value)
        }
    }
}

/// `s_close`.
pub(crate) fn close_save_module(
    native_context: &mut dyn NativeContext,
    save_module: SaveModule,
) -> bool {
    match save_module {
        SaveModule::FilesModule => close_files_module(native_context),
        SaveModule::UserModule => {
            if !get_session_state(native_context).is_user_implemented {
                return true;
            }
            let return_value =
                call_user_handler(native_context, UserHandlerKind::CloseSession, Vec::new());
            get_session_state(native_context).is_user_implemented = false;
            check_bool_return(native_context, return_value)
        }
    }
}

/// `s_read`: the session's data; `None` on failure.
pub(crate) fn read_save_module(
    native_context: &mut dyn NativeContext,
    save_module: SaveModule,
    session_key: &PhpString,
) -> Option<PhpString> {
    match save_module {
        SaveModule::FilesModule => read_files_module(native_context, session_key.get_byte_slice()),
        SaveModule::UserModule => {
            match call_user_handler(
                native_context,
                UserHandlerKind::ReadData,
                vec![PhpValue::String(session_key.clone())],
            ) {
                Some(PhpValue::String(session_data)) => Some(session_data),
                _ => None,
            }
        }
    }
}

/// `s_write`.
pub(crate) fn write_save_module(
    native_context: &mut dyn NativeContext,
    save_module: SaveModule,
    session_key: &PhpString,
    session_data: &PhpString,
) -> bool {
    match save_module {
        SaveModule::FilesModule => write_files_module(
            native_context,
            session_key.get_byte_slice(),
            session_data.get_byte_slice(),
        ),
        SaveModule::UserModule => {
            let return_value = call_user_handler(
                native_context,
                UserHandlerKind::WriteData,
                vec![
                    PhpValue::String(session_key.clone()),
                    PhpValue::String(session_data.clone()),
                ],
            );
            check_bool_return(native_context, return_value)
        }
    }
}

/// `s_destroy`.
pub(crate) fn destroy_save_module(
    native_context: &mut dyn NativeContext,
    save_module: SaveModule,
    session_key: &PhpString,
) -> bool {
    match save_module {
        SaveModule::FilesModule => {
            destroy_files_module(native_context, session_key.get_byte_slice())
        }
        SaveModule::UserModule => {
            let return_value = call_user_handler(
                native_context,
                UserHandlerKind::DestroySession,
                vec![PhpValue::String(session_key.clone())],
            );
            check_bool_return(native_context, return_value)
        }
    }
}

/// `s_gc`: how many sessions were deleted, -1 on failure.
pub(crate) fn collect_save_module_garbage(
    native_context: &mut dyn NativeContext,
    save_module: SaveModule,
    max_lifetime: i64,
) -> i64 {
    match save_module {
        SaveModule::FilesModule => collect_files_garbage(native_context, max_lifetime),
        SaveModule::UserModule => {
            match call_user_handler(
                native_context,
                UserHandlerKind::CollectGarbage,
                vec![PhpValue::Int(max_lifetime)],
            ) {
                Some(PhpValue::Int(deleted_count)) => deleted_count,
                // The older API returned true.
                Some(PhpValue::Bool(true)) => 1,
                _ => -1,
            }
        }
    }
}

/// `s_create_sid`: a new id; `None` on failure (an `Error` may be
/// pending).
pub(crate) fn create_save_module_sid(
    native_context: &mut dyn NativeContext,
    save_module: SaveModule,
) -> Option<PhpString> {
    match save_module {
        SaveModule::FilesModule => create_files_sid(native_context),
        SaveModule::UserModule => {
            if get_session_state(native_context)
                .user_handler
                .create_sid_handler
                .is_none()
            {
                return create_session_id(native_context);
            }
            match call_user_handler(native_context, UserHandlerKind::CreateId, Vec::new()) {
                Some(PhpValue::String(new_id)) => Some(new_id),
                Some(_) => {
                    throw_session_error(native_context, "Session id must be a string".to_string());
                    None
                }
                None => {
                    throw_session_error(
                        native_context,
                        "No session id returned by function".to_string(),
                    );
                    None
                }
            }
        }
    }
}

/// Whether the module checks ids (`PS(mod)->s_validate_sid`, and for the
/// user module a `validateId` handler when `is_strict`).
pub(crate) fn has_user_validate_handler(native_context: &mut dyn NativeContext) -> bool {
    get_session_state(native_context)
        .user_handler
        .validate_sid_handler
        .is_some()
}

/// `s_validate_sid`: whether a session of this id exists.
pub(crate) fn validate_save_module_sid(
    native_context: &mut dyn NativeContext,
    save_module: SaveModule,
    session_key: &PhpString,
) -> bool {
    match save_module {
        SaveModule::FilesModule => validate_files_sid(native_context, session_key.get_byte_slice()),
        SaveModule::UserModule => {
            if !has_user_validate_handler(native_context) {
                return true;
            }
            let return_value = call_user_handler(
                native_context,
                UserHandlerKind::ValidateId,
                vec![PhpValue::String(session_key.clone())],
            );
            check_bool_return(native_context, return_value)
        }
    }
}

/// `s_update_timestamp`: the data didn't change (`session.lazy_write`).
pub(crate) fn update_save_module_timestamp(
    native_context: &mut dyn NativeContext,
    save_module: SaveModule,
    session_key: &PhpString,
    session_data: &PhpString,
) -> bool {
    match save_module {
        SaveModule::FilesModule => update_files_timestamp(
            native_context,
            session_key.get_byte_slice(),
            session_data.get_byte_slice(),
        ),
        SaveModule::UserModule => {
            let handler_kind = if get_session_state(native_context)
                .user_handler
                .update_timestamp_handler
                .is_some()
            {
                UserHandlerKind::UpdateTimestamp
            } else {
                UserHandlerKind::WriteData
            };
            let return_value = call_user_handler(
                native_context,
                handler_kind,
                vec![
                    PhpValue::String(session_key.clone()),
                    PhpValue::String(session_data.clone()),
                ],
            );
            check_bool_return(native_context, return_value)
        }
    }
}

/// `ps_call_handler()`: calls a user handler, never two at once; `None`
/// when it threw or exited (the error is kept) or was refused.
fn call_user_handler(
    native_context: &mut dyn NativeContext,
    handler_kind: UserHandlerKind,
    argument_items: Vec<PhpValue>,
) -> Option<PhpValue> {
    let session_state = get_session_state(native_context);
    if session_state.is_in_save_handler {
        session_state.is_in_save_handler = false;
        report_session_warning(
            native_context,
            "Cannot call session save handler in a recursive manner",
        );
        return None;
    }
    let user_handler = &session_state.user_handler;
    let handler_value = match handler_kind {
        UserHandlerKind::OpenSession => user_handler.open_handler.clone(),
        UserHandlerKind::CloseSession => user_handler.close_handler.clone(),
        UserHandlerKind::ReadData => user_handler.read_handler.clone(),
        UserHandlerKind::WriteData => user_handler.write_handler.clone(),
        UserHandlerKind::DestroySession => user_handler.destroy_handler.clone(),
        UserHandlerKind::CollectGarbage => user_handler.gc_handler.clone(),
        UserHandlerKind::CreateId => user_handler.create_sid_handler.clone(),
        UserHandlerKind::ValidateId => user_handler.validate_sid_handler.clone(),
        UserHandlerKind::UpdateTimestamp => user_handler.update_timestamp_handler.clone(),
    };
    let handler_value = handler_value?;
    session_state.is_in_save_handler = true;
    let call_result = native_context.call_value(&handler_value, argument_items);
    get_session_state(native_context).is_in_save_handler = false;
    match call_result {
        Ok(return_value) => Some(return_value),
        Err(native_error) => {
            keep_session_error(native_context, native_error);
            None
        }
    }
}

/// `verify_bool_return_type_userland_calls()`: true for success. `0` and
/// `-1` are deprecated stand-ins for true and false; anything else but a
/// bool is a `TypeError`.
fn check_bool_return(
    native_context: &mut dyn NativeContext,
    return_value: Option<PhpValue>,
) -> bool {
    let Some(return_value) = return_value else {
        return false;
    };
    match return_value.resolve_reference() {
        PhpValue::Bool(bool_value) => bool_value,
        PhpValue::Int(int_value @ (0 | -1)) => {
            if !has_pending_exception(native_context) {
                report_session_diagnostic(
                    native_context,
                    DiagnosticLevel::Deprecated,
                    "Session callback must have a return value of type bool, int returned",
                );
            }
            int_value == 0
        }
        other_value => {
            if !has_pending_exception(native_context) {
                keep_session_error(
                    native_context,
                    NativeError::create_type_error(format!(
                        "Session callback must have a return value of type bool, {} returned",
                        describe_value_name(&other_value)
                    )),
                );
            }
            false
        }
    }
}
