//! The session's state in one request (php-src's `php_ps_globals`, the
//! `PS()` macro).
//!
//! Most of it lives in the extensions' per-request state
//! ([`SessionState`]). The part the INI checks read (whether a session is
//! active, where it started, which save handler `SessionHandler` wraps)
//! lives in a thread-local [`SessionGlobal`]: a check gets no
//! [`NativeContext`]. The request's end (`RSHUTDOWN`) resets both.

use std::cell::RefCell;

use nphp_ext_api::{DiagnosticLevel, NativeContext, PhpReference, PhpString, PhpValue};

use crate::files_module::FilesData;

/// `PHP_SESSION_DISABLED`, `PHP_SESSION_NONE`, `PHP_SESSION_ACTIVE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SessionStatus {
    Disabled,
    #[default]
    NoSession,
    Active,
}

impl SessionStatus {
    /// The value `session_status()` returns.
    pub(crate) fn get_status_number(self) -> i64 {
        match self {
            SessionStatus::Disabled => 0,
            SessionStatus::NoSession => 1,
            SessionStatus::Active => 2,
        }
    }
}

/// A save handler module (php-src's `ps_module`): the files on disk, or
/// the user's handler (`session_set_save_handler()`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SaveModule {
    FilesModule,
    UserModule,
}

impl SaveModule {
    /// The module of a `session.save_handler` value (any case), as
    /// php-src's `_php_find_ps_module()` finds it.
    pub(crate) fn find_save_module(module_name: &[u8]) -> Option<Self> {
        if module_name.eq_ignore_ascii_case(b"files") {
            Some(SaveModule::FilesModule)
        } else if module_name.eq_ignore_ascii_case(b"user") {
            Some(SaveModule::UserModule)
        } else {
            None
        }
    }

    /// The module's name (`s_name`), as messages show it.
    pub(crate) fn get_module_name(self) -> &'static str {
        match self {
            SaveModule::FilesModule => "files",
            SaveModule::UserModule => "user",
        }
    }
}

/// The session globals the INI checks need.
#[derive(Debug, Clone, Default)]
pub(crate) struct SessionGlobal {
    pub(crate) session_status: SessionStatus,
    /// Where the active session started (`PS(session_started_filename)`
    /// and its line).
    pub(crate) started_position: Option<(String, u32)>,
    /// `PS(set_handler)`: `session_set_save_handler()` is setting
    /// `session.save_handler` to `user`, which `ini_set()` may not.
    pub(crate) is_handler_setting: bool,
    /// `PS(default_mod)`: the module before the last change of
    /// `session.save_handler`, which `SessionHandler`'s methods call.
    pub(crate) default_module: Option<SaveModule>,
}

thread_local! {
    static SESSION_GLOBAL: RefCell<SessionGlobal> = RefCell::new(SessionGlobal::default());
}

/// A copy of the session globals.
pub(crate) fn read_session_global() -> SessionGlobal {
    SESSION_GLOBAL.with(|global_cell| global_cell.borrow().clone())
}

/// Changes the session globals.
pub(crate) fn update_session_global(update_global: impl FnOnce(&mut SessionGlobal)) {
    SESSION_GLOBAL.with(|global_cell| update_global(&mut global_cell.borrow_mut()));
}

/// `PS(session_status)`.
pub(crate) fn read_session_status() -> SessionStatus {
    SESSION_GLOBAL.with(|global_cell| global_cell.borrow().session_status)
}

pub(crate) fn set_session_status(session_status: SessionStatus) {
    update_session_global(|session_global| session_global.session_status = session_status);
}

pub(crate) fn is_session_active() -> bool {
    read_session_status() == SessionStatus::Active
}

/// The user's save handler callables (`PS(mod_user_names)`).
#[derive(Default, Clone)]
pub(crate) struct UserHandlerSet {
    pub(crate) open_handler: Option<PhpValue>,
    pub(crate) close_handler: Option<PhpValue>,
    pub(crate) read_handler: Option<PhpValue>,
    pub(crate) write_handler: Option<PhpValue>,
    pub(crate) destroy_handler: Option<PhpValue>,
    pub(crate) gc_handler: Option<PhpValue>,
    pub(crate) create_sid_handler: Option<PhpValue>,
    pub(crate) validate_sid_handler: Option<PhpValue>,
    pub(crate) update_timestamp_handler: Option<PhpValue>,
}

