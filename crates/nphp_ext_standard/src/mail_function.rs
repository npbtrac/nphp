//! `mail()`, ported from php-src's `ext/standard/mail.c`: the message
//! goes to the standard input of `sendmail_path` (by default
//! `/usr/sbin/sendmail -t -i`), started through `/bin/sh -c` as `popen()`
//! does, with the `To:` and `Subject:` lines, the additional headers, a
//! blank line and the body.

use std::io::Write;

use nphp_ext_api::nphp_runtime::{ArrayKey, PhpArray, PhpString, PhpValue};
use nphp_ext_api::{NativeContext, NativeContextShortcut, NativeError, NativeResult};

use crate::process_function::{escape_shell_command, open_command_pipe};

/// `mail(string $to, string $subject, string $message, array|string
/// $additional_headers = [], string $additional_params = ""): bool`
pub fn run_mail(native_context: &mut dyn NativeContext) -> NativeResult {
    let recipient_text = read_path_like_argument(native_context, 0, "to")?;
    let subject_text = read_path_like_argument(native_context, 1, "subject")?;
    let message_text = read_path_like_argument(native_context, 2, "message")?;
    let header_value = if native_context.is_argument_passed(3) {
        native_context.read_argument(3).resolve_reference()
    } else {
        PhpValue::Null
    };
    let extra_parameter = if native_context.is_argument_passed(4) {
        Some(read_path_like_argument(
            native_context,
            4,
            "additional_params",
        )?)
    } else {
        None
    };
    let header_bytes = match &header_value {
        PhpValue::String(header_string) => {
            if header_string.get_byte_slice().contains(&0) {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    4,
                    "additional_headers",
                    "must not contain any null bytes",
                ));
            }
            // php_trim(headers, NULL, 0, 2): the trailing whitespace goes.
            let header_slice = header_string.get_byte_slice();
            let kept_length = header_slice
                .iter()
                .rposition(|header_byte| !b" \t\n\r\0\x0B".contains(header_byte))
                .map_or(0, |last_index| last_index + 1);
            Some(header_slice[..kept_length].to_vec())
        }
        PhpValue::Array(header_array) => build_header_bytes(header_array)?,
        _ => None,
    };
    let recipient_bytes = clean_header_line(recipient_text.get_byte_slice());
    let subject_bytes = clean_header_line(subject_text.get_byte_slice());
    let forced_parameter = native_context
        .read_ini_value("mail.force_extra_parameters")
        .filter(|forced_parameter| !forced_parameter.is_empty());
    let extra_command = match (forced_parameter, extra_parameter) {
        (Some(forced_parameter), _) => {
            Some(escape_shell_command(forced_parameter.get_byte_slice())?)
        }
        (None, Some(extra_parameter)) => {
            Some(escape_shell_command(extra_parameter.get_byte_slice())?)
        }
        (None, None) => None,
    };
    let mail_request = MailRequest {
        recipient_bytes,
        subject_bytes,
        message_bytes: message_text.get_byte_slice().to_vec(),
        header_bytes: header_bytes.filter(|header_bytes| !header_bytes.is_empty()),
        extra_command,
    };
    Ok(PhpValue::Bool(send_mail(native_context, &mail_request)))
}

/// What `php_mail()` is given.
struct MailRequest {
    recipient_bytes: Vec<u8>,
    subject_bytes: Vec<u8>,
    message_bytes: Vec<u8>,
    header_bytes: Option<Vec<u8>>,
    extra_command: Option<Vec<u8>>,
}

/// An argument read as `Z_PARAM_PATH`: a `ValueError` when it holds a NUL
/// byte.
fn read_path_like_argument(
    native_context: &mut dyn NativeContext,
    argument_index: usize,
    parameter_name: &str,
) -> Result<PhpString, NativeError> {
    let argument_text = native_context.read_string_argument(argument_index);
    if argument_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            argument_index + 1,
            parameter_name,
            "must not contain any null bytes",
        ));
    }
    Ok(argument_text)
}

