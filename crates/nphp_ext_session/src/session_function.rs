//! The session functions (`session_start()`, `session_id()`, ...), from
//! php-src's `PHP_FUNCTION(session_*)`.

use nphp_ext_api::NativeContextShortcut;
use nphp_ext_api::php_stream::describe_value_name;
use nphp_ext_api::{
    ArrayKey, DiagnosticLevel, NativeContext, NativeError, NativeResult, PhpArray, PhpString,
    PhpValue,
};

use crate::save_module::{
    close_save_module, create_save_module_sid, destroy_save_module, has_user_validate_handler,
    open_save_module, read_save_module, validate_save_module_sid, write_save_module,
};
use crate::session_core::{
    abort_session, clear_session_array, collect_session_garbage, create_session_id, decode_session,
    destroy_session, encode_session, find_current_module, find_effective_status, flush_session,
    initialize_session, is_module_open, reset_session_id, start_session,
};
use crate::session_ini::{read_setting_flag, read_setting_quantity, read_setting_text};
use crate::session_state::{
    SaveModule, SessionStatus, are_headers_sent, begin_session_call, get_session_state,
    has_pending_exception, keep_session_error, read_session_status, report_already_started,
    report_headers_sent, report_session_diagnostic, report_session_warning, set_session_status,
    throw_session_error, update_session_global,
};

/// `PS_MAX_SID_LENGTH`.
const MAX_SID_LENGTH: usize = 256;

/// The handler parameters of `session_set_save_handler()`'s callables
/// form, in order.
const HANDLER_PARAMETER_ITEMS: [&str; 9] = [
    "open",
    "close",
    "read",
    "write",
    "destroy",
    "gc",
    "create_sid",
    "validate_sid",
    "update_timestamp",
];

/// `session_name(?string $name = null): string|false`.
pub(crate) fn run_session_name(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    let new_name = read_path_argument(native_context, 0, "name")?;
    if new_name.is_some() && !can_change_setting(native_context, "name", false) {
        return Ok(PhpValue::Bool(false));
    }
    let current_name = read_setting_text(native_context, "session.name");
    if let Some(new_name) = new_name {
        native_context.change_ini_value("session.name", &new_name);
    }
    Ok(PhpValue::String(current_name))
}

/// `session_module_name(?string $module = null): string|false`.
pub(crate) fn run_session_module_name(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    let new_module = native_context.read_optional_string_argument(0);
    if new_module.is_some() && !can_change_setting(native_context, "save handler module", false) {
        return Ok(PhpValue::Bool(false));
    }
    let current_module = find_current_module(native_context);
    let current_name = current_module.map_or("", SaveModule::get_module_name);
    if let Some(new_module) = new_module {
        if new_module.get_byte_slice().eq_ignore_ascii_case(b"user") {
            return Err(native_context.create_argument_error(
                "ValueError",
                1,
                "module",
                "cannot be \"user\"",
            ));
        }
        if SaveModule::find_save_module(new_module.get_byte_slice()).is_none() {
            report_session_warning(
                native_context,
                &format!(
                    "Session handler module \"{}\" cannot be found",
                    describe_c_text(new_module.get_byte_slice())
                ),
            );
            return Ok(PhpValue::Bool(false));
        }
        if is_module_open(native_context)
            && let Some(current_module) = current_module
        {
            close_save_module(native_context, current_module);
        }
        get_session_state(native_context).files_data = None;
        native_context.change_ini_value("session.save_handler", &new_module);
    }
    Ok(PhpValue::String(PhpString::from(current_name)))
}

/// `session_save_path(?string $path = null): string|false`.
pub(crate) fn run_session_save_path(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    let new_path = read_path_argument(native_context, 0, "path")?;
    if new_path.is_some() && !can_change_setting(native_context, "save path", false) {
        return Ok(PhpValue::Bool(false));
    }
    let current_path = read_setting_text(native_context, "session.save_path");
    if let Some(new_path) = new_path {
        native_context.change_ini_value("session.save_path", &new_path);
    }
    Ok(PhpValue::String(current_path))
}

/// `session_id(?string $id = null): string|false`.
pub(crate) fn run_session_id(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    let new_id = native_context.read_optional_string_argument(0);
    if new_id.is_some() && !can_change_setting(native_context, "ID", true) {
        return Ok(PhpValue::Bool(false));
    }
    let session_state = get_session_state(native_context);
    // The id up to a NUL byte, as php-src returns it.
    let current_id = session_state
        .session_id
        .as_ref()
        .map_or_else(PhpString::create_empty, |session_id| {
            PhpString::from(describe_c_bytes(session_id.get_byte_slice()))
        });
    if let Some(new_id) = new_id {
        session_state.session_id = Some(new_id);
    }
    Ok(PhpValue::String(current_id))
}

