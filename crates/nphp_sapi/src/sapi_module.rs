//! The functions each server API adds (php-src's `additional_functions`
//! and SAPI modules): php-fpm's `fastcgi_finish_request()` and
//! `fpm_get_status()`, php-cgi's `apache_child_terminate()`, and
//! `apache_request_headers()`, `getallheaders()` and
//! `apache_response_headers()`.

use std::rc::Rc;

use nphp_ext_api::sapi_request::{SapiConnection, SapiState};
use nphp_ext_api::{
    ArrayKey, ExtensionModule, NativeContext, NativeHandler, NativeResult, PhpArray, PhpString,
    PhpValue,
};

/// php-fpm's `cgi-fcgi` module.
pub static FPM_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "cgi-fcgi",
    extension_version: "8.5.13",
    stub_source: include_str!("fpm_main.stub.php"),
    function_items: FPM_FUNCTION_ITEMS,
    method_items: &[],
    class_items: &[],
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

/// php-cgi's `cgi-fcgi` module.
pub static CGI_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "cgi-fcgi",
    extension_version: "8.5.13",
    stub_source: include_str!("cgi_main.stub.php"),
    function_items: CGI_FUNCTION_ITEMS,
    method_items: &[],
    class_items: &[],
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

/// The functions of `php -S` (and `nphp serve`).
pub static CLI_SERVER_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "cli_server",
    extension_version: "8.5.13",
    stub_source: include_str!("cli_server.stub.php"),
    function_items: CLI_SERVER_FUNCTION_ITEMS,
    method_items: &[],
    class_items: &[],
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

/// The functions of `nphp serve`: `php -S`'s, and
/// `fastcgi_finish_request()` (the response ends, the script goes on).
pub static SERVE_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "nphp_serve",
    extension_version: "8.5.13",
    stub_source: include_str!("serve.stub.php"),
    function_items: SERVE_FUNCTION_ITEMS,
    method_items: &[],
    class_items: &[],
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

/// A function only the servers' own tests use (`NPHP_FPM_TEST_HOOKS=1`):
/// `nphp_fpm_test_panic()` makes the worker's Rust code panic, to check
/// that the server and its other requests carry on.
pub static SERVER_TEST_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "nphp-fpm-test",
    extension_version: "8.5.13",
    stub_source: "<?php\nfunction nphp_fpm_test_panic(): void {}\n",
    function_items: &[("nphp_fpm_test_panic", run_test_panic)],
    method_items: &[],
    class_items: &[],
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

/// Whether the servers' test hooks are on (`NPHP_FPM_TEST_HOOKS=1`).
pub fn is_test_hook_enabled() -> bool {
    std::env::var_os("NPHP_FPM_TEST_HOOKS").is_some_and(|hook_value| hook_value == "1")
}

const FPM_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("fastcgi_finish_request", run_fastcgi_finish_request),
    ("apache_request_headers", run_apache_request_headers),
    ("getallheaders", run_apache_request_headers),
    ("fpm_get_status", run_fpm_get_status),
];

const CGI_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("apache_child_terminate", run_apache_child_terminate),
    ("apache_request_headers", run_apache_request_headers),
    ("getallheaders", run_apache_request_headers),
    ("apache_response_headers", run_apache_response_headers),
];

const CLI_SERVER_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("apache_request_headers", run_apache_request_headers),
    ("apache_response_headers", run_apache_response_headers),
    ("getallheaders", run_apache_request_headers),
];

const SERVE_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("fastcgi_finish_request", run_fastcgi_finish_request),
    ("apache_request_headers", run_apache_request_headers),
    ("apache_response_headers", run_apache_response_headers),
    ("getallheaders", run_apache_request_headers),
];

fn find_sapi_connection(native_context: &mut dyn NativeContext) -> Option<Rc<dyn SapiConnection>> {
    native_context
        .get_extension_state()
        .get_state::<SapiState>()
        .sapi_response
        .borrow()
        .sapi_connection
        .0
        .clone()
}

/// `fastcgi_finish_request(): bool`: the output buffers are flushed, the
/// response is sent and ended, and the script goes on (its output goes
/// nowhere).
fn run_fastcgi_finish_request(native_context: &mut dyn NativeContext) -> NativeResult {
    let Some(sapi_connection) = find_sapi_connection(native_context) else {
        return Ok(PhpValue::Bool(false));
    };
    native_context.end_output_buffers();
    Ok(PhpValue::Bool(sapi_connection.finish_response()))
}

/// `apache_request_headers(): array`: the request's headers.
fn run_apache_request_headers(native_context: &mut dyn NativeContext) -> NativeResult {
    let sapi_request = native_context
        .get_extension_state()
        .get_state::<SapiState>()
        .sapi_request
        .clone();
    let mut header_array = PhpArray::create_empty();
    for (header_name, header_value) in &sapi_request.request_header_items {
        header_array.set_value(
            ArrayKey::create_from_string(PhpString::from(header_name.as_slice())),
            PhpValue::String(PhpString::from(header_value.as_slice())),
        );
    }
    Ok(PhpValue::Array(header_array))
}

/// `apache_response_headers(): array`: the headers set so far, by name
/// (php-src's `add_response_header()`).
fn run_apache_response_headers(native_context: &mut dyn NativeContext) -> NativeResult {
    let header_item_list = native_context
        .get_extension_state()
        .get_state::<SapiState>()
        .sapi_response
        .borrow()
        .header_items
        .clone();
    let mut header_array = PhpArray::create_empty();
    for header_line in &header_item_list {
        let Some(colon_index) = header_line.iter().position(|line_byte| *line_byte == b':') else {
            continue;
        };
        let header_name = header_line[..colon_index].trim_ascii_end();
        if header_name.is_empty() {
            continue;
        }
        let mut value_start = colon_index + 1;
        while value_start < header_line.len() && matches!(header_line[value_start], b' ' | b'\t') {
            value_start += 1;
        }
        header_array.set_value(
            ArrayKey::create_from_string(PhpString::from(header_name)),
            PhpValue::String(PhpString::from(&header_line[value_start..])),
        );
    }
    Ok(PhpValue::Array(header_array))
}

