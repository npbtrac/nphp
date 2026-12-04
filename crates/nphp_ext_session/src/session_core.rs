//! The session's life (php-src's `php_session_start()`,
//! `php_session_initialize()`, `php_session_flush()`, ...): finding the
//! id, opening the save handler, reading and decoding the data into
//! `$_SESSION`, the cookie and cache headers, and writing the data back.

use nphp_ext_api::sapi_request::SapiState;
use nphp_ext_api::{
    ArrayKey, DiagnosticLevel, NativeContext, NativeResult, PhpArray, PhpString, PhpValue,
};

use crate::save_module::{
    close_save_module, collect_save_module_garbage, create_save_module_sid, destroy_save_module,
    open_save_module, read_save_module, update_save_module_timestamp, validate_save_module_sid,
    write_save_module,
};
use crate::session_ini::{
    read_setting_flag, read_setting_long, read_setting_quantity, read_setting_text,
};
use crate::session_serializer::{SerializerKind, decode_session_data, encode_session_data};
use crate::session_state::{
    SaveModule, SessionStatus, are_headers_sent, get_session_state, has_pending_exception,
    read_session_global, read_session_status, report_already_started, report_headers_sent,
    report_session_warning, set_session_status, throw_session_error, update_session_global,
};

/// The bytes a session id may be read as (`hexconvtab`).
const ID_CHARACTER_TABLE: &[u8; 64] =
    b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ,-";

/// The module `session.save_handler` names (`PS(mod)`).
pub(crate) fn find_current_module(native_context: &dyn NativeContext) -> Option<SaveModule> {
    SaveModule::find_save_module(
        read_setting_text(native_context, "session.save_handler").get_byte_slice(),
    )
}

/// The serializer `session.serialize_handler` names (`PS(serializer)`).
pub(crate) fn find_current_serializer(
    native_context: &dyn NativeContext,
) -> Option<SerializerKind> {
    SerializerKind::find_serializer(
        read_setting_text(native_context, "session.serialize_handler").get_byte_slice(),
    )
}

/// `session_status()`: disabled when the settings name no module or
/// serializer.
pub(crate) fn find_effective_status(native_context: &dyn NativeContext) -> SessionStatus {
    let session_status = read_session_status();
    if session_status == SessionStatus::NoSession
        && (find_current_module(native_context).is_none()
            || find_current_serializer(native_context).is_none())
    {
        return SessionStatus::Disabled;
    }
    session_status
}

fn read_save_path_text(native_context: &dyn NativeContext) -> String {
    read_setting_text(native_context, "session.save_path").convert_to_lossy_text()
}

/// Whether the module is open (`PS(mod_data) || PS(mod_user_implemented)`).
pub(crate) fn is_module_open(native_context: &mut dyn NativeContext) -> bool {
    let session_state = get_session_state(native_context);
    session_state.files_data.is_some() || session_state.is_user_implemented
}

/// `php_session_create_id()`: `session.sid_length` random characters of
/// `session.sid_bits_per_character` bits each.
pub(crate) fn create_session_id(native_context: &mut dyn NativeContext) -> Option<PhpString> {
    let id_length = read_setting_long(native_context, "session.sid_length").clamp(22, 256) as usize;
    let bit_count =
        read_setting_long(native_context, "session.sid_bits_per_character").clamp(4, 6) as u32;
    let mut random_bytes = vec![0u8; id_length];
    getrandom::getrandom(&mut random_bytes).ok()?;
    let character_mask = (1u32 << bit_count) - 1;
    let mut id_bytes = Vec::with_capacity(id_length);
    let mut bit_buffer: u32 = 0;
    let mut buffered_count: u32 = 0;
    let mut random_iter = random_bytes.iter();
    while id_bytes.len() < id_length {
        if buffered_count < bit_count {
            let Some(random_byte) = random_iter.next() else {
                break;
            };
            bit_buffer |= u32::from(*random_byte) << buffered_count;
            buffered_count += 8;
        }
        id_bytes.push(ID_CHARACTER_TABLE[(bit_buffer & character_mask) as usize]);
        bit_buffer >>= bit_count;
        buffered_count -= bit_count;
    }
    Some(PhpString::from(id_bytes))
}