/// `session_regenerate_id(bool $delete_old_session = false): bool`.
pub(crate) fn run_session_regenerate_id(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    let should_delete = native_context.read_bool_argument(0);
    if read_session_status() != SessionStatus::Active {
        report_already_started(
            native_context,
            DiagnosticLevel::Warning,
            "Session ID cannot be regenerated when there is no active session",
        );
        return Ok(PhpValue::Bool(false));
    }
    if are_headers_sent(native_context) {
        report_headers_sent(
            native_context,
            DiagnosticLevel::Warning,
            "Session ID cannot be regenerated after headers have already been sent",
        );
        return Ok(PhpValue::Bool(false));
    }
    let Some(save_module) = find_current_module(native_context) else {
        return Ok(PhpValue::Bool(false));
    };
    let module_label = save_module.get_module_name();
    let save_path = read_setting_text(native_context, "session.save_path").convert_to_lossy_text();
    let old_id = get_session_state(native_context)
        .session_id
        .clone()
        .unwrap_or_else(PhpString::create_empty);
    if should_delete {
        if !destroy_save_module(native_context, save_module, &old_id) {
            close_save_module(native_context, save_module);
            set_session_status(SessionStatus::NoSession);
            if !has_pending_exception(native_context) {
                report_session_warning(
                    native_context,
                    &format!(
                        "Session object destruction failed. ID: {module_label} (path: {save_path})"
                    ),
                );
            }
            return Ok(PhpValue::Bool(false));
        }
    } else {
        let encoded_data = encode_session(native_context).unwrap_or_else(PhpString::create_empty);
        if !write_save_module(native_context, save_module, &old_id, &encoded_data) {
            close_save_module(native_context, save_module);
            set_session_status(SessionStatus::NoSession);
            report_session_warning(
                native_context,
                &format!("Session write failed. ID: {module_label} (path: {save_path})"),
            );
            return Ok(PhpValue::Bool(false));
        }
    }
    close_save_module(native_context, save_module);
    if read_session_status() != SessionStatus::Active {
        report_session_warning(
            native_context,
            "Session ID cannot be regenerated because the save handler closed the session",
        );
        return Ok(PhpValue::Bool(false));
    }
    {
        let session_state = get_session_state(native_context);
        session_state.saved_session_data = None;
        session_state.session_id = None;
    }
    let session_name = read_setting_text(native_context, "session.name");
    if !open_save_module(
        native_context,
        save_module,
        save_path.as_bytes(),
        session_name.get_byte_slice(),
    ) {
        set_session_status(SessionStatus::NoSession);
        throw_session_error(
            native_context,
            format!("Failed to open session: {module_label} (path: {save_path})"),
        );
        return Ok(PhpValue::Null);
    }
    let Some(mut new_id) = create_save_module_sid(native_context, save_module) else {
        set_session_status(SessionStatus::NoSession);
        throw_session_error(
            native_context,
            format!("Failed to create new session ID: {module_label} (path: {save_path})"),
        );
        return Ok(PhpValue::Null);
    };
    let is_user_implemented = get_session_state(native_context).is_user_implemented;
    if read_setting_flag(native_context, "session.use_strict_mode")
        && (!is_user_implemented || has_user_validate_handler(native_context))
    {
        for _ in 0..3 {
            if !validate_save_module_sid(native_context, save_module, &new_id) {
                break;
            }
            match create_save_module_sid(native_context, save_module) {
                Some(next_id) => new_id = next_id,
                None => {
                    close_save_module(native_context, save_module);
                    set_session_status(SessionStatus::NoSession);
                    throw_session_error(
                        native_context,
                        format!(
                            "Failed to create session ID by collision: {module_label} (path: {save_path})"
                        ),
                    );
                    return Ok(PhpValue::Null);
                }
            }
        }
    }
    get_session_state(native_context).session_id = Some(new_id.clone());
    if read_save_module(native_context, save_module, &new_id).is_none() {
        close_save_module(native_context, save_module);
        set_session_status(SessionStatus::NoSession);
        throw_session_error(
            native_context,
            format!("Failed to create(read) session ID: {module_label} (path: {save_path})"),
        );
        return Ok(PhpValue::Null);
    }
    if read_setting_flag(native_context, "session.use_cookies") {
        get_session_state(native_context).should_send_cookie = true;
    }
    Ok(PhpValue::Bool(reset_session_id(native_context)))
}