/// `$to` and `$subject` as `PHP_FUNCTION(mail)` cleans them: trailing
/// whitespace removed, and each control character made a space, except
/// in a folded line's `\r\n` and the blanks after it.
fn clean_header_line(line_bytes: &[u8]) -> Vec<u8> {
    let kept_length = line_bytes
        .iter()
        .rposition(|line_byte| !is_c_space(*line_byte))
        .map_or(0, |last_index| last_index + 1);
    let mut cleaned_bytes = line_bytes[..kept_length].to_vec();
    let read_byte = |cleaned_bytes: &[u8], byte_index: usize| {
        cleaned_bytes.get(byte_index).copied().unwrap_or(0)
    };
    let mut byte_index = 0;
    while byte_index < cleaned_bytes.len() {
        let current_byte = cleaned_bytes[byte_index];
        if current_byte < 0x20 || current_byte == 0x7f {
            // SKIP_LONG_HEADER_SEP
            if current_byte == b'\r'
                && read_byte(&cleaned_bytes, byte_index + 1) == b'\n'
                && matches!(read_byte(&cleaned_bytes, byte_index + 2), b' ' | b'\t')
            {
                byte_index += 2;
                while matches!(read_byte(&cleaned_bytes, byte_index + 1), b' ' | b'\t') {
                    byte_index += 1;
                }
                byte_index += 1;
                continue;
            }
            cleaned_bytes[byte_index] = b' ';
        }
        byte_index += 1;
    }
    cleaned_bytes
}

/// C's `isspace()` in the C locale.
fn is_c_space(line_byte: u8) -> bool {
    matches!(line_byte, b' ' | b'\t' | b'\n' | b'\x0B' | b'\x0C' | b'\r')
}

/// php-src's `php_mail_build_headers()`: the headers of an array, one
/// `Name: value` line each (several for an array of values), checked
/// against RFC 2822. `None` for an empty array.
fn build_header_bytes(header_array: &PhpArray) -> Result<Option<Vec<u8>>, NativeError> {
    const SINGLE_HEADER_ITEMS: [&str; 10] = [
        "orig-date",
        "from",
        "sender",
        "reply-to",
        "cc",
        "bcc",
        "message-id",
        "references",
        "in-reply-to",
        "subject",
    ];
    let mut header_bytes = Vec::new();
    for (array_key, header_value) in header_array.iterate_entry_items() {
        let header_name = match array_key {
            ArrayKey::Int(numeric_key) => {
                return Err(NativeError::create_type_error(format!(
                    "Header name cannot be numeric, {numeric_key} given"
                )));
            }
            ArrayKey::String(header_name) => header_name,
        };
        let header_value = header_value.resolve_reference();
        let name_text = format_c_text(header_name.get_byte_slice());
        // Compared whole (a NUL byte included), as zend_string_equals_literal_ci().
        let lowercase_name =
            String::from_utf8_lossy(header_name.get_byte_slice()).to_ascii_lowercase();
        if lowercase_name == "to" {
            return Err(NativeError::create_value_error(
                "The additional headers cannot contain the \"To\" header",
            ));
        }
        if lowercase_name == "subject" {
            return Err(NativeError::create_value_error(
                "The additional headers cannot contain the \"Subject\" header",
            ));
        }
        match &header_value {
            PhpValue::String(value_string) => {
                append_header_line(&mut header_bytes, &header_name, value_string)?;
            }
            PhpValue::Array(value_array) => {
                if SINGLE_HEADER_ITEMS.contains(&lowercase_name.as_str()) {
                    return Err(NativeError::create_type_error(format!(
                        "Header \"{lowercase_name}\" must be of type string, array given"
                    )));
                }
                for (value_key, element_value) in value_array.iterate_entry_items() {
                    if let ArrayKey::String(value_key) = value_key {
                        return Err(NativeError::create_type_error(format!(
                            "Header \"{name_text}\" must only contain numeric keys, \"{}\" found",
                            format_c_text(value_key.get_byte_slice())
                        )));
                    }
                    let PhpValue::String(element_string) = element_value.resolve_reference() else {
                        return Err(NativeError::create_type_error(format!(
                            "Header \"{name_text}\" must only contain values of type string, {} found",
                            nphp_ext_api::php_stream::describe_value_name(
                                &element_value.resolve_reference()
                            )
                        )));
                    };
                    append_header_line(&mut header_bytes, &header_name, &element_string)?;
                }
            }
            other_value => {
                return Err(NativeError::create_type_error(format!(
                    "Header \"{name_text}\" must be of type array|string, {} given",
                    nphp_ext_api::php_stream::describe_value_name(other_value)
                )));
            }
        }
    }
    if header_bytes.is_empty() {
        return Ok(None);
    }
    // The last "\r\n" goes.
    header_bytes.truncate(header_bytes.len() - 2);
    Ok(Some(header_bytes))
}