/// The session's `$_SESSION` cell, when it holds an array
/// (`IF_SESSION_VARS()`).
pub(crate) fn find_session_array_cell(
    native_context: &mut dyn NativeContext,
) -> Option<nphp_ext_api::PhpReference> {
    let session_cell = get_session_state(native_context).session_cell.clone()?;
    matches!(session_cell.get_value(), PhpValue::Array(_)).then_some(session_cell)
}

/// Empties `$_SESSION` (`zend_hash_clean()`).
pub(crate) fn clear_session_array(native_context: &mut dyn NativeContext) {
    if let Some(session_cell) = find_session_array_cell(native_context) {
        session_cell.set_value(PhpValue::Array(PhpArray::create_empty()));
    }
}

/// `php_session_track_init()`: a new empty `$_SESSION`.
fn initialize_session_array(native_context: &mut dyn NativeContext) {
    let session_cell = native_context
        .find_global_reference(b"_SESSION")
        .unwrap_or_else(|| nphp_ext_api::PhpReference::create_reference(PhpValue::Null));
    session_cell.set_value(PhpValue::Array(PhpArray::create_empty()));
    get_session_state(native_context).session_cell = Some(session_cell);
}

/// `php_session_encode()`: `None` (warning when there is no session
/// array) when nothing is written.
pub(crate) fn encode_session(native_context: &mut dyn NativeContext) -> Option<PhpString> {
    let Some(session_cell) = find_session_array_cell(native_context) else {
        report_session_warning(native_context, "Cannot encode non-existent session");
        return None;
    };
    let serializer_kind = find_current_serializer(native_context)?;
    match encode_session_data(native_context, serializer_kind, &session_cell) {
        Ok(encoded_data) => encoded_data,
        Err(native_error) => {
            crate::session_state::keep_session_error(native_context, native_error);
            None
        }
    }
}

/// `php_session_decode()`: on malformed data the session is destroyed.
pub(crate) fn decode_session(native_context: &mut dyn NativeContext, session_data: &[u8]) -> bool {
    let Some(serializer_kind) = find_current_serializer(native_context) else {
        return false;
    };
    let session_cell = match get_session_state(native_context).session_cell.clone() {
        Some(session_cell) => session_cell,
        None => {
            initialize_session_array(native_context);
            match get_session_state(native_context).session_cell.clone() {
                Some(session_cell) => session_cell,
                None => return false,
            }
        }
    };
    let decode_result =
        decode_session_data(native_context, serializer_kind, session_data, &session_cell);
    let is_decoded = match decode_result {
        Ok(is_decoded) => is_decoded,
        Err(native_error) => {
            crate::session_state::keep_session_error(native_context, native_error);
            false
        }
    };
    if !is_decoded {
        destroy_session(native_context);
        initialize_session_array(native_context);
        report_session_warning(
            native_context,
            "Failed to decode session object. Session has been destroyed",
        );
    }
    is_decoded
}

/// `php_session_gc()`: deletes old sessions, always when `is_immediate`,
/// else with `session.gc_probability`/`session.gc_divisor`. The number
/// deleted, -1 when none ran.
pub(crate) fn collect_session_garbage(
    native_context: &mut dyn NativeContext,
    is_immediate: bool,
) -> i64 {
    if !is_module_open(native_context) {
        return -1;
    }
    let mut should_collect = is_immediate;
    let gc_probability = read_setting_quantity(native_context, "session.gc_probability");
    if !should_collect && gc_probability > 0 {
        let gc_divisor = read_setting_quantity(native_context, "session.gc_divisor").max(1);
        let mut random_bytes = [0u8; 8];
        let _ = getrandom::getrandom(&mut random_bytes);
        let random_value = (u64::from_le_bytes(random_bytes) % gc_divisor as u64) as i64;
        should_collect = random_value < gc_probability;
    }
    if !should_collect {
        return -1;
    }
    let Some(save_module) = find_current_module(native_context) else {
        return -1;
    };
    let max_lifetime = read_setting_quantity(native_context, "session.gc_maxlifetime");
    collect_save_module_garbage(native_context, save_module, max_lifetime)
}