/// `session_create_id(string $prefix = ""): string|false`.
pub(crate) fn run_session_create_id(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    let id_prefix = read_path_argument(native_context, 0, "prefix")?.unwrap_or_default();
    let mut id_bytes = Vec::new();
    if !id_prefix.is_empty() {
        if id_prefix.get_length() > MAX_SID_LENGTH {
            return Err(native_context.create_argument_error(
                "ValueError",
                1,
                "prefix",
                &format!("cannot be longer than {MAX_SID_LENGTH} characters"),
            ));
        }
        if !id_prefix
            .get_byte_slice()
            .iter()
            .all(|prefix_byte| prefix_byte.is_ascii_alphanumeric() || b",-".contains(prefix_byte))
        {
            report_session_warning(
                native_context,
                "Prefix cannot contain special characters. Only the A-Z, a-z, 0-9, \"-\", and \",\" characters are allowed",
            );
            return Ok(PhpValue::Bool(false));
        }
        id_bytes.extend_from_slice(id_prefix.get_byte_slice());
    }
    let is_in_save_handler = get_session_state(native_context).is_in_save_handler;
    let new_id = match find_current_module(native_context) {
        Some(save_module)
            if !is_in_save_handler && read_session_status() == SessionStatus::Active =>
        {
            let mut new_id = None;
            for _ in 0..3 {
                new_id = create_save_module_sid(native_context, save_module);
                let Some(created_id) = &new_id else {
                    break;
                };
                let can_validate = save_module == SaveModule::FilesModule
                    || !get_session_state(native_context).is_user_implemented
                    || has_user_validate_handler(native_context);
                if !can_validate
                    || !validate_save_module_sid(native_context, save_module, created_id)
                {
                    break;
                }
                new_id = None;
            }
            new_id
        }
        _ => create_session_id(native_context),
    };
    let Some(new_id) = new_id else {
        if has_pending_exception(native_context) {
            return Ok(PhpValue::Null);
        }
        report_session_warning(native_context, "Failed to create new ID");
        return Ok(PhpValue::Bool(false));
    };
    id_bytes.extend_from_slice(new_id.get_byte_slice());
    Ok(PhpValue::String(PhpString::from(id_bytes)))
}

/// `session_cache_limiter(?string $value = null): string|false`.
pub(crate) fn run_session_cache_limiter(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    let new_limiter = native_context.read_optional_string_argument(0);
    if new_limiter.is_some() {
        if read_session_status() == SessionStatus::Active {
            report_already_started(
                native_context,
                DiagnosticLevel::Warning,
                "Session cache limiter cannot be changed when a session is active",
            );
            return Ok(PhpValue::Bool(false));
        }
        if are_headers_sent(native_context) {
            report_headers_sent(
                native_context,
                DiagnosticLevel::Warning,
                "Session cache limiter cannot be changed after headers have already been sent",
            );
            return Ok(PhpValue::Bool(false));
        }
    }
    let current_limiter = read_setting_text(native_context, "session.cache_limiter");
    if let Some(new_limiter) = new_limiter {
        native_context.change_ini_value("session.cache_limiter", &new_limiter);
    }
    Ok(PhpValue::String(current_limiter))
}

/// `session_cache_expire(?int $value = null): int|false`.
pub(crate) fn run_session_cache_expire(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    let new_expire = native_context.read_optional_int_argument(0);
    let current_expire = read_setting_quantity(native_context, "session.cache_expire");
    if new_expire.is_some() {
        if read_session_status() == SessionStatus::Active {
            report_already_started(
                native_context,
                DiagnosticLevel::Warning,
                "Session cache expiration cannot be changed when a session is active",
            );
            return Ok(PhpValue::Int(current_expire));
        }
        if are_headers_sent(native_context) {
            report_headers_sent(
                native_context,
                DiagnosticLevel::Warning,
                "Session cache expiration cannot be changed after headers have already been sent",
            );
            return Ok(PhpValue::Bool(false));
        }
    }
    if let Some(new_expire) = new_expire {
        native_context.change_ini_value(
            "session.cache_expire",
            &PhpString::from(new_expire.to_string()),
        );
    }
    Ok(PhpValue::Int(current_expire))
}

/// `session_encode(): string|false`.
pub(crate) fn run_session_encode(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    Ok(encode_session(native_context).map_or(PhpValue::Bool(false), PhpValue::String))
}

/// `session_decode(string $data): bool`.
pub(crate) fn run_session_decode(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    let session_data = native_context.read_string_argument(0);
    if read_session_status() != SessionStatus::Active {
        report_session_warning(
            native_context,
            "Session data cannot be decoded when there is no active session",
        );
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(decode_session(
        native_context,
        session_data.get_byte_slice(),
    )))
}