/// `php_mail_build_headers_elem()` for a string value.
fn append_header_line(
    header_bytes: &mut Vec<u8>,
    header_name: &PhpString,
    value_string: &PhpString,
) -> Result<(), NativeError> {
    let name_text = format_c_text(header_name.get_byte_slice());
    let name_slice = header_name.get_byte_slice();
    if name_slice
        .iter()
        .any(|name_byte| *name_byte < 33 || *name_byte > 126 || *name_byte == b':')
    {
        return Err(NativeError::create_value_error(format!(
            "Header name \"{name_text}\" contains invalid characters"
        )));
    }
    let value_slice = value_string.get_byte_slice();
    let error_detail = find_header_value_error(value_slice);
    if let Some(error_detail) = error_detail {
        return Err(NativeError::create_value_error(format!(
            "Header \"{name_text}\" {error_detail}"
        )));
    }
    header_bytes.extend_from_slice(name_slice);
    header_bytes.extend_from_slice(b": ");
    // smart_str_appends(): the value up to its first NUL byte.
    let value_end = value_slice
        .iter()
        .position(|value_byte| *value_byte == 0)
        .unwrap_or(value_slice.len());
    header_bytes.extend_from_slice(&value_slice[..value_end]);
    header_bytes.extend_from_slice(b"\r\n");
    Ok(())
}

/// `php_mail_build_headers_check_field_value()`: what is wrong with a
/// header's value, if anything (folding with `\r\n` or `\n` followed by a
/// blank is allowed).
fn find_header_value_error(value_slice: &[u8]) -> Option<&'static str> {
    let read_byte = |byte_index: usize| value_slice.get(byte_index).copied().unwrap_or(0);
    let mut byte_index = 0;
    while byte_index < value_slice.len() {
        match value_slice[byte_index] {
            b'\r' => {
                if read_byte(byte_index + 1) != b'\n' {
                    return Some("contains CR character that is not allowed in the header");
                }
                if value_slice.len() - byte_index >= 3
                    && matches!(read_byte(byte_index + 2), b' ' | b'\t')
                {
                    byte_index += 3;
                    continue;
                }
                return Some(
                    "contains CRLF characters that are used as a line separator and are not allowed in the header",
                );
            }
            b'\n' => {
                if value_slice.len() - byte_index >= 2
                    && matches!(read_byte(byte_index + 1), b' ' | b'\t')
                {
                    byte_index += 2;
                    continue;
                }
                return Some("contains LF character that is not allowed in the header");
            }
            0 => return Some("contains NULL character that is not allowed in the header"),
            _ => byte_index += 1,
        }
    }
    None
}