/// `php_session_abort()`: closes the handler without writing.
pub(crate) fn abort_session(native_context: &mut dyn NativeContext) -> bool {
    if read_session_status() != SessionStatus::Active {
        return false;
    }
    if is_module_open(native_context)
        && let Some(save_module) = find_current_module(native_context)
    {
        close_save_module(native_context, save_module);
    }
    set_session_status(SessionStatus::NoSession);
    true
}

/// `php_rshutdown_session_globals()`.
fn shut_down_session_globals(native_context: &mut dyn NativeContext) {
    get_session_state(native_context).session_cell = None;
    if is_module_open(native_context)
        && let Some(save_module) = find_current_module(native_context)
    {
        close_save_module(native_context, save_module);
    }
    let session_state = get_session_state(native_context);
    session_state.session_id = None;
    session_state.saved_session_data = None;
    session_state.user_class_name = None;
    update_session_global(|session_global| {
        session_global.started_position = None;
        session_global.session_status = SessionStatus::NoSession;
    });
}

/// `php_rinit_session_globals()`.
fn reset_session_globals(native_context: &mut dyn NativeContext) {
    let session_state = get_session_state(native_context);
    session_state.session_id = None;
    session_state.is_in_save_handler = false;
    session_state.files_data = None;
    session_state.is_user_open = false;
    session_state.should_define_sid = true;
    session_state.saved_session_data = None;
    session_state.session_cell = None;
    update_session_global(|session_global| {
        session_global.session_status = SessionStatus::NoSession;
        session_global.is_handler_setting = false;
        session_global.started_position = None;
    });
}

/// `php_session_destroy()`.
pub(crate) fn destroy_session(native_context: &mut dyn NativeContext) -> bool {
    if read_session_status() != SessionStatus::Active {
        report_session_warning(native_context, "Trying to destroy uninitialized session");
        return false;
    }
    let mut is_destroyed = true;
    if let Some(session_id) = get_session_state(native_context).session_id.clone()
        && let Some(save_module) = find_current_module(native_context)
        && !destroy_save_module(native_context, save_module, &session_id)
    {
        is_destroyed = false;
        if !has_pending_exception(native_context) {
            report_session_warning(native_context, "Session object destruction failed");
        }
    }
    shut_down_session_globals(native_context);
    reset_session_globals(native_context);
    is_destroyed
}

/// `php_url_encode()` for the cookie's id.
fn encode_url_bytes(value_bytes: &[u8]) -> String {
    let mut encoded_text = String::with_capacity(value_bytes.len());
    for value_byte in value_bytes {
        match value_byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => {
                encoded_text.push(*value_byte as char)
            }
            b' ' => encoded_text.push('+'),
            _ => encoded_text.push_str(&format!("%{value_byte:02X}")),
        }
    }
    encoded_text
}

/// `D, d M Y H:i:s \G\M\T` in UTC.
fn format_http_date(unix_time: i64) -> String {
    const DAY_NAME_ITEMS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTH_NAME_ITEMS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let day_count = unix_time.div_euclid(86_400);
    let day_seconds = unix_time.rem_euclid(86_400);
    // Days to civil date (Howard Hinnant's algorithm).
    let shifted_days = day_count + 719_468;
    let era_number = shifted_days.div_euclid(146_097);
    let era_day = shifted_days.rem_euclid(146_097);
    let era_year = (era_day - era_day / 1460 + era_day / 36_524 - era_day / 146_096) / 365;
    let year_day = era_day - (365 * era_year + era_year / 4 - era_year / 100);
    let month_index = (5 * year_day + 2) / 153;
    let month_day = year_day - (153 * month_index + 2) / 5 + 1;
    let civil_month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let civil_year = era_year + era_number * 400 + i64::from(civil_month <= 2);
    let week_day = (day_count + 4).rem_euclid(7);
    format!(
        "{}, {:02} {} {} {:02}:{:02}:{:02} GMT",
        DAY_NAME_ITEMS[week_day as usize],
        month_day,
        MONTH_NAME_ITEMS[(civil_month - 1) as usize],
        civil_year,
        day_seconds / 3600,
        day_seconds / 60 % 60,
        day_seconds % 60
    )
}