/// `session_start(array $options = []): bool`.
pub(crate) fn run_session_start(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    let option_array = native_context.read_array_argument(0);
    if read_session_status() == SessionStatus::Active {
        report_already_started(
            native_context,
            DiagnosticLevel::Notice,
            "Ignoring session_start() because a session is already active",
        );
        return Ok(PhpValue::Bool(true));
    }
    if read_setting_flag(native_context, "session.use_cookies") && are_headers_sent(native_context)
    {
        report_headers_sent(
            native_context,
            DiagnosticLevel::Warning,
            "Session cannot be started after headers have already been sent",
        );
        return Ok(PhpValue::Bool(false));
    }
    let mut should_close = false;
    for (option_key, option_value) in option_array.iterate_entry_items() {
        let ArrayKey::String(option_name) = option_key else {
            return Err(native_context.create_argument_error(
                "ValueError",
                1,
                "options",
                "must be of type array with keys as string",
            ));
        };
        let option_value = option_value.resolve_reference();
        let option_text = option_name.convert_to_lossy_text();
        if !matches!(
            option_value,
            PhpValue::String(_) | PhpValue::Bool(_) | PhpValue::Int(_)
        ) {
            return Err(NativeError::create_type_error(format!(
                "{}(): Option \"{option_text}\" must be of type string|int|bool, {} given",
                native_context.get_function_name(),
                describe_value_name(&option_value)
            )));
        }
        if option_name.get_byte_slice() == b"read_and_close" {
            let close_number = match &option_value {
                PhpValue::String(close_text) => {
                    match parse_integer_string(close_text.get_byte_slice()) {
                        Some(close_number) => close_number,
                        None => {
                            return Err(NativeError::create_type_error(format!(
                                "{}(): Option \"{option_text}\" value must be of type compatible with int, \"{}\" given",
                                native_context.get_function_name(),
                                describe_c_text(close_text.get_byte_slice())
                            )));
                        }
                    }
                }
                other_value => native_context.convert_to_int(other_value),
            };
            should_close = close_number > 0;
            continue;
        }
        let value_text = match &option_value {
            PhpValue::String(value_text) => value_text.clone(),
            PhpValue::Bool(true) => PhpString::from("1"),
            PhpValue::Bool(false) => PhpString::create_empty(),
            PhpValue::Int(int_value) => PhpString::from(int_value.to_string()),
            _ => PhpString::create_empty(),
        };
        let mut setting_name = b"session.".to_vec();
        setting_name.extend_from_slice(option_name.get_byte_slice());
        let is_changed = std::str::from_utf8(&setting_name).is_ok_and(|setting_text| {
            !setting_text.contains('\0')
                && native_context.change_ini_value(setting_text, &value_text)
        });
        if !is_changed {
            report_session_warning(
                native_context,
                &format!(
                    "Setting option \"{}\" failed",
                    describe_c_text(option_name.get_byte_slice())
                ),
            );
        }
    }
    start_session(native_context);
    if read_session_status() != SessionStatus::Active {
        clear_session_array(native_context);
        return Ok(PhpValue::Bool(false));
    }
    if should_close {
        flush_session(native_context, false);
    }
    Ok(PhpValue::Bool(true))
}

/// `session_destroy(): bool`.
pub(crate) fn run_session_destroy(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    Ok(PhpValue::Bool(destroy_session(native_context)))
}

/// `session_unset(): bool`.
pub(crate) fn run_session_unset(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    if read_session_status() != SessionStatus::Active {
        return Ok(PhpValue::Bool(false));
    }
    clear_session_array(native_context);
    Ok(PhpValue::Bool(true))
}

/// `session_gc(): int|false`.
pub(crate) fn run_session_gc(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    if read_session_status() != SessionStatus::Active {
        report_session_warning(
            native_context,
            "Session cannot be garbage collected when there is no active session",
        );
        return Ok(PhpValue::Bool(false));
    }
    let deleted_count = collect_session_garbage(native_context, true);
    if deleted_count < 0 {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Int(deleted_count))
}

/// `session_write_close(): bool` (and `session_commit()`).
pub(crate) fn run_session_write_close(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    if read_session_status() != SessionStatus::Active {
        return Ok(PhpValue::Bool(false));
    }
    flush_session(native_context, true);
    Ok(PhpValue::Bool(true))
}

/// `session_abort(): bool`.
pub(crate) fn run_session_abort(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    if read_session_status() != SessionStatus::Active {
        return Ok(PhpValue::Bool(false));
    }
    abort_session(native_context);
    Ok(PhpValue::Bool(true))
}

/// `session_reset(): bool`: reads the session's data again.
pub(crate) fn run_session_reset(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    if read_session_status() != SessionStatus::Active {
        return Ok(PhpValue::Bool(false));
    }
    initialize_session(native_context);
    Ok(PhpValue::Bool(true))
}

/// `session_status(): int`.
pub(crate) fn run_session_status(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    Ok(PhpValue::Int(
        find_effective_status(native_context).get_status_number(),
    ))
}

/// `session_register_shutdown(): void`: `session_write_close()` runs as
/// a shutdown function.
pub(crate) fn run_session_register_shutdown(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    begin_session_call(native_context);
    register_shutdown_call(native_context, "session_write_close")?;
    Ok(PhpValue::Null)
}