/// `apache_child_terminate(): void`: php-cgi ends its FastCGI process after
/// the request; nphp's workers are threads with a fresh state for every
/// request, so there is nothing to end.
fn run_apache_child_terminate(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Null)
}

/// `fpm_get_status(): array|false`: the pool's scoreboard, as php-fpm's
/// `fpm_status_export_to_zval()` gives it (false when there is none).
fn run_fpm_get_status(_native_context: &mut dyn NativeContext) -> NativeResult {
    let Some(server_scoreboard) = crate::server_scoreboard::find_current_scoreboard() else {
        return Ok(PhpValue::Bool(false));
    };
    Ok(PhpValue::Array(convert_board_snapshot(
        &server_scoreboard.take_snapshot(),
    )))
}

/// The scoreboard as `fpm_get_status()`'s array.
fn convert_board_snapshot(board_snapshot: &crate::server_scoreboard::BoardSnapshot) -> PhpArray {
    fn set_entry(entry_array: &mut PhpArray, entry_name: &str, entry_value: PhpValue) {
        entry_array.set_value(
            ArrayKey::create_from_string(PhpString::from(entry_name)),
            entry_value,
        );
    }
    let make_text = |entry_text: &str| PhpValue::String(PhpString::from(entry_text));
    let make_int = |entry_number: i64| PhpValue::Int(entry_number);
    let mut status_array = PhpArray::create_empty();
    set_entry(
        &mut status_array,
        "pool",
        make_text(&board_snapshot.pool_name),
    );
    set_entry(
        &mut status_array,
        "process-manager",
        make_text(board_snapshot.process_manager),
    );
    set_entry(
        &mut status_array,
        "start-time",
        make_int(board_snapshot.start_epoch),
    );
    set_entry(
        &mut status_array,
        "start-since",
        make_int(board_snapshot.now_epoch - board_snapshot.start_epoch),
    );
    for (entry_name, entry_number) in [
        ("accepted-conn", board_snapshot.accepted_count as i64),
        ("listen-queue", i64::from(board_snapshot.listen_queue)),
        (
            "max-listen-queue",
            i64::from(board_snapshot.listen_queue_max),
        ),
        (
            "listen-queue-len",
            i64::from(board_snapshot.listen_queue_len),
        ),
        ("idle-processes", board_snapshot.idle_count as i64),
        ("active-processes", board_snapshot.active_count as i64),
        (
            "total-processes",
            (board_snapshot.idle_count + board_snapshot.active_count) as i64,
        ),
        ("max-active-processes", board_snapshot.active_max as i64),
        (
            "max-children-reached",
            board_snapshot.max_children_reached as i64,
        ),
        ("slow-requests", board_snapshot.slow_count as i64),
        ("memory-peak", board_snapshot.memory_peak as i64),
    ] {
        set_entry(&mut status_array, entry_name, make_int(entry_number));
    }
    let mut proc_array = PhpArray::create_empty();
    for proc_snapshot in &board_snapshot.proc_items {
        let request_description = &proc_snapshot.request_description;
        let or_dash = |entry_text: &str| {
            if entry_text.is_empty() {
                make_text("-")
            } else {
                make_text(entry_text)
            }
        };
        let mut entry_array = PhpArray::create_empty();
        set_entry(
            &mut entry_array,
            "pid",
            make_int(proc_snapshot.thread_number),
        );
        set_entry(
            &mut entry_array,
            "state",
            make_text(proc_snapshot.state_name),
        );
        set_entry(
            &mut entry_array,
            "start-time",
            make_int(proc_snapshot.start_epoch),
        );
        set_entry(
            &mut entry_array,
            "start-since",
            make_int(board_snapshot.now_epoch - proc_snapshot.start_epoch),
        );
        set_entry(
            &mut entry_array,
            "requests",
            make_int(proc_snapshot.request_count as i64),
        );
        set_entry(
            &mut entry_array,
            "request-duration",
            make_int(proc_snapshot.request_duration as i64),
        );
        set_entry(
            &mut entry_array,
            "request-method",
            or_dash(&request_description.request_method),
        );
        set_entry(
            &mut entry_array,
            "request-uri",
            make_text(&request_description.request_uri),
        );
        set_entry(
            &mut entry_array,
            "query-string",
            make_text(&request_description.query_string),
        );
        set_entry(
            &mut entry_array,
            "request-length",
            make_int(request_description.content_length as i64),
        );
        set_entry(
            &mut entry_array,
            "user",
            or_dash(&request_description.auth_user),
        );
        set_entry(
            &mut entry_array,
            "script",
            or_dash(&request_description.script_filename),
        );
        set_entry(
            &mut entry_array,
            "last-request-cpu",
            PhpValue::Float(proc_snapshot.cpu_percent),
        );
        set_entry(
            &mut entry_array,
            "last-request-memory",
            make_int(proc_snapshot.request_memory as i64),
        );
        let _ = proc_array.push_value(PhpValue::Array(entry_array));
    }
    set_entry(&mut status_array, "procs", PhpValue::Array(proc_array));
    status_array
}

fn run_test_panic(_native_context: &mut dyn NativeContext) -> NativeResult {
    panic!("nphp_fpm_test_panic() was called");
}