fn read_now_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed_time| elapsed_time.as_secs() as i64)
}

/// `sapi_add_header()`: a response header (the command line keeps none).
/// `prefix_bytes` removes the headers that start with it first.
fn add_response_header(
    native_context: &mut dyn NativeContext,
    header_text: String,
    should_replace: bool,
    removed_prefix: Option<&[u8]>,
) -> bool {
    let sapi_state = native_context
        .get_extension_state()
        .get_state::<SapiState>()
        .clone();
    if let Some(removed_prefix) = removed_prefix {
        sapi_state
            .sapi_response
            .borrow_mut()
            .header_items
            .retain(|existing_header| {
                !(existing_header.len() >= removed_prefix.len()
                    && existing_header[..removed_prefix.len()].eq_ignore_ascii_case(removed_prefix))
            });
    }
    // `sapi_header_op()`: trailing spaces go; a line break or a NUL byte
    // is refused (with `zend_error()`, no function name).
    let header_bytes = header_text
        .trim_end_matches(|header_char: char| header_char.is_ascii_whitespace())
        .as_bytes()
        .to_vec();
    if header_bytes
        .iter()
        .any(|header_byte| matches!(header_byte, b'\r' | b'\n'))
    {
        native_context.report_diagnostic(
            DiagnosticLevel::Warning,
            "Header may not contain more than a single header, new line detected".to_string(),
        );
        return false;
    }
    if header_bytes.contains(&0) {
        native_context.report_diagnostic(
            DiagnosticLevel::Warning,
            "Header may not contain NUL bytes".to_string(),
        );
        return false;
    }
    if sapi_state.sapi_request.is_command_line() {
        return true;
    }
    let mut sapi_response = sapi_state.sapi_response.borrow_mut();
    if should_replace
        && let Some(colon_index) = header_bytes
            .iter()
            .position(|header_byte| *header_byte == b':')
    {
        let header_name = header_bytes[..=colon_index].to_vec();
        sapi_response.header_items.retain(|existing_header| {
            !(existing_header.len() >= header_name.len()
                && existing_header[..header_name.len()].eq_ignore_ascii_case(&header_name))
        });
    }
    sapi_response.header_items.push(header_bytes);
    true
}

/// `php_session_send_cookie()`.
fn send_session_cookie(native_context: &mut dyn NativeContext) -> bool {
    if are_headers_sent(native_context) {
        report_headers_sent(
            native_context,
            DiagnosticLevel::Warning,
            "Session cookie cannot be sent after headers have already been sent",
        );
        return false;
    }
    let is_secure = read_setting_flag(native_context, "session.cookie_secure");
    let is_partitioned = read_setting_flag(native_context, "session.cookie_partitioned");
    if is_partitioned && !is_secure {
        report_session_warning(
            native_context,
            "Partitioned session cookie cannot be used without also configuring it as secure",
        );
        return false;
    }
    let session_name = read_setting_text(native_context, "session.name").convert_to_lossy_text();
    let session_id = get_session_state(native_context)
        .session_id
        .clone()
        .unwrap_or_else(PhpString::create_empty);
    let mut cookie_text = format!(
        "Set-Cookie: {session_name}={}",
        encode_url_bytes(session_id.get_byte_slice())
    );
    let cookie_lifetime = read_setting_quantity(native_context, "session.cookie_lifetime");
    if cookie_lifetime > 0 {
        let expire_time = read_now_seconds().saturating_add(cookie_lifetime);
        if expire_time > 0 {
            cookie_text.push_str(&format!(
                "; expires={}; Max-Age={cookie_lifetime}",
                format_http_date(expire_time)
            ));
        }
    }
    for (setting_name, attribute_label) in [
        ("session.cookie_path", "; path="),
        ("session.cookie_domain", "; domain="),
    ] {
        let attribute_value = read_setting_text(native_context, setting_name);
        if !attribute_value.is_empty() {
            cookie_text.push_str(attribute_label);
            cookie_text.push_str(&attribute_value.convert_to_lossy_text());
        }
    }
    if is_secure {
        cookie_text.push_str("; secure");
    }
    if is_partitioned {
        cookie_text.push_str("; Partitioned");
    }
    if read_setting_flag(native_context, "session.cookie_httponly") {
        cookie_text.push_str("; HttpOnly");
    }
    let same_site = read_setting_text(native_context, "session.cookie_samesite");
    if !same_site.is_empty() {
        cookie_text.push_str("; SameSite=");
        cookie_text.push_str(&same_site.convert_to_lossy_text());
    }
    let removed_prefix = format!("Set-Cookie: {session_name}=");
    add_response_header(
        native_context,
        cookie_text,
        false,
        Some(removed_prefix.as_bytes()),
    )
}

