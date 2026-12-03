//! PHP's `session` extension, from php-src's `ext/session`: for now its
//! interfaces (`SessionHandlerInterface`, ...), the `SessionHandler` class,
//! its constants and `session_status()`.
//!
//! Frameworks keep sessions themselves through these interfaces (Laravel's
//! session handlers implement `SessionHandlerInterface`), so they boot.
//! PHP's own sessions (`session_start()` and the other functions) are not
//! there yet: a function without a handler isn't declared.

use nphp_ext_api::{ExtensionModule, NativeContext, NativeHandler, NativeResult, PhpValue};

/// The `session` extension.
pub static SESSION_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "session",
    extension_version: "8.5.13",
    stub_source: include_str!("session.stub.php"),
    function_items: SESSION_FUNCTION_ITEMS,
    method_items: &[],
    class_items: &[],
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
};

const SESSION_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[("session_status", run_session_status)];

/// `PHP_SESSION_NONE`: sessions are on, and none is started.
const SESSION_STATUS_NONE: i64 = 1;

/// `session_status(): int`: no session is ever started yet.
fn run_session_status(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(SESSION_STATUS_NONE))
}