/// `session_get_cookie_params(): array`.
pub(crate) fn run_session_get_cookie_params(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    begin_session_call(native_context);
    let mut cookie_array = PhpArray::create_empty();
    let mut add_entry = |entry_name: &str, entry_value: PhpValue| {
        cookie_array.set_value(ArrayKey::String(PhpString::from(entry_name)), entry_value);
    };
    add_entry(
        "lifetime",
        PhpValue::Int(read_setting_quantity(
            native_context,
            "session.cookie_lifetime",
        )),
    );
    add_entry(
        "path",
        PhpValue::String(read_setting_text(native_context, "session.cookie_path")),
    );
    add_entry(
        "domain",
        PhpValue::String(read_setting_text(native_context, "session.cookie_domain")),
    );
    add_entry(
        "secure",
        PhpValue::Bool(read_setting_flag(native_context, "session.cookie_secure")),
    );
    add_entry(
        "partitioned",
        PhpValue::Bool(read_setting_flag(
            native_context,
            "session.cookie_partitioned",
        )),
    );
    add_entry(
        "httponly",
        PhpValue::Bool(read_setting_flag(native_context, "session.cookie_httponly")),
    );
    add_entry(
        "samesite",
        PhpValue::String(read_setting_text(native_context, "session.cookie_samesite")),
    );
    Ok(PhpValue::Array(cookie_array))
}

/// `session_set_cookie_params(array|int $lifetime_or_options, ?string
/// $path = null, ?string $domain = null, ?bool $secure = null, ?bool
/// $httponly = null): bool`.
pub(crate) fn run_session_set_cookie_params(
    native_context: &mut dyn NativeContext,
) -> NativeResult {
    begin_session_call(native_context);
    let first_value = native_context.read_argument(0).resolve_reference();
    let mut cookie_path = native_context.read_optional_string_argument(1);
    let mut cookie_domain = native_context.read_optional_string_argument(2);
    let mut is_secure = read_optional_bool(native_context, 3);
    let mut is_http_only = read_optional_bool(native_context, 4);
    if !read_setting_flag(native_context, "session.use_cookies") {
        report_session_warning(
            native_context,
            "Session cookies cannot be used when session.use_cookies is disabled",
        );
        return Ok(PhpValue::Bool(false));
    }
    if read_session_status() == SessionStatus::Active {
        report_already_started(
            native_context,
            DiagnosticLevel::Warning,
            "Session cookie parameters cannot be changed when a session is active",
        );
        return Ok(PhpValue::Bool(false));
    }
    if are_headers_sent(native_context) {
        report_headers_sent(
            native_context,
            DiagnosticLevel::Warning,
            "Session cookie parameters cannot be changed after headers have already been sent",
        );
        return Ok(PhpValue::Bool(false));
    }
    let mut cookie_lifetime = None;
    let mut is_partitioned = None;
    let mut same_site = None;
    match first_value {
        PhpValue::Array(option_array) => {
            for (argument_number, parameter_name, is_given) in [
                (2, "path", cookie_path.is_some()),
                (3, "domain", cookie_domain.is_some()),
                (4, "secure", is_secure.is_some()),
                (5, "httponly", is_http_only.is_some()),
            ] {
                if is_given {
                    return Err(native_context.create_argument_error(
                        "ValueError",
                        argument_number,
                        parameter_name,
                        "must be null when argument #1 ($lifetime_or_options) is an array",
                    ));
                }
            }
            let mut found_count = 0;
            for (option_key, option_value) in option_array.iterate_entry_items() {
                let ArrayKey::String(option_name) = option_key else {
                    report_session_warning(
                        native_context,
                        "Argument #1 ($lifetime_or_options) cannot contain numeric keys",
                    );
                    continue;
                };
                let option_value = option_value.resolve_reference();
                let name_bytes = option_name.get_byte_slice().to_ascii_lowercase();
                match name_bytes.as_slice() {
                    b"lifetime" | b"path" | b"domain" | b"samesite" => {
                        let option_text = native_context.convert_to_string(&option_value)?;
                        match name_bytes.as_slice() {
                            b"lifetime" => cookie_lifetime = Some(option_text),
                            b"path" => cookie_path = Some(option_text),
                            b"domain" => cookie_domain = Some(option_text),
                            _ => same_site = Some(option_text),
                        }
                    }
                    b"secure" => is_secure = Some(native_context.convert_to_bool(&option_value)),
                    b"partitioned" => {
                        is_partitioned = Some(native_context.convert_to_bool(&option_value))
                    }
                    b"httponly" => {
                        is_http_only = Some(native_context.convert_to_bool(&option_value))
                    }
                    _ => {
                        report_session_warning(
                            native_context,
                            &format!(
                                "Argument #1 ($lifetime_or_options) contains an unrecognized key \"{}\"",
                                describe_c_text(option_name.get_byte_slice())
                            ),
                        );
                        continue;
                    }
                }
                found_count += 1;
            }
            if found_count == 0 {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    1,
                    "lifetime_or_options",
                    "must contain at least 1 valid key",
                ));
            }
        }
        other_value => {
            let lifetime_number = native_context.convert_to_int(&other_value);
            cookie_lifetime = Some(PhpString::from(lifetime_number.to_string()));
        }
    }
    let make_flag_text = |flag_value: bool| PhpString::from(if flag_value { "1" } else { "0" });
    let change_items = [
        ("session.cookie_lifetime", cookie_lifetime),
        ("session.cookie_path", cookie_path),
        ("session.cookie_domain", cookie_domain),
        ("session.cookie_secure", is_secure.map(make_flag_text)),
        (
            "session.cookie_partitioned",
            is_partitioned.map(make_flag_text),
        ),
        ("session.cookie_httponly", is_http_only.map(make_flag_text)),
        ("session.cookie_samesite", same_site),
    ];
    for (setting_name, new_value) in change_items {
        if let Some(new_value) = new_value
            && !native_context.change_ini_value(setting_name, &new_value)
        {
            return Ok(PhpValue::Bool(false));
        }
    }
    Ok(PhpValue::Bool(true))
}