/// `php_session_reset_id()`: sends the cookie and sets `SID`.
pub(crate) fn reset_session_id(native_context: &mut dyn NativeContext) -> bool {
    let Some(session_id) = get_session_state(native_context).session_id.clone() else {
        report_session_warning(
            native_context,
            "Cannot set session ID - session ID is not initialized",
        );
        return false;
    };
    if read_setting_flag(native_context, "session.use_cookies")
        && get_session_state(native_context).should_send_cookie
    {
        if !send_session_cookie(native_context) {
            return false;
        }
        get_session_state(native_context).should_send_cookie = false;
    }
    let sid_value = if get_session_state(native_context).should_define_sid {
        let mut sid_bytes = read_setting_text(native_context, "session.name")
            .get_byte_slice()
            .to_vec();
        sid_bytes.push(b'=');
        sid_bytes.extend_from_slice(session_id.get_byte_slice());
        PhpString::from(sid_bytes)
    } else {
        PhpString::create_empty()
    };
    native_context.define_constant(
        "SID",
        PhpValue::String(sid_value),
        Some(("8.4", "as GET/POST sessions were deprecated")),
    );
    true
}

/// `php_session_initialize()`: opens the handler, settles the id, reads
/// and decodes the data.
pub(crate) fn initialize_session(native_context: &mut dyn NativeContext) -> bool {
    set_session_status(SessionStatus::Active);
    let Some(save_module) = find_current_module(native_context) else {
        set_session_status(SessionStatus::Disabled);
        report_session_warning(
            native_context,
            "No storage module chosen - failed to initialize session",
        );
        return false;
    };
    let module_label = save_module.get_module_name();
    let save_path = read_setting_text(native_context, "session.save_path");
    let session_name = read_setting_text(native_context, "session.name");
    if !open_save_module(
        native_context,
        save_module,
        save_path.get_byte_slice(),
        session_name.get_byte_slice(),
    ) {
        abort_session(native_context);
        if !has_pending_exception(native_context) {
            report_session_warning(
                native_context,
                &format!(
                    "Failed to initialize storage module: {module_label} (path: {})",
                    save_path.convert_to_lossy_text()
                ),
            );
        }
        return false;
    }
    let current_id = get_session_state(native_context).session_id.clone();
    let needs_new_id = match &current_id {
        None => true,
        Some(current_id) => {
            current_id
                .get_byte_slice()
                .first()
                .is_none_or(|first_byte| *first_byte == 0)
                || (read_setting_flag(native_context, "session.use_strict_mode")
                    && !validate_save_module_sid(native_context, save_module, current_id))
        }
    };
    if needs_new_id {
        get_session_state(native_context).session_id = None;
        let Some(new_id) = create_save_module_sid(native_context, save_module) else {
            abort_session(native_context);
            throw_session_error(
                native_context,
                format!(
                    "Failed to create session ID: {module_label} (path: {})",
                    save_path.convert_to_lossy_text()
                ),
            );
            return false;
        };
        get_session_state(native_context).session_id = Some(new_id);
        if read_setting_flag(native_context, "session.use_cookies") {
            get_session_state(native_context).should_send_cookie = true;
        }
    }
    if !reset_session_id(native_context) {
        abort_session(native_context);
        return false;
    }
    initialize_session_array(native_context);
    let session_id = get_session_state(native_context)
        .session_id
        .clone()
        .unwrap_or_else(PhpString::create_empty);
    let Some(session_data) = read_save_module(native_context, save_module, &session_id) else {
        abort_session(native_context);
        if !has_pending_exception(native_context) {
            report_session_warning(
                native_context,
                &format!(
                    "Failed to read session data: {module_label} (path: {})",
                    save_path.convert_to_lossy_text()
                ),
            );
        }
        return false;
    };
    collect_session_garbage(native_context, false);
    let is_lazy_write = read_setting_flag(native_context, "session.lazy_write");
    get_session_state(native_context).saved_session_data =
        is_lazy_write.then(|| session_data.clone());
    decode_session(native_context, session_data.get_byte_slice());
    let started_position = native_context
        .get_executing_file()
        .map(|started_path| (started_path, native_context.get_executing_line()));
    update_session_global(|session_global| session_global.started_position = started_position);
    true
}