/// php-src's `php_mail()`: logs the call (`mail.log`), then runs
/// `sendmail_path` with the message on its standard input.
fn send_mail(native_context: &mut dyn NativeContext, mail_request: &MailRequest) -> bool {
    let executing_file = native_context.get_executing_file().unwrap_or_default();
    let mail_log = native_context
        .read_ini_value("mail.log")
        .filter(|mail_log| !mail_log.is_empty());
    if let Some(mail_log) = mail_log {
        write_mail_log(
            native_context,
            mail_log.get_byte_slice(),
            &executing_file,
            mail_request,
        );
    }
    let cr_lf_mode = native_context
        .read_ini_value("mail.cr_lf_mode")
        .map(|cr_lf_mode| cr_lf_mode.get_byte_slice().to_vec());
    let line_separator: &[u8] = match cr_lf_mode.as_deref() {
        Some(b"lf" | b"mixed" | b"os") => b"\n",
        _ if is_ini_enabled(native_context, "mail.mixed_lf_and_crlf") => b"\n",
        _ => b"\r\n",
    };
    let mut header_bytes = mail_request.header_bytes.clone();
    if is_ini_enabled(native_context, "mail.add_x_header") {
        let script_name = executing_file
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_string();
        let mut origin_bytes = format!(
            "X-PHP-Originating-Script: {}:{script_name}",
            find_page_owner(native_context)
        )
        .into_bytes();
        if let Some(header_bytes) = &header_bytes {
            origin_bytes.extend_from_slice(line_separator);
            origin_bytes.extend_from_slice(header_bytes);
        }
        header_bytes = Some(origin_bytes);
    }
    if let Some(header_bytes) = &header_bytes
        && has_malformed_newline(header_bytes)
    {
        native_context.report_warning("Multiple or malformed newlines found in additional_header");
        return false;
    }
    let Some(sendmail_path) = native_context.read_ini_value("sendmail_path") else {
        return false;
    };
    let mut command_bytes = sendmail_path.get_byte_slice().to_vec();
    if let Some(extra_command) = &mail_request.extra_command {
        command_bytes.push(b' ');
        command_bytes.extend_from_slice(extra_command);
    }
    native_context.flush_standard_output();
    let Ok((parent_end, child_process)) = open_command_pipe(&command_bytes, false) else {
        native_context.report_warning(&format!(
            "Could not execute mail delivery program '{}'",
            format_c_text(sendmail_path.get_byte_slice())
        ));
        return false;
    };
    let mut mail_bytes = Vec::new();
    mail_bytes.extend_from_slice(b"To: ");
    mail_bytes.extend_from_slice(&mail_request.recipient_bytes);
    mail_bytes.extend_from_slice(line_separator);
    mail_bytes.extend_from_slice(b"Subject: ");
    mail_bytes.extend_from_slice(&mail_request.subject_bytes);
    mail_bytes.extend_from_slice(line_separator);
    if let Some(header_bytes) = &header_bytes {
        mail_bytes.extend_from_slice(header_bytes);
        mail_bytes.extend_from_slice(line_separator);
    }
    mail_bytes.extend_from_slice(line_separator);
    if cr_lf_mode.as_deref() == Some(b"lf") {
        // Every "\r\n" of the body becomes "\n".
        let message_bytes = &mail_request.message_bytes;
        let mut byte_index = 0;
        while byte_index < message_bytes.len() {
            if message_bytes[byte_index] == b'\r'
                && message_bytes.get(byte_index + 1) == Some(&b'\n')
            {
                byte_index += 1;
                continue;
            }
            mail_bytes.push(message_bytes[byte_index]);
            byte_index += 1;
        }
    } else {
        mail_bytes.extend_from_slice(&mail_request.message_bytes);
    }
    mail_bytes.extend_from_slice(line_separator);
    {
        use std::os::fd::FromRawFd;
        // SAFETY: the pipe's end belongs to this call; the file closes it.
        let mut pipe_file = unsafe { std::fs::File::from_raw_fd(parent_end) };
        // A program that stops reading early ends the pipe (EPIPE): what
        // counts is its exit status, as for fprintf() to a popen() stream.
        let _ = pipe_file.write_all(&mail_bytes);
    }
    let mut wait_status: libc::c_int = 0;
    // SAFETY: the child is this call's own process.
    let wait_result = loop {
        let wait_result = unsafe { libc::waitpid(child_process, &mut wait_status, 0) };
        if wait_result >= 0
            || std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted
        {
            break wait_result;
        }
    };
    if wait_result < 0 {
        let io_error = std::io::Error::last_os_error();
        native_context.report_warning(&format!(
            "Sendmail pclose failed {} ({})",
            io_error.raw_os_error().unwrap_or(0),
            describe_os_error(io_error.raw_os_error().unwrap_or(0))
        ));
        return false;
    }
    if libc::WIFSIGNALED(wait_status) {
        let signal_number = libc::WTERMSIG(wait_status);
        // SAFETY: strsignal gives a static description.
        let signal_text = unsafe {
            std::ffi::CStr::from_ptr(libc::strsignal(signal_number))
                .to_string_lossy()
                .into_owned()
        };
        native_context.report_warning(&format!(
            "Sendmail killed by signal {signal_number} ({signal_text})"
        ));
        return false;
    }
    if !libc::WIFEXITED(wait_status) {
        native_context.report_warning("Sendmail did not exit");
        return false;
    }
    let exit_code = libc::WEXITSTATUS(wait_status);
    // EX_OK, or EX_TEMPFAIL (the message is queued).
    if exit_code != 0 && exit_code != 75 {
        native_context.report_warning(&format!(
            "Sendmail exited with non-zero exit code {exit_code}"
        ));
        return false;
    }
    true
}