/// `session_set_save_handler()`: an object implementing
/// `SessionHandlerInterface` (and whether to write the session at
/// shutdown), or the deprecated separate callables.
pub(crate) fn run_session_set_save_handler(native_context: &mut dyn NativeContext) -> NativeResult {
    begin_session_call(native_context);
    let argument_count = native_context.get_argument_count();
    if argument_count <= 2 {
        return set_handler_object(native_context);
    }
    report_session_diagnostic(
        native_context,
        DiagnosticLevel::Deprecated,
        "Providing individual callbacks instead of an object implementing SessionHandlerInterface is deprecated",
    );
    if argument_count < 6 {
        return Err(NativeError::create_throw(
            "ArgumentCountError",
            format!(
                "{}() expects at least 6 arguments, {argument_count} given",
                native_context.get_function_name()
            ),
        ));
    }
    if argument_count > 9 {
        return Err(NativeError::create_throw(
            "ArgumentCountError",
            format!(
                "{}() expects at most 9 arguments, {argument_count} given",
                native_context.get_function_name()
            ),
        ));
    }
    let mut handler_items: Vec<Option<PhpValue>> = Vec::with_capacity(9);
    for (parameter_index, parameter_name) in HANDLER_PARAMETER_ITEMS.iter().enumerate() {
        let handler_value = native_context
            .read_argument(parameter_index)
            .resolve_reference();
        let is_optional = parameter_index >= 6;
        if is_optional && matches!(handler_value, PhpValue::Null) {
            handler_items.push(None);
            continue;
        }
        if !native_context.check_callable(&handler_value) {
            let problem_text = describe_callable_problem(native_context, &handler_value);
            return Err(native_context.create_argument_error(
                "TypeError",
                parameter_index + 1,
                parameter_name,
                &format!(
                    "must be a valid callback{}, {problem_text}",
                    if is_optional { " or null" } else { "" }
                ),
            ));
        }
        handler_items.push(Some(handler_value));
    }
    if !can_change_handler(native_context) {
        return Ok(PhpValue::Bool(false));
    }
    get_session_state(native_context).user_class_name = None;
    native_context.remove_named_shutdown("session_shutdown");
    if find_current_module(native_context) != Some(SaveModule::UserModule) {
        set_user_module_setting(native_context);
    }
    let user_handler = &mut get_session_state(native_context).user_handler;
    let handler_slot_items = [
        &mut user_handler.open_handler,
        &mut user_handler.close_handler,
        &mut user_handler.read_handler,
        &mut user_handler.write_handler,
        &mut user_handler.destroy_handler,
        &mut user_handler.gc_handler,
        &mut user_handler.create_sid_handler,
        &mut user_handler.validate_sid_handler,
        &mut user_handler.update_timestamp_handler,
    ];
    for (handler_slot, handler_value) in handler_slot_items.into_iter().zip(handler_items) {
        // An optional handler not given keeps the one set before.
        if handler_value.is_some() {
            *handler_slot = handler_value;
        }
    }
    Ok(PhpValue::Bool(true))
}