/// `php_session_cache_limiter()`: the cache headers; -2 when the headers
/// were sent (the session is aborted).
fn send_cache_limiter(native_context: &mut dyn NativeContext) -> i32 {
    let cache_limiter = read_setting_text(native_context, "session.cache_limiter");
    if cache_limiter.is_empty() {
        return 0;
    }
    if read_session_status() != SessionStatus::Active {
        return -1;
    }
    if are_headers_sent(native_context) {
        abort_session(native_context);
        report_headers_sent(
            native_context,
            DiagnosticLevel::Warning,
            "Session cache limiter cannot be sent after headers have already been sent",
        );
        return -2;
    }
    let cache_expire = read_setting_quantity(native_context, "session.cache_expire");
    let max_age = cache_expire.wrapping_mul(60);
    let limiter_bytes = cache_limiter.get_byte_slice().to_ascii_lowercase();
    let header_items: Vec<String> = match limiter_bytes.as_slice() {
        b"public" => {
            let mut header_items = vec![
                format!(
                    "Expires: {}",
                    format_http_date(read_now_seconds().wrapping_add(max_age))
                ),
                format!("Cache-Control: public, max-age={max_age}"),
            ];
            header_items.extend(find_last_modified_header(native_context));
            header_items
        }
        b"private" | b"private_no_expire" => {
            let mut header_items = Vec::new();
            if limiter_bytes == b"private" {
                header_items.push("Expires: Thu, 19 Nov 1981 08:52:00 GMT".to_string());
            }
            header_items.push(format!("Cache-Control: private, max-age={max_age}"));
            header_items.extend(find_last_modified_header(native_context));
            header_items
        }
        b"nocache" => vec![
            "Expires: Thu, 19 Nov 1981 08:52:00 GMT".to_string(),
            "Cache-Control: no-store, no-cache, must-revalidate".to_string(),
            "Pragma: no-cache".to_string(),
        ],
        _ => return -1,
    };
    for header_text in header_items {
        let _ = add_response_header(native_context, header_text, true, None);
    }
    0
}

/// `Last-Modified:` of the script (php-src's `last_modified()`).
fn find_last_modified_header(native_context: &mut dyn NativeContext) -> Option<String> {
    let sapi_state = native_context
        .get_extension_state()
        .get_state::<SapiState>()
        .clone();
    let (_, script_path) = sapi_state
        .sapi_request
        .server_variable_items
        .iter()
        .find(|(variable_name, _)| variable_name == b"SCRIPT_FILENAME")?;
    use std::os::unix::ffi::OsStrExt;
    let file_metadata = native_context
        .get_file_access()
        .read_file_metadata(
            std::path::Path::new(std::ffi::OsStr::from_bytes(script_path)),
            true,
        )
        .ok()?;
    Some(format!(
        "Last-Modified: {}",
        format_http_date(file_metadata.modify_time)
    ))
}

/// Takes the id from `$_COOKIE`, `$_GET` or `$_POST`
/// (`proposed_session_id_to_session_id()`): `None` when the variable
/// isn't there.
fn find_proposed_id(
    native_context: &mut dyn NativeContext,
    global_name: &[u8],
    session_name: &PhpString,
) -> Option<PhpValue> {
    let PhpValue::Array(global_array) = native_context.read_global_variable(global_name)? else {
        return None;
    };
    global_array
        .get_value(&ArrayKey::String(session_name.clone()))
        .map(PhpValue::resolve_reference)
}