/// `mail.log`: a line for the call, to syslog or appended to a file with
/// the time first.
fn write_mail_log(
    native_context: &mut dyn NativeContext,
    mail_log: &[u8],
    executing_file: &str,
    mail_request: &MailRequest,
) {
    let mut log_bytes = format!(
        "mail() on [{executing_file}:{}]: To: ",
        native_context.get_executing_line()
    )
    .into_bytes();
    log_bytes.extend_from_slice(&mail_request.recipient_bytes);
    log_bytes.extend_from_slice(b" -- Headers: ");
    if let Some(header_bytes) = &mail_request.header_bytes {
        log_bytes.extend_from_slice(header_bytes);
    }
    log_bytes.extend_from_slice(b" -- Subject: ");
    log_bytes.extend_from_slice(&mail_request.subject_bytes);
    if mail_request.header_bytes.is_some() {
        for log_byte in &mut log_bytes {
            if matches!(log_byte, b'\r' | b'\n') {
                *log_byte = b' ';
            }
        }
    }
    if mail_log == b"syslog" {
        let log_text = std::ffi::CString::new(log_bytes).unwrap_or_default();
        // SAFETY: both strings end with NUL.
        unsafe { libc::syslog(libc::LOG_NOTICE, c"%s".as_ptr(), log_text.as_ptr()) };
        return;
    }
    let elapsed_seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed_time| elapsed_time.as_secs() as i64);
    let mut line_bytes = nphp_ext_api::log_time::format_log_time(elapsed_seconds).into_bytes();
    line_bytes.extend_from_slice(&log_bytes);
    line_bytes.push(b'\n');
    use std::os::unix::ffi::OsStrExt;
    let log_path = std::path::Path::new(std::ffi::OsStr::from_bytes(mail_log));
    let file_access = native_context.get_file_access();
    match file_access.write_file_bytes(
        log_path,
        &line_bytes,
        nphp_ext_api::FileWriteMode::AppendContent,
    ) {
        Ok(()) => nphp_ext_api::php_stream::consume_stream_id(),
        Err(write_error) => {
            nphp_ext_api::php_stream::report_path_warning(
                native_context,
                mail_log,
                &nphp_ext_api::php_stream::describe_io_error(write_error.get_io_error()),
            );
        }
    }
}

/// php-src's `php_mail_detect_multiple_crlf()`: a header block may not
/// start with a blank or a colon, nor hold an empty line or a lone CR.
fn has_malformed_newline(header_bytes: &[u8]) -> bool {
    let read_byte = |byte_index: usize| header_bytes.get(byte_index).copied().unwrap_or(0);
    let Some(first_byte) = header_bytes.first() else {
        return false;
    };
    if *first_byte < 33 || *first_byte > 126 || *first_byte == b':' {
        return true;
    }
    let mut byte_index = 0;
    while byte_index < header_bytes.len() {
        match header_bytes[byte_index] {
            b'\r' => {
                let next_byte = read_byte(byte_index + 1);
                if next_byte == 0
                    || next_byte == b'\r'
                    || (next_byte == b'\n'
                        && matches!(read_byte(byte_index + 2), 0 | b'\n' | b'\r'))
                {
                    return true;
                }
                byte_index += 2;
            }
            b'\n' => {
                if matches!(read_byte(byte_index + 1), 0 | b'\r' | b'\n') {
                    return true;
                }
                byte_index += 2;
            }
            _ => byte_index += 1,
        }
    }
    false
}

/// An INI flag as `PG()` reads it ("1", "On", "yes", "true").
fn is_ini_enabled(native_context: &mut dyn NativeContext, setting_name: &str) -> bool {
    native_context
        .read_ini_value(setting_name)
        .is_some_and(|setting_value| {
            let setting_text = setting_value.convert_to_lossy_text().to_ascii_lowercase();
            matches!(setting_text.as_str(), "on" | "yes" | "true")
                || setting_text
                    .parse::<i64>()
                    .is_ok_and(|setting_number| setting_number != 0)
        })
}

/// php-src's `php_getuid()`: the owner of the main script, -1 when there
/// is none.
fn find_page_owner(native_context: &mut dyn NativeContext) -> i64 {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::MetadataExt;
    native_context
        .collect_included_files()
        .first()
        .and_then(|main_path| std::fs::metadata(std::ffi::OsStr::from_bytes(main_path)).ok())
        .map_or(-1, |main_metadata| i64::from(main_metadata.uid()))
}

/// `strerror()`.
fn describe_os_error(error_number: i32) -> String {
    let io_error = std::io::Error::from_raw_os_error(error_number);
    let error_text = io_error.to_string();
    match error_text.find(" (os error") {
        Some(suffix_start) => error_text[..suffix_start].to_string(),
        None => error_text,
    }
}

/// Bytes as C's `%s` prints them: up to the first NUL byte.
fn format_c_text(text_bytes: &[u8]) -> String {
    let text_end = text_bytes
        .iter()
        .position(|text_byte| *text_byte == 0)
        .unwrap_or(text_bytes.len());
    String::from_utf8_lossy(&text_bytes[..text_end]).into_owned()
}