/// The rest of the session's state in one request.
pub(crate) struct SessionState {
    /// `PS(id)`.
    pub(crate) session_id: Option<PhpString>,
    /// `PS(mod_data)` of the files module.
    pub(crate) files_data: Option<FilesData>,
    /// `PS(mod_user_implemented)`: the user handler's `open` ran and its
    /// `close` hasn't.
    pub(crate) is_user_implemented: bool,
    /// `PS(mod_user_is_open)`: `SessionHandler::open()` succeeded.
    pub(crate) is_user_open: bool,
    /// `PS(in_save_handler)`: a user handler is running.
    pub(crate) is_in_save_handler: bool,
    /// `PS(define_sid)`: `SID` gets the name and the id.
    pub(crate) should_define_sid: bool,
    /// `PS(send_cookie)`.
    pub(crate) should_send_cookie: bool,
    /// `PS(session_vars)`: the data as read, for `session.lazy_write`.
    pub(crate) saved_session_data: Option<PhpString>,
    /// `PS(http_session_vars)`: the `$_SESSION` the session reads and
    /// writes.
    pub(crate) session_cell: Option<PhpReference>,
    pub(crate) user_handler: UserHandlerSet,
    /// `PS(mod_user_class_name)`: the class of the handler object.
    pub(crate) user_class_name: Option<String>,
    /// An exception (or `exit`) is pending from a user handler or a
    /// conversion (php-src's `EG(exception)`): no further warning then.
    pub(crate) has_thrown: bool,
}

impl Default for SessionState {
    fn default() -> Self {
        Self {
            session_id: None,
            files_data: None,
            is_user_implemented: false,
            is_user_open: false,
            is_in_save_handler: false,
            should_define_sid: true,
            should_send_cookie: false,
            saved_session_data: None,
            session_cell: None,
            user_handler: UserHandlerSet::default(),
            user_class_name: None,
            has_thrown: false,
        }
    }
}

/// The session's state, with the request's end registered (it writes
/// the session and frees the handlers).
pub(crate) fn get_session_state(native_context: &mut dyn NativeContext) -> &mut SessionState {
    native_context.register_request_shutdown(crate::session_core::run_session_shutdown);
    native_context
        .get_extension_state()
        .get_state::<SessionState>()
}

/// Starts a session function or method: no exception is pending yet.
pub(crate) fn begin_session_call(native_context: &mut dyn NativeContext) {
    get_session_state(native_context).has_thrown = false;
}

/// Whether an exception is pending (`EG(exception)`).
pub(crate) fn has_pending_exception(native_context: &mut dyn NativeContext) -> bool {
    get_session_state(native_context).has_thrown
}

/// Keeps an error to throw when the function returns, and remembers it
/// is pending.
pub(crate) fn keep_session_error(
    native_context: &mut dyn NativeContext,
    native_error: nphp_ext_api::NativeError,
) {
    native_context.keep_pending_error(native_error);
    get_session_state(native_context).has_thrown = true;
}

/// Throws an `Error` when the function returns (`zend_throw_error()` in
/// code that carries on), unless an exception is already pending.
pub(crate) fn throw_session_error(native_context: &mut dyn NativeContext, error_message: String) {
    if !has_pending_exception(native_context) {
        keep_session_error(
            native_context,
            nphp_ext_api::NativeError::create_throw("Error", error_message),
        );
    }
}

/// php-src's `php_session_session_already_started_error()`: the message,
/// with where the session started.
pub(crate) fn report_already_started(
    native_context: &mut dyn NativeContext,
    diagnostic_level: DiagnosticLevel,
    message_text: &str,
) {
    let full_text = describe_already_started(message_text);
    report_session_diagnostic(native_context, diagnostic_level, &full_text);
}

/// The text of [`report_already_started`].
pub(crate) fn describe_already_started(message_text: &str) -> String {
    match read_session_global().started_position {
        Some((started_path, started_line)) => {
            format!("{message_text} (started from {started_path} on line {started_line})")
        }
        None => message_text.to_string(),
    }
}

/// php-src's `php_session_headers_already_sent_error()`: the message,
/// with where output started.
pub(crate) fn report_headers_sent(
    native_context: &mut dyn NativeContext,
    diagnostic_level: DiagnosticLevel,
    message_text: &str,
) {
    let output_start = native_context.find_output_start();
    let full_text = describe_headers_sent(message_text, output_start);
    report_session_diagnostic(native_context, diagnostic_level, &full_text);
}

/// The text of [`report_headers_sent`].
pub(crate) fn describe_headers_sent(
    message_text: &str,
    output_start: Option<(String, u32)>,
) -> String {
    match output_start {
        Some((output_path, output_line)) => {
            format!("{message_text} (sent from {output_path} on line {output_line})")
        }
        None => message_text.to_string(),
    }
}

/// php-src's `SG(headers_sent)`: output has left the output buffers.
pub(crate) fn are_headers_sent(native_context: &mut dyn NativeContext) -> bool {
    native_context.find_output_start().is_some()
}

/// A warning, notice or deprecation with the function's name in front
/// (`php_error_docref()`).
pub(crate) fn report_session_diagnostic(
    native_context: &mut dyn NativeContext,
    diagnostic_level: DiagnosticLevel,
    message_text: &str,
) {
    let function_name = native_context.get_function_name();
    // Outside of any function (the request's end), php-src names the
    // phase instead: "PHP Request Shutdown: ...".
    let full_text = if function_name.contains(' ') {
        format!("{function_name}: {message_text}")
    } else {
        format!("{function_name}(): {message_text}")
    };
    native_context.report_diagnostic(diagnostic_level, full_text);
}

pub(crate) fn report_session_warning(native_context: &mut dyn NativeContext, message_text: &str) {
    report_session_diagnostic(native_context, DiagnosticLevel::Warning, message_text);
}