/// Adopts a proposed id: a string is the id, anything else asks for a
/// new one and a cookie.
fn adopt_proposed_id(native_context: &mut dyn NativeContext, proposed_value: PhpValue) {
    let session_state = get_session_state(native_context);
    match proposed_value {
        PhpValue::String(proposed_id) => {
            session_state.session_id = Some(proposed_id);
            session_state.should_send_cookie = false;
        }
        _ => {
            session_state.session_id = None;
            session_state.should_send_cookie = true;
        }
    }
}

/// `php_session_start()`.
pub(crate) fn start_session(native_context: &mut dyn NativeContext) -> bool {
    match find_effective_status(native_context) {
        SessionStatus::Active => {
            report_already_started(
                native_context,
                DiagnosticLevel::Notice,
                "Ignoring session_start() because a session has already been started",
            );
            return false;
        }
        SessionStatus::Disabled => {
            if find_current_module(native_context).is_none() {
                let handler_name = read_setting_text(native_context, "session.save_handler");
                report_session_warning(
                    native_context,
                    &format!(
                        "Cannot find session save handler \"{}\" - session startup failed",
                        handler_name.convert_to_lossy_text()
                    ),
                );
                return false;
            }
            if find_current_serializer(native_context).is_none() {
                let serializer_name =
                    read_setting_text(native_context, "session.serialize_handler");
                report_session_warning(
                    native_context,
                    &format!(
                        "Cannot find session serialization handler \"{}\" - session startup failed",
                        serializer_name.convert_to_lossy_text()
                    ),
                );
                return false;
            }
            set_session_status(SessionStatus::NoSession);
        }
        SessionStatus::NoSession => {}
    }
    let use_cookies = read_setting_flag(native_context, "session.use_cookies");
    let use_only_cookies = read_setting_flag(native_context, "session.use_only_cookies");
    {
        let session_state = get_session_state(native_context);
        session_state.should_define_sid = !use_only_cookies;
        session_state.should_send_cookie = use_cookies || use_only_cookies;
    }
    let session_name = read_setting_text(native_context, "session.name");
    if get_session_state(native_context).session_id.is_none() {
        if use_cookies
            && let Some(proposed_value) =
                find_proposed_id(native_context, b"_COOKIE", &session_name)
        {
            adopt_proposed_id(native_context, proposed_value);
            let session_state = get_session_state(native_context);
            session_state.should_send_cookie = false;
            session_state.should_define_sid = false;
        }
        if !use_only_cookies {
            for global_name in [&b"_GET"[..], b"_POST"] {
                if get_session_state(native_context).session_id.is_none()
                    && let Some(proposed_value) =
                        find_proposed_id(native_context, global_name, &session_name)
                {
                    adopt_proposed_id(native_context, proposed_value);
                }
            }
            if is_external_referer(native_context) {
                get_session_state(native_context).session_id = None;
            }
        }
    }
    // An id that could break out of HTML is dropped.
    let session_state = get_session_state(native_context);
    if let Some(session_id) = &session_state.session_id {
        let id_bytes = session_id.get_byte_slice();
        let id_bytes = &id_bytes[..id_bytes
            .iter()
            .position(|id_byte| *id_byte == 0)
            .unwrap_or(id_bytes.len())];
        if id_bytes
            .iter()
            .any(|id_byte| b"\r\n\t <>'\"\\".contains(id_byte))
        {
            session_state.session_id = None;
        }
    }
    if !initialize_session(native_context) || send_cache_limiter(native_context) == -2 {
        set_session_status(SessionStatus::NoSession);
        get_session_state(native_context).session_id = None;
        return false;
    }
    true
}