/// `session_set_save_handler(SessionHandlerInterface $sessionhandler,
/// bool $register_shutdown = true)`.
fn set_handler_object(native_context: &mut dyn NativeContext) -> NativeResult {
    let handler_value = native_context.read_argument(0).resolve_reference();
    let handler_object = match &handler_value {
        PhpValue::Object(handler_object)
            if native_context.is_instance_of(handler_object, "SessionHandlerInterface") =>
        {
            handler_object.clone()
        }
        _ => {
            return Err(native_context.create_argument_error(
                "TypeError",
                1,
                "open",
                &format!(
                    "must be of type SessionHandlerInterface, {} given",
                    describe_value_name(&handler_value)
                ),
            ));
        }
    };
    let should_register = if native_context.is_argument_passed(1) {
        match native_context.read_argument(1).resolve_reference() {
            PhpValue::Bool(flag_value) => flag_value,
            scalar_value @ (PhpValue::Int(_) | PhpValue::Float(_) | PhpValue::String(_))
                if !native_context.is_caller_strict() =>
            {
                native_context.convert_to_bool(&scalar_value)
            }
            other_value => {
                return Err(native_context.create_argument_error(
                    "TypeError",
                    2,
                    "close",
                    &format!(
                        "must be of type bool, {} given",
                        describe_value_name(&other_value)
                    ),
                ));
            }
        }
    } else {
        true
    };
    if !can_change_handler(native_context) {
        return Ok(PhpValue::Bool(false));
    }
    let make_method_handler = |method_name: &str| {
        let mut callable_array = PhpArray::create_empty();
        let _ = callable_array.push_value(PhpValue::Object(handler_object.clone()));
        let _ = callable_array.push_value(PhpValue::String(PhpString::from(method_name)));
        Some(PhpValue::Array(callable_array))
    };
    let has_id_interface = native_context.is_instance_of(&handler_object, "SessionIdInterface")
        || native_context.has_method(&handler_object, "create_sid");
    let has_timestamp_interface =
        native_context.is_instance_of(&handler_object, "SessionUpdateTimestampHandlerInterface");
    let has_validate_method =
        has_timestamp_interface || native_context.has_method(&handler_object, "validateId");
    let has_update_method =
        has_timestamp_interface || native_context.has_method(&handler_object, "updateTimestamp");
    let class_name = handler_object.get_display_class_name();
    let session_state = get_session_state(native_context);
    session_state.user_class_name = Some(class_name);
    let user_handler = &mut session_state.user_handler;
    user_handler.open_handler = make_method_handler("open");
    user_handler.close_handler = make_method_handler("close");
    user_handler.read_handler = make_method_handler("read");
    user_handler.write_handler = make_method_handler("write");
    user_handler.destroy_handler = make_method_handler("destroy");
    user_handler.gc_handler = make_method_handler("gc");
    user_handler.create_sid_handler = if has_id_interface {
        make_method_handler("create_sid")
    } else {
        None
    };
    user_handler.validate_sid_handler = if has_validate_method {
        make_method_handler("validateid")
    } else {
        None
    };
    user_handler.update_timestamp_handler = if has_update_method {
        make_method_handler("updatetimestamp")
    } else {
        None
    };
    // php-src's shutdown function named `session_shutdown`.
    if should_register {
        native_context.register_named_shutdown(
            "session_shutdown",
            PhpValue::String(PhpString::from("session_register_shutdown")),
        );
    } else {
        native_context.remove_named_shutdown("session_shutdown");
    }
    if read_session_status() != SessionStatus::Active
        && find_current_module(native_context) != Some(SaveModule::UserModule)
    {
        set_user_module_setting(native_context);
    }
    Ok(PhpValue::Bool(true))
}

/// `set_user_save_handler_ini()`: `session.save_handler` becomes `user`.
fn set_user_module_setting(native_context: &mut dyn NativeContext) {
    update_session_global(|session_global| session_global.is_handler_setting = true);
    native_context.change_ini_value("session.save_handler", &PhpString::from("user"));
    update_session_global(|session_global| session_global.is_handler_setting = false);
}

/// `can_session_handler_be_changed()`.
fn can_change_handler(native_context: &mut dyn NativeContext) -> bool {
    if read_session_status() == SessionStatus::Active {
        report_already_started(
            native_context,
            DiagnosticLevel::Warning,
            "Session save handler cannot be changed when a session is active",
        );
        return false;
    }
    if are_headers_sent(native_context) {
        report_headers_sent(
            native_context,
            DiagnosticLevel::Warning,
            "Session save handler cannot be changed after headers have already been sent",
        );
        return false;
    }
    true
}

/// `php_can_change_session_setting()`.
fn can_change_setting(
    native_context: &mut dyn NativeContext,
    setting_label: &str,
    should_check_cookies: bool,
) -> bool {
    if read_session_status() == SessionStatus::Active {
        report_already_started(
            native_context,
            DiagnosticLevel::Warning,
            &format!("Session {setting_label} cannot be changed when a session is active"),
        );
        return false;
    }
    if are_headers_sent(native_context)
        && (!should_check_cookies || read_setting_flag(native_context, "session.use_cookies"))
    {
        report_headers_sent(
            native_context,
            DiagnosticLevel::Warning,
            &format!(
                "Session {setting_label} cannot be changed after headers have already been sent"
            ),
        );
        return false;
    }
    true
}

