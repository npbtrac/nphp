//! PHP's `session` extension, from php-src's `ext/session`: the session
//! functions (`session_start()`, ...), `$_SESSION`, the `session.*` INI
//! settings, the `files` save handler, user save handlers
//! (`session_set_save_handler()`), the `php`, `php_binary` and
//! `php_serialize` serializers, and the `SessionHandler` class.
//!
//! The active session is written and closed when the request ends, as
//! php-src's `RSHUTDOWN` does: the extension registers that step the
//! first time it is used.

mod files_module;
mod save_module;
mod session_core;
mod session_function;
mod session_handler_class;
mod session_ini;
mod session_serializer;
mod session_state;

use nphp_ext_api::{ExtensionModule, NativeHandler};

use session_function::{
    run_session_abort, run_session_cache_expire, run_session_cache_limiter, run_session_create_id,
    run_session_decode, run_session_destroy, run_session_encode, run_session_gc,
    run_session_get_cookie_params, run_session_id, run_session_module_name, run_session_name,
    run_session_regenerate_id, run_session_register_shutdown, run_session_reset,
    run_session_save_path, run_session_set_cookie_params, run_session_set_save_handler,
    run_session_start, run_session_status, run_session_unset, run_session_write_close,
};
use session_handler_class::{
    run_handler_close, run_handler_create_sid, run_handler_destroy, run_handler_gc,
    run_handler_open, run_handler_read, run_handler_write,
};

/// The `session` extension.
pub static SESSION_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "session",
    extension_version: "8.5.13",
    stub_source: include_str!("session.stub.php"),
    function_items: SESSION_FUNCTION_ITEMS,
    method_items: SESSION_METHOD_ITEMS,
    class_items: &[],
    constant_items: None,
    ini_items: session_ini::SESSION_INI_ITEMS,
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

const SESSION_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("session_name", run_session_name),
    ("session_module_name", run_session_module_name),
    ("session_save_path", run_session_save_path),
    ("session_id", run_session_id),
    ("session_create_id", run_session_create_id),
    ("session_regenerate_id", run_session_regenerate_id),
    ("session_decode", run_session_decode),
    ("session_encode", run_session_encode),
    ("session_destroy", run_session_destroy),
    ("session_unset", run_session_unset),
    ("session_gc", run_session_gc),
    ("session_get_cookie_params", run_session_get_cookie_params),
    ("session_write_close", run_session_write_close),
    ("session_abort", run_session_abort),
    ("session_reset", run_session_reset),
    ("session_status", run_session_status),
    ("session_register_shutdown", run_session_register_shutdown),
    ("session_commit", run_session_write_close),
    ("session_set_save_handler", run_session_set_save_handler),
    ("session_cache_limiter", run_session_cache_limiter),
    ("session_cache_expire", run_session_cache_expire),
    ("session_set_cookie_params", run_session_set_cookie_params),
    ("session_start", run_session_start),
];

const SESSION_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("SessionHandler", "open", run_handler_open),
    ("SessionHandler", "close", run_handler_close),
    ("SessionHandler", "read", run_handler_read),
    ("SessionHandler", "write", run_handler_write),
    ("SessionHandler", "destroy", run_handler_destroy),
    ("SessionHandler", "gc", run_handler_gc),
    ("SessionHandler", "create_sid", run_handler_create_sid),
];