/// `should_invalidate_session_for_external_referer()`.
fn is_external_referer(native_context: &mut dyn NativeContext) -> bool {
    let referer_check = read_setting_text(native_context, "session.referer_check");
    if get_session_state(native_context).session_id.is_none() || referer_check.is_empty() {
        return false;
    }
    let Some(PhpValue::Array(server_array)) = native_context.read_global_variable(b"_SERVER")
    else {
        return false;
    };
    let Some(PhpValue::String(referer_text)) = server_array
        .get_value(&ArrayKey::String(PhpString::from("HTTP_REFERER")))
        .map(PhpValue::resolve_reference)
    else {
        return false;
    };
    if referer_text.is_empty() {
        return false;
    }
    let check_bytes = referer_check.get_byte_slice();
    !referer_text
        .get_byte_slice()
        .windows(check_bytes.len())
        .any(|window_bytes| window_bytes == check_bytes)
}

/// `php_session_save_current_state()`: writes (when `should_write`) and
/// closes.
fn save_current_state(native_context: &mut dyn NativeContext, should_write: bool) {
    let save_module = find_current_module(native_context);
    if should_write
        && find_session_array_cell(native_context).is_some()
        && let Some(save_module) = save_module
    {
        let handler_class = get_session_state(native_context).user_class_name.clone();
        let mut handler_function = "write";
        let mut is_written = false;
        if is_module_open(native_context) {
            let session_id = get_session_state(native_context)
                .session_id
                .clone()
                .unwrap_or_else(PhpString::create_empty);
            match encode_session(native_context) {
                Some(encoded_data) => {
                    let saved_data = get_session_state(native_context).saved_session_data.clone();
                    if read_setting_flag(native_context, "session.lazy_write")
                        && saved_data.as_ref() == Some(&encoded_data)
                    {
                        is_written = update_save_module_timestamp(
                            native_context,
                            save_module,
                            &session_id,
                            &encoded_data,
                        );
                        handler_function = if handler_class.is_some() {
                            "updateTimestamp"
                        } else {
                            "update_timestamp"
                        };
                    } else {
                        is_written = write_save_module(
                            native_context,
                            save_module,
                            &session_id,
                            &encoded_data,
                        );
                    }
                }
                None => {
                    is_written = write_save_module(
                        native_context,
                        save_module,
                        &session_id,
                        &PhpString::create_empty(),
                    );
                }
            }
        }
        if !is_written && !has_pending_exception(native_context) {
            let save_path = read_save_path_text(native_context);
            let warning_text = if !get_session_state(native_context).is_user_implemented {
                format!(
                    "Failed to write session data ({}). Please verify that the current setting of session.save_path is correct ({save_path})",
                    save_module.get_module_name()
                )
            } else if let Some(handler_class) = handler_class {
                format!(
                    "Failed to write session data using user defined save handler. (session.save_path: {save_path}, handler: {handler_class}::{handler_function})"
                )
            } else {
                format!(
                    "Failed to write session data using user defined save handler. (session.save_path: {save_path}, handler: {handler_function})"
                )
            };
            report_session_warning(native_context, &warning_text);
        }
    }
    if is_module_open(native_context)
        && let Some(save_module) = save_module
    {
        close_save_module(native_context, save_module);
    }
}

/// `php_session_flush()`: writes (when `should_write`) and ends the
/// session; false when none is active.
pub(crate) fn flush_session(native_context: &mut dyn NativeContext, should_write: bool) -> bool {
    if read_session_status() != SessionStatus::Active {
        return false;
    }
    save_current_state(native_context, should_write);
    set_session_status(SessionStatus::NoSession);
    true
}

/// The request's end (php-src's `PHP_RSHUTDOWN_FUNCTION(session)`): the
/// active session is written and closed, the user handlers are freed.
pub(crate) fn run_session_shutdown(native_context: &mut dyn NativeContext) -> NativeResult {
    let session_state = native_context
        .get_extension_state()
        .get_state::<crate::session_state::SessionState>();
    session_state.has_thrown = false;
    if read_session_status() == SessionStatus::Active {
        flush_session(native_context, true);
    }
    shut_down_session_globals(native_context);
    let session_state = native_context
        .get_extension_state()
        .get_state::<crate::session_state::SessionState>();
    session_state.user_handler = Default::default();
    session_state.files_data = None;
    let default_module = read_session_global().default_module;
    update_session_global(|session_global| {
        *session_global = Default::default();
        // `PS(default_mod)` lives as long as the process.
        session_global.default_module = default_module;
    });
    Ok(PhpValue::Null)
}