/// A `?string` parameter that may hold no NUL byte (`P!`).
fn read_path_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    parameter_name: &str,
) -> Result<Option<PhpString>, NativeError> {
    let Some(path_value) = native_context.read_optional_string_argument(parameter_index) else {
        return Ok(None);
    };
    if path_value.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            parameter_index + 1,
            parameter_name,
            "must not contain any null bytes",
        ));
    }
    Ok(Some(path_value))
}

/// A `?bool` parameter: `None` when null or not passed.
fn read_optional_bool(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Option<bool> {
    if !native_context.is_argument_passed(parameter_index) {
        return None;
    }
    match native_context
        .read_argument(parameter_index)
        .resolve_reference()
    {
        PhpValue::Null => None,
        other_value => Some(native_context.convert_to_bool(&other_value)),
    }
}

/// Registers a built-in function as a shutdown function.
fn register_shutdown_call(
    native_context: &mut dyn NativeContext,
    function_name: &str,
) -> Result<(), NativeError> {
    let register_function = PhpValue::String(PhpString::from("register_shutdown_function"));
    match native_context.call_value(
        &register_function,
        vec![PhpValue::String(PhpString::from(function_name))],
    ) {
        Ok(_) => Ok(()),
        Err(native_error) => {
            keep_session_error(native_context, native_error);
            Ok(())
        }
    }
}

/// `is_numeric_str_function()` giving an integer: optional whitespace,
/// a sign, digits, optional trailing whitespace.
fn parse_integer_string(value_bytes: &[u8]) -> Option<i64> {
    let trimmed_text = std::str::from_utf8(value_bytes).ok()?;
    let trimmed_text = trimmed_text
        .trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c'])
        .trim_end_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
    let digit_text = trimmed_text
        .strip_prefix(['+', '-'])
        .unwrap_or(trimmed_text);
    if digit_text.is_empty()
        || !digit_text
            .bytes()
            .all(|digit_byte| digit_byte.is_ascii_digit())
    {
        return None;
    }
    trimmed_text.trim_start_matches('+').parse().ok()
}

/// The bytes before a NUL byte (a C string).
fn describe_c_bytes(value_bytes: &[u8]) -> &[u8] {
    &value_bytes[..value_bytes
        .iter()
        .position(|value_byte| *value_byte == 0)
        .unwrap_or(value_bytes.len())]
}

fn describe_c_text(value_bytes: &[u8]) -> String {
    String::from_utf8_lossy(describe_c_bytes(value_bytes)).into_owned()
}

/// The text after "must be a valid callback, " (php-src's
/// `zend_is_callable_ex()` error) for a value that can't be called.
fn describe_callable_problem(
    native_context: &mut dyn NativeContext,
    callback_value: &PhpValue,
) -> String {
    match callback_value {
        PhpValue::String(function_name) => {
            let name_bytes = function_name.get_byte_slice();
            if let Some(separator_index) = name_bytes
                .windows(2)
                .position(|pair_bytes| pair_bytes == b"::")
            {
                let class_name =
                    String::from_utf8_lossy(&name_bytes[..separator_index]).into_owned();
                if native_context.find_class_name(&class_name, true).is_none() {
                    return format!("class \"{class_name}\" not found");
                }
                return format!(
                    "class {class_name} does not have a method \"{}\"",
                    String::from_utf8_lossy(&name_bytes[separator_index + 2..])
                );
            }
            format!(
                "function \"{}\" not found or invalid function name",
                function_name.convert_to_lossy_text()
            )
        }
        PhpValue::Array(callable_array) if callable_array.get_length() == 2 => {
            let class_part = callable_array
                .get_value(&0.into())
                .map(PhpValue::resolve_reference);
            let method_part = callable_array
                .get_value(&1.into())
                .map(PhpValue::resolve_reference);
            match (class_part, method_part) {
                (Some(PhpValue::Object(object_handle)), Some(PhpValue::String(method_name))) => {
                    format!(
                        "class {} does not have a method \"{}\"",
                        object_handle.get_display_class_name(),
                        method_name.convert_to_lossy_text()
                    )
                }
                (Some(PhpValue::String(class_name)), Some(PhpValue::String(method_name))) => {
                    let class_text = class_name.convert_to_lossy_text();
                    match native_context.find_class_name(&class_text, true) {
                        None => format!("class \"{class_text}\" not found"),
                        Some(declared_name) => format!(
                            "class {} does not have a method \"{}\"",
                            declared_name.convert_to_lossy_text(),
                            method_name.convert_to_lossy_text()
                        ),
                    }
                }
                (Some(PhpValue::Object(_) | PhpValue::String(_)), Some(_)) => {
                    "second array member is not a valid method".to_string()
                }
                _ => "first array member is not a valid class name or object".to_string(),
            }
        }
        PhpValue::Array(_) => "array callback must have exactly two members".to_string(),
        _ => "no array or string given".to_string(),
    }
}
