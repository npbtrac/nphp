//! Errors, shutdown functions and output buffering.
//!
//! Every warning, notice and deprecation goes through
//! [`ScriptRunner::report_runtime_error`], as PHP's `php_error_cb` does:
//! it is remembered for `error_get_last()`, handed to the
//! `set_error_handler()` callback when one wants it, and printed when
//! `error_reporting` includes it. `@` lowers `error_reporting` to the
//! fatal errors while its expression runs.
//!
//! Output goes through the `ob_start()` buffers, if any, before reaching
//! standard output; displayed errors do too. When the script ends, the
//! shutdown functions run, then the buffers are flushed.

use std::io::Write;
use std::rc::Rc;

use nphp_runtime::{ArrayKey, DiagnosticLevel, PhpArray, PhpString, PhpValue, RuntimeDiagnostic};

use super::class_registry::RuntimeClass;
use super::exception_operation::TraceEntry;
use super::{
    CallFrame, CallTarget, PendingCall, RaisedError, RunStop, ScriptRunner, TraceArgument,
};
use crate::builtin_registry::BuiltinFunction;
use crate::error_output::ErrorDisplay;
use crate::value_operation::ThrownError;

/// `E_*` levels the engine raises besides warnings, notices and
/// deprecations.
/// `E_ERROR`: a fatal error found while the code runs.
pub(super) const E_ERROR: i64 = 1;
/// `E_COMPILE_ERROR`: a fatal error found while compiling or declaring.
pub(super) const E_COMPILE_ERROR: i64 = 64;
pub(super) const E_USER_ERROR: i64 = 256;
pub(super) const E_USER_WARNING: i64 = 512;
pub(super) const E_USER_NOTICE: i64 = 1024;
pub(super) const E_USER_DEPRECATED: i64 = 16384;
/// What `@` leaves of `error_reporting`: the fatal errors.
const FATAL_ERROR_MASK: i64 = 4437;

/// `ob_start()` phases passed to an output callback.
const OUTPUT_PHASE_WRITE: i64 = 0;
const OUTPUT_HANDLER_USER: i64 = 0x0001;
const OUTPUT_HANDLER_CLEANABLE: i64 = 0x0010;
const OUTPUT_HANDLER_FLUSHABLE: i64 = 0x0020;
const OUTPUT_HANDLER_REMOVABLE: i64 = 0x0040;
const OUTPUT_HANDLER_STDFLAGS: i64 = 0x0070;
const OUTPUT_HANDLER_STARTED: i64 = 0x1000;
const OUTPUT_HANDLER_DISABLED: i64 = 0x2000;
const OUTPUT_HANDLER_PROCESSED: i64 = 0x4000;
/// php-src's `PHP_OUTPUT_HANDLER_DEFAULT_SIZE` and `_ALIGNTO_SIZE`.
const OUTPUT_DEFAULT_SIZE: usize = 0x4000;
const OUTPUT_ALIGN_SIZE: usize = 0x1000;
const OUTPUT_PHASE_START: i64 = 1;
const OUTPUT_PHASE_CLEAN: i64 = 2;
const OUTPUT_PHASE_FLUSH: i64 = 4;
const OUTPUT_PHASE_FINAL: i64 = 8;

/// One `ob_start()` buffer.
pub(super) struct OutputBuffer {
    content_bytes: Vec<u8>,
    callback_value: Option<PhpValue>,
    /// `ob_get_status()`'s `name`: "default output handler" or the
    /// callback's name.
    handler_name: String,
    /// `ob_get_status()`'s `flags`: `ob_start()`'s cleanable, flushable
    /// and removable bits, the user-handler bit, and the started,
    /// disabled and processed bits php-src sets as the callback runs.
    status_flags: i64,
    /// `ob_start()`'s `chunk_size`: the callback runs as soon as the
    /// buffer holds this many bytes (0: only when flushed).
    chunk_size: usize,
    /// `ob_get_status()`'s `buffer_size`: what php-src has allocated.
    buffer_size: usize,
}

/// An output callback that threw: the error, and the content it was
/// given, which passes on unchanged.
pub(super) struct CallbackFailure {
    raised_error: RaisedError,
    content_bytes: Vec<u8>,
}

/// A `set_error_handler()` handler and the levels it wants.
pub(super) struct ErrorHandlerEntry {
    handler_value: PhpValue,
    level_mask: i64,
}

/// The last error, for `error_get_last()`.
pub(super) struct LastError {
    error_type: i64,
    error_message: String,
    file_path: Rc<str>,
    line_number: u32,
}

/// The state behind PHP's error and output functions.
#[derive(Default)]
pub(super) struct EngineState {
    pub(super) error_reporting: i64,
    pub(super) error_display: Option<ErrorDisplay>,
    /// `error_reporting` values saved by `@` expressions that are running.
    pub(super) silence_stack: Vec<i64>,
    error_handler_items: Vec<ErrorHandlerEntry>,
    exception_handler_items: Vec<PhpValue>,
    shutdown_call_items: Vec<(PhpValue, Vec<PhpValue>)>,
    /// Shutdown functions an extension registered by name, with their
    /// place in `shutdown_call_items` (a removed one becomes null there).
    pub(super) shutdown_name_items: Vec<(String, usize)>,
    last_error: Option<LastError>,
    output_buffer_items: Vec<OutputBuffer>,
    /// A write filled a chunked buffer; [`ScriptRunner::flush_full_chunks`]
    /// runs its callback before the next instruction.
    pub(super) has_full_chunk: bool,
    /// Where output first left the output buffers (`headers_sent()`).
    pub(super) output_start: Option<(Rc<str>, u32)>,
    /// `header_register_callback()`'s callback, until the headers go out
    /// (php-src's `SG(callback_func)`).
    pub(super) header_callback: Option<PhpValue>,
    /// The first output, held while the header callback is due: the
    /// callback runs (with the running frame) before the next instruction,
    /// then this goes out after its own output.
    pub(super) held_output_bytes: Option<Vec<u8>>,
    /// `include_path` once the script has changed it.
    pub(super) include_path: Option<String>,
    /// php-src's `EH_THROW` error handling, which an internal function
    /// turns on for a while: a warning throws an exception of this class
    /// instead.
    pub(super) error_exception_class: Option<&'static str>,
}

impl EngineState {
    pub(super) fn create_state(error_reporting: i64) -> Self {
        Self {
            error_reporting,
            ..Self::default()
        }
    }

    /// Whether an error of this type goes to a `set_error_handler()`
    /// handler, or becomes an exception (a warning under `EH_THROW`),
    /// rather than to the screen.
    pub(super) fn is_error_intercepted(&self, error_type: i64) -> bool {
        (self.error_exception_class.is_some()
            && matches!(error_type, 2 | 32 | 128 | E_USER_WARNING))
            || self
                .error_handler_items
                .last()
                .is_some_and(|handler_entry| {
                    !matches!(handler_entry.handler_value, PhpValue::Null)
                        && handler_entry.level_mask & error_type != 0
                })
    }
}

impl ScriptRunner<'_> {
    /// Shows the message of how the script stopped (an uncaught exception,
    /// a fatal error) and returns the exit code.
    pub(super) fn show_run_stop(&mut self, run_stop: &RunStop) -> u8 {
        match run_stop {
            RunStop::Returned | RunStop::BoundaryReturned(_) | RunStop::OutputClosed => 0,
            RunStop::BoundaryThrown(_)
            | RunStop::BoundaryYielded(..)
            | RunStop::BoundaryDelegated(..)
            | RunStop::FiberSuspended(_) => 255,
            RunStop::Exited(exit_code) => *exit_code,
            RunStop::Thrown(uncaught_text) => {
                self.answer_fatal_with_server_error();
                let html_text = if self.is_ini_flag_on("html_errors") {
                    crate::error_output::convert_uncaught_to_html(uncaught_text)
                } else {
                    None
                };
                self.write_error_text(html_text.as_deref().unwrap_or(uncaught_text));
                255
            }
            RunStop::Fatal(error_message, line_number, trace_text, fatal_path) => {
                // php-src's `php_error_cb()` discards the output buffers
                // (and their callbacks) before showing the memory limit's
                // error.
                if self.has_limit_error {
                    self.engine_state.output_buffer_items.clear();
                }
                self.answer_fatal_with_server_error();
                self.write_error_report(crate::error_output::ErrorReport {
                    level_label: "Fatal error",
                    error_message,
                    script_path: fatal_path,
                    line_number: *line_number,
                    trace_text: self
                        .vm_setting
                        .fatal_error_backtraces
                        .then_some(trace_text.as_str()),
                });
                // `error_get_last()` in a shutdown function sees it (Laravel
                // renders fatal errors from there). nphp's fatal errors are
                // compile errors, except the runtime ones the frame loop
                // marks.
                self.engine_state.last_error = Some(LastError {
                    error_type: std::mem::replace(&mut self.fatal_error_type, E_COMPILE_ERROR),
                    error_message: error_message.clone(),
                    file_path: fatal_path.clone(),
                    line_number: *line_number,
                });
                if self.has_limit_error {
                    self.release_after_limit_error();
                }
                255
            }
            RunStop::Unsupported(_) => 3,
        }
    }

    /// The script passed `memory_limit` (php-src's
    /// `zend_handle_delayed_oom()`): the fatal error that stops it, at the
    /// line of the instruction that allocated. As after any fatal error in
    /// PHP, no destructor runs any more (`php_error_cb()` marks every
    /// object destructed); the global scope stays for the shutdown
    /// functions.
    pub(super) fn stop_at_limit_error(
        &mut self,
        current_frame: Box<CallFrame>,
        line_number: u32,
    ) -> RunStop {
        let error_message =
            nphp_runtime::allocation_counter::take_limit_error().unwrap_or_default();
        // php-src's trace of a delayed OOM shows only the innermost call
        // (the frames under it are already being unwound).
        let mut trace_entry_items = self.collect_trace_entries(None, &current_frame);
        trace_entry_items.truncate(1);
        let trace_text = self.format_trace_entries(&trace_entry_items);
        let fatal_path = self.active_unit_path.clone();
        self.fatal_error_type = E_ERROR;
        self.has_limit_error = true;
        mark_objects_destructed();
        if self.frame_items.is_empty() {
            self.frame_items.push(current_frame);
        } else {
            drop(current_frame);
        }
        RunStop::Fatal(error_message, line_number, trace_text, fatal_path)
    }

    /// The script passed `max_execution_time` (php-src's
    /// `zend_timeout()`): the fatal error that stops it, at the line of
    /// the instruction that was running, with the whole stack trace. The
    /// timer is not armed again (php-src's thread-safe build has no hard
    /// timeout), so the shutdown functions run unlimited.
    pub(super) fn stop_at_timeout(
        &mut self,
        current_frame: Box<CallFrame>,
        line_number: u32,
    ) -> RunStop {
        crate::execution_timer::disarm_execution_timer();
        let error_message = crate::execution_timer::format_timeout_message(
            crate::execution_timer::read_armed_seconds(),
        );
        let trace_text = self.format_trace_text(None, &current_frame);
        let fatal_path = self.active_unit_path.clone();
        self.fatal_error_type = E_ERROR;
        self.has_limit_error = true;
        mark_objects_destructed();
        if self.frame_items.is_empty() {
            self.frame_items.push(current_frame);
        } else {
            drop(current_frame);
        }
        RunStop::Fatal(error_message, line_number, trace_text, fatal_path)
    }

    /// php-src's `php_error_cb()` for a fatal error of a web request: with
    /// `display_errors` off, a response that is still `200` and whose
    /// headers aren't sent becomes `500 Internal Server Error`.
    fn answer_fatal_with_server_error(&mut self) {
        if self.vm_setting.sapi_request.is_command_line()
            || self.engine_state.output_start.is_some()
        {
            return;
        }
        let error_display = self
            .engine_state
            .error_display
            .unwrap_or(self.vm_setting.error_display);
        if error_display != ErrorDisplay::Hidden {
            return;
        }
        let mut sapi_response = self.vm_setting.sapi_response.borrow_mut();
        if !sapi_response.are_headers_sent && sapi_response.response_code.unwrap_or(200) == 200 {
            sapi_response.response_code = Some(500);
        }
    }

    /// php-src's `php_request_startup()`: with `output_buffering` set (as
    /// distributions' php.ini set it, 4096), the request starts inside a
    /// "default output handler" buffer of that size (`On`: unlimited), so
    /// headers can still be sent after the first output.
    pub(super) fn start_default_output_buffer(&mut self) {
        let Some(setting_value) = self.ini_store.read_value("output_buffering") else {
            return;
        };
        let setting_text = setting_value.convert_to_lossy_text();
        let buffer_size = match setting_text.trim().to_ascii_lowercase().as_str() {
            "on" | "yes" | "true" => 1,
            _ => {
                nphp_ext_api::ini_syntax::parse_quantity_with_error(setting_text.as_bytes(), false)
                    .0
            }
        };
        if buffer_size <= 0 {
            return;
        }
        let chunk_size = if buffer_size > 1 {
            buffer_size as usize
        } else {
            0
        };
        self.engine_state.output_buffer_items.push(OutputBuffer {
            content_bytes: Vec::new(),
            callback_value: None,
            handler_name: "default output handler".to_string(),
            status_flags: OUTPUT_HANDLER_STDFLAGS,
            chunk_size,
            buffer_size: compute_initial_size(chunk_size),
        });
    }

    /// A warning while the request starts ("PHP Request Startup: ..." in
    /// no file): shown, and kept for `error_get_last()`; no error handler
    /// is set yet.
    pub(super) fn report_request_startup_warning(&mut self, warning_text: &str) {
        if self.engine_state.error_reporting & crate::error_output::E_WARNING == 0 {
            return;
        }
        let error_message = format!("PHP Request Startup: {warning_text}");
        self.write_error_report(crate::error_output::ErrorReport {
            level_label: "Warning",
            error_message: &error_message,
            script_path: "Unknown",
            line_number: 0,
            trace_text: None,
        });
        self.engine_state.last_error = Some(LastError {
            error_type: crate::error_output::E_WARNING,
            error_message,
            file_path: Rc::from("Unknown"),
            line_number: 0,
        });
    }

    /// `max_execution_time` in seconds (php-src's `ZEND_ATOL()`).
    pub(super) fn read_timeout_setting(&self) -> i64 {
        self.ini_store
            .read_value("max_execution_time")
            .map_or(0, |setting_value| {
                parse_c_int(&setting_value.convert_to_lossy_text())
            })
    }

    /// After the limit's error is shown: the frames the script stopped in
    /// are released (php-src unwinds them), and the limit applies again
    /// for the shutdown.
    pub(super) fn release_after_limit_error(&mut self) {
        self.has_limit_error = false;
        self.frame_items.truncate(1);
        nphp_runtime::allocation_counter::finish_limit_error();
    }

    /// `memory_limit` in bytes; `None` for no limit (`-1`).
    pub(super) fn read_memory_limit_setting(&self) -> Option<usize> {
        let limit_text = self.ini_store.read_value("memory_limit")?;
        let (limit_value, _) =
            nphp_ext_api::ini_syntax::parse_quantity_with_error(limit_text.get_byte_slice(), true);
        usize::try_from(limit_value).ok()
    }

    /// Reports a warning, notice or deprecation (or a user error from
    /// `trigger_error()`): to the error handler, then on screen.
    pub(super) fn report_runtime_error(
        &mut self,
        error_type: i64,
        error_message: &str,
        line_number: u32,
        running_frame: Option<&mut CallFrame>,
    ) -> Result<(), RaisedError> {
        // A warning under `EH_THROW` is an exception, whatever the error
        // handler and `error_reporting()` (php-src's `php_error_cb`).
        if let Some(exception_class) = self.engine_state.error_exception_class
            && matches!(error_type, 2 | 32 | 128 | E_USER_WARNING)
        {
            return Err(
                ThrownError::create_error(exception_class, error_message.to_string()).into(),
            );
        }
        // The built-in function that raised it (`trigger_error()`), which
        // the handler's stack trace shows below the handler.
        let source_entry = self.error_source_entry.take();
        let file_path = self.active_unit_path.clone();
        let handler_index = self
            .engine_state
            .error_handler_items
            .iter()
            .rposition(|_| true)
            .filter(|handler_index| {
                let handler_entry = &self.engine_state.error_handler_items[*handler_index];
                !matches!(handler_entry.handler_value, PhpValue::Null)
                    && handler_entry.level_mask & error_type != 0
            });
        if let Some(handler_index) = handler_index {
            // The handler is off while it runs, so its own errors are
            // shown normally.
            let handler_entry = std::mem::replace(
                &mut self.engine_state.error_handler_items[handler_index],
                ErrorHandlerEntry {
                    handler_value: PhpValue::Null,
                    level_mask: 0,
                },
            );
            self.nested_resume_entry = source_entry;
            let call_result = self.call_callable_value(
                running_frame,
                &handler_entry.handler_value,
                vec![
                    PhpValue::Int(error_type),
                    PhpValue::from(error_message),
                    PhpValue::String(PhpString::from(&*file_path)),
                    PhpValue::Int(i64::from(line_number)),
                ],
                line_number,
            );
            if let Some(handler_slot) = self.engine_state.error_handler_items.get_mut(handler_index)
                && matches!(handler_slot.handler_value, PhpValue::Null)
                && handler_slot.level_mask == 0
            {
                *handler_slot = handler_entry;
            }
            if !matches!(call_result?, PhpValue::Bool(false)) {
                return Ok(());
            }
        }
        self.engine_state.last_error = Some(LastError {
            error_type,
            error_message: error_message.to_string(),
            file_path: file_path.clone(),
            line_number,
        });
        if self.engine_state.error_reporting & error_type == 0 {
            return Ok(());
        }
        let level_label = match error_type {
            2 | E_USER_WARNING => "Warning",
            8 | E_USER_NOTICE => "Notice",
            8192 | E_USER_DEPRECATED => "Deprecated",
            _ => "Fatal error",
        };
        self.write_error_report(crate::error_output::ErrorReport {
            level_label,
            error_message,
            script_path: &file_path,
            line_number,
            trace_text: None,
        });
        Ok(())
    }

    /// Shows the collected warnings, as PHP does: each one right after the
    /// operation that raised it. Most calls have none: they don't leave
    /// the caller.
    #[inline]
    pub(super) fn flush_diagnostic_items(
        &mut self,
        line_number: u32,
        running_frame: Option<&mut CallFrame>,
    ) -> Result<(), RaisedError> {
        if self.diagnostic_items.is_empty() {
            return Ok(());
        }
        self.flush_waiting_diagnostics(line_number, running_frame)
    }

    /// [`Self::flush_diagnostic_items`] when there are some.
    #[inline(never)]
    pub(super) fn flush_waiting_diagnostics(
        &mut self,
        line_number: u32,
        mut running_frame: Option<&mut CallFrame>,
    ) -> Result<(), RaisedError> {
        // The diagnostics waiting are taken out first: the error handler's
        // own call would otherwise show the next ones while the handler
        // is off, instead of passing each to the handler.
        while !self.diagnostic_items.is_empty() {
            let pending_items = std::mem::take(&mut self.diagnostic_items);
            for runtime_diagnostic in pending_items {
                let error_type =
                    crate::error_output::get_level_bit(runtime_diagnostic.diagnostic_level);
                if let Err(raised_error) = self.report_runtime_error(
                    error_type,
                    &runtime_diagnostic.diagnostic_message,
                    line_number,
                    running_frame.as_deref_mut(),
                ) {
                    self.diagnostic_items.clear();
                    return Err(raised_error);
                }
            }
        }
        Ok(())
    }

    /// `@expr` starts: only fatal errors are reported until it ends.
    pub(super) fn begin_silence(&mut self) {
        let saved_reporting = self.engine_state.error_reporting;
        self.engine_state.silence_stack.push(saved_reporting);
        self.engine_state.error_reporting &= FATAL_ERROR_MASK;
    }

    pub(super) fn end_silence(&mut self) {
        if let Some(saved_reporting) = self.engine_state.silence_stack.pop() {
            self.engine_state.error_reporting = saved_reporting;
        }
    }

    /// Calls a PHP callable (a closure, a function name, `[$o, 'm']`, ...)
    /// with these arguments.
    pub(super) fn call_callable_value(
        &mut self,
        running_frame: Option<&mut CallFrame>,
        callable_value: &PhpValue,
        argument_items: Vec<PhpValue>,
        call_line: u32,
    ) -> Result<PhpValue, RaisedError> {
        self.call_callable_in_scope(
            running_frame,
            callable_value,
            argument_items,
            call_line,
            None,
        )
    }

    /// [`Self::call_callable_value`], resolving the callable in
    /// `registered_scope` when it is given (`Some(None)` is the global
    /// scope): the scope a stored callable was registered in.
    pub(super) fn call_callable_in_scope(
        &mut self,
        running_frame: Option<&mut CallFrame>,
        callable_value: &PhpValue,
        argument_items: Vec<PhpValue>,
        call_line: u32,
        registered_scope: Option<Option<Rc<RuntimeClass>>>,
    ) -> Result<PhpValue, RaisedError> {
        let mut running_frame = running_frame;
        if running_frame.is_some() || !self.frame_items.is_empty() {
            self.autoload_callable_class(running_frame.as_deref_mut(), callable_value)?;
        }
        // The callable is resolved in the scope of the code that runs (a
        // built-in function's (`array_map()`): its caller's), so `[$this,
        // 'privateMethod']` works there, as php-src's `zend_is_callable_ex()`
        // checks with the calling scope.
        let scope_frame = match (&running_frame, self.frame_items.last()) {
            (Some(running_frame), Some(caller_frame))
                if running_frame.function_handle.get_function().is_internal =>
            {
                self.create_scope_frame(caller_frame)
            }
            (Some(running_frame), _) => self.create_scope_frame(running_frame),
            (None, Some(top_frame)) => self.create_scope_frame(top_frame),
            (None, None) => {
                return Err(ThrownError::create_error(
                    "Error",
                    "No code is running to make the call",
                )
                .into());
            }
        };
        let mut scope_frame = scope_frame;
        if let Some(scope_class) = registered_scope {
            scope_frame.scope_class = scope_class;
        }
        let mut pending_call = self.resolve_callable(&scope_frame, callable_value)?;
        pending_call.positional_items = argument_items;
        self.warn_value_for_reference(&pending_call);
        self.run_nested_call(running_frame, pending_call, call_line)
    }

    /// php-src's `zend_param_must_be_ref()`: an engine-made call passes a
    /// plain value to a by-reference parameter.
    fn warn_value_for_reference(&mut self, pending_call: &PendingCall) {
        let CallTarget::User(function_handle) = &pending_call.call_target else {
            return;
        };
        let compiled_function = function_handle.get_function();
        for (argument_index, argument_value) in pending_call.positional_items.iter().enumerate() {
            let parameter_info = compiled_function
                .parameter_items
                .get(argument_index)
                .or_else(|| {
                    compiled_function
                        .parameter_items
                        .last()
                        .filter(|parameter_info| parameter_info.is_variadic)
                });
            if let Some(parameter_info) = parameter_info
                && parameter_info.is_by_reference
                && !parameter_info.is_prefer_reference
                && !matches!(argument_value, PhpValue::Reference(_))
            {
                self.diagnostic_items.push(RuntimeDiagnostic {
                    diagnostic_level: DiagnosticLevel::Warning,
                    diagnostic_message: format!(
                        "{}(): Argument #{} (${}) must be passed by reference, value given",
                        self.get_target_name(pending_call),
                        argument_index + 1,
                        String::from_utf8_lossy(&parameter_info.parameter_name)
                    ),
                });
            }
        }
    }

    /// Writes script output, into the innermost `ob_start()` buffer if
    /// there is one; false when the reader has gone away.
    pub(super) fn write_output_bytes(&mut self, output_byte_slice: &[u8]) -> bool {
        // php-src's `php_output_op()`: a disabled handler (its callback
        // failed) passes what is written on to the one below.
        if let Some(output_buffer) = self
            .engine_state
            .output_buffer_items
            .iter_mut()
            .rev()
            .find(|output_buffer| output_buffer.status_flags & OUTPUT_HANDLER_DISABLED == 0)
        {
            // php-src's `php_output_handler_append()` grows the buffer.
            let free_size = output_buffer
                .buffer_size
                .saturating_sub(output_buffer.content_bytes.len());
            if !output_byte_slice.is_empty() && free_size <= output_byte_slice.len() {
                let chunk_growth = compute_initial_size(output_buffer.chunk_size);
                let write_growth = compute_initial_size(output_byte_slice.len() - free_size);
                output_buffer.buffer_size += chunk_growth.max(write_growth);
            }
            output_buffer
                .content_bytes
                .extend_from_slice(output_byte_slice);
            if output_buffer.chunk_size > 0
                && output_buffer.content_bytes.len() >= output_buffer.chunk_size
            {
                self.engine_state.has_full_chunk = true;
            }
            return true;
        }
        if let Some(held_output_bytes) = &mut self.engine_state.held_output_bytes {
            held_output_bytes.extend_from_slice(output_byte_slice);
            return true;
        }
        if self.engine_state.output_start.is_none() && !output_byte_slice.is_empty() {
            self.engine_state.output_start =
                Some((self.active_unit_path.clone(), self.running_line));
            // php-src's `sapi_send_headers()`: the header callback runs
            // before the headers (and this output) go.
            if self.engine_state.header_callback.is_some() {
                self.engine_state.held_output_bytes = Some(output_byte_slice.to_vec());
                self.engine_state.has_full_chunk = true;
                return true;
            }
        }
        self.standard_output.write_all(output_byte_slice).is_ok()
    }

    /// Runs `header_register_callback()`'s callback once, when the
    /// headers are about to be sent (php-src's `sapi_send_headers()`):
    /// at the first output, at `flush()` in a server, or at the end of
    /// the request; then the output held for it goes out.
    pub(super) fn run_header_callback(
        &mut self,
        running_frame: Option<&mut CallFrame>,
        call_line: u32,
    ) -> Result<(), RaisedError> {
        let held_output_bytes = self.engine_state.held_output_bytes.take();
        let callback_value = self.engine_state.header_callback.take();
        let callback_result = match callback_value {
            Some(callback_value) if !self.vm_setting.sapi_response.borrow().are_headers_sent => {
                // php-src adds the default content type first, so the
                // callback's headers come after it.
                if !self.vm_setting.sapi_request.is_command_line() {
                    let mut sapi_response = self.vm_setting.sapi_response.borrow_mut();
                    let has_content_type = sapi_response.header_items.iter().any(|header_line| {
                        header_line.len() > 13
                            && header_line[..13].eq_ignore_ascii_case(b"content-type:")
                    });
                    if !has_content_type {
                        sapi_response
                            .header_items
                            .push(b"Content-type: text/html; charset=UTF-8".to_vec());
                    }
                }
                self.call_callable_value(running_frame, &callback_value, Vec::new(), call_line)
                    .map(|_| ())
            }
            _ => Ok(()),
        };
        if let Some(held_output_bytes) = held_output_bytes {
            self.write_output_bytes(&held_output_bytes);
        }
        callback_result
    }

    /// The end of the request (php-src's `php_output_deactivate()`): the
    /// header callback runs if no output sent the headers.
    pub(super) fn run_final_header_callback(&mut self) -> Option<RunStop> {
        let call_line = self.find_current_line();
        let raised_error = self.run_header_callback(None, call_line).err()?;
        match raised_error.stop_reason {
            Some(run_stop) => Some(*run_stop),
            None => self.stop_with_error(raised_error),
        }
    }

    /// Runs the callback of a chunked buffer that a write filled
    /// (php-src's `php_output_handler_append()`), passing what it returns
    /// on to the buffer below or the output.
    pub(super) fn flush_full_chunks(
        &mut self,
        mut running_frame: Option<&mut CallFrame>,
        call_line: u32,
    ) -> Result<(), RaisedError> {
        if self.engine_state.held_output_bytes.is_some() {
            self.run_header_callback(running_frame.as_deref_mut(), call_line)?;
        }
        while std::mem::take(&mut self.engine_state.has_full_chunk) {
            // The callback's output, and what it returns, go below its
            // buffer.
            let Some(mut held_buffer) = self.engine_state.output_buffer_items.pop() else {
                return Ok(());
            };
            if held_buffer.chunk_size == 0
                || held_buffer.content_bytes.len() < held_buffer.chunk_size
            {
                self.engine_state.output_buffer_items.push(held_buffer);
                continue;
            }
            let callback_result = self.run_output_callback(
                &mut held_buffer,
                OUTPUT_PHASE_WRITE,
                running_frame.as_deref_mut(),
                call_line,
            );
            let callback_result = match callback_result {
                Ok(processed_content) => {
                    self.write_output_bytes(&processed_content);
                    Ok(())
                }
                Err(callback_failure) => {
                    self.write_output_bytes(&callback_failure.content_bytes);
                    Err(callback_failure.raised_error)
                }
            };
            self.engine_state.output_buffer_items.push(held_buffer);
            callback_result?;
        }
        Ok(())
    }

    /// Displays one error where `display_errors` says, in HTML when
    /// `html_errors` is on.
    pub(super) fn write_error_report(&mut self, error_report: crate::error_output::ErrorReport) {
        self.log_error_report(&error_report);
        let report_text = error_report.format_report_text(self.is_ini_flag_on("html_errors"));
        self.write_error_text(&report_text);
    }

    /// php-src's `php_log_err()`: with `log_errors` on and `error_log`
    /// naming a file, the message is also appended there, dated
    /// ("[05-Dec-2026 10:00:00 UTC] PHP Warning:  ... in f.php on line 3").
    fn log_error_report(&mut self, error_report: &crate::error_output::ErrorReport) {
        if !self.is_ini_flag_on("log_errors") {
            return;
        }
        let mut report_text = format!(
            "PHP {}:  {} in {} on line {}",
            error_report.level_label,
            error_report.error_message,
            error_report.script_path,
            error_report.line_number
        );
        if let Some(trace_text) = error_report.trace_text {
            report_text.push_str("\nStack trace:\n");
            report_text.push_str(trace_text);
        }
        let log_setting = self.read_any_ini_value("error_log");
        if log_setting
            .as_ref()
            .is_none_or(|log_path| log_path.is_empty())
            && self.vm_setting.sapi_request.sapi_name == "cli"
        {
            // php-src's CLI `sapi_cli_log_message()`: without an
            // `error_log`, the message goes to standard error, undated.
            use std::io::Write as _;
            let _ = self.standard_output.flush();
            let _ = writeln!(std::io::stderr(), "{report_text}");
            return;
        }
        if log_setting
            .as_ref()
            .is_none_or(|log_path| log_path.is_empty())
        {
            // The server API's log (php-fpm: the FastCGI error stream).
            let sapi_connection = self
                .vm_setting
                .sapi_response
                .borrow()
                .sapi_connection
                .clone();
            if let Some(sapi_connection) = sapi_connection.0 {
                sapi_connection.write_log_message(&report_text);
            }
            return;
        }
        let Some(log_path) = log_setting
            .filter(|log_path| !log_path.is_empty() && log_path.get_byte_slice() != b"syslog")
        else {
            return;
        };
        let log_text = format!(
            "{}{report_text}\n",
            nphp_ext_api::log_time::format_current_log_time()
        );
        use std::os::unix::ffi::OsStrExt;
        let _ = self.file_access.write_file_bytes(
            std::path::Path::new(std::ffi::OsStr::from_bytes(log_path.get_byte_slice())),
            log_text.as_bytes(),
            nphp_ext_api::FileWriteMode::AppendContent,
        );
    }

    /// Shows an uncaught `ParseError` or `CompileError` as the error it
    /// stands for, and keeps it for `error_get_last()`.
    pub(super) fn show_compile_exception(
        &mut self,
        level_label: &str,
        error_type: i64,
        error_message: String,
        file_path: Rc<str>,
        line_number: u32,
    ) {
        self.write_error_report(crate::error_output::ErrorReport {
            level_label,
            error_message: &error_message,
            script_path: &file_path,
            line_number,
            trace_text: None,
        });
        self.engine_state.last_error = Some(LastError {
            error_type,
            error_message,
            file_path,
            line_number,
        });
    }

    /// Displays an error message where `display_errors` says.
    pub(super) fn write_error_text(&mut self, message_text: &str) {
        let error_display = self
            .engine_state
            .error_display
            .unwrap_or(self.vm_setting.error_display);
        match error_display {
            ErrorDisplay::Hidden => {}
            ErrorDisplay::StandardOutput => {
                self.write_output_bytes(message_text.as_bytes());
            }
            ErrorDisplay::StandardError => {
                let _ = self.standard_output.flush();
                let _ =
                    std::io::stderr().write_all(message_text.trim_start_matches('\n').as_bytes());
            }
        }
    }

    /// Ends the innermost buffer: its content after its callback, which
    /// the caller sends on or drops.
    fn pop_output_buffer(
        &mut self,
        output_phase: i64,
        running_frame: Option<&mut CallFrame>,
        call_line: u32,
    ) -> Result<Option<Vec<u8>>, RaisedError> {
        let Some(mut output_buffer) = self.engine_state.output_buffer_items.pop() else {
            return Ok(None);
        };
        let content_bytes = self
            .run_output_callback(&mut output_buffer, output_phase, running_frame, call_line)
            .map_err(|callback_failure| callback_failure.raised_error)?;
        Ok(Some(content_bytes))
    }

    /// Hands a buffer's content to its callback (php-src's
    /// `php_output_handler_op()`): what it returns, or the content itself
    /// when there is no callback or the callback returned false, which
    /// disables it for good. The buffer is left empty.
    fn run_output_callback(
        &mut self,
        output_buffer: &mut OutputBuffer,
        output_phase: i64,
        running_frame: Option<&mut CallFrame>,
        call_line: u32,
    ) -> Result<Vec<u8>, CallbackFailure> {
        let content_bytes = std::mem::take(&mut output_buffer.content_bytes);
        let phase_value = output_phase
            | if output_buffer.status_flags & OUTPUT_HANDLER_STARTED == 0 {
                OUTPUT_PHASE_START
            } else {
                0
            };
        output_buffer.status_flags |= OUTPUT_HANDLER_STARTED;
        let callback_value = match &output_buffer.callback_value {
            Some(callback_value) if output_buffer.status_flags & OUTPUT_HANDLER_DISABLED == 0 => {
                callback_value.clone()
            }
            Some(_) => return Ok(content_bytes),
            None => {
                output_buffer.status_flags |= OUTPUT_HANDLER_PROCESSED;
                return Ok(content_bytes);
            }
        };
        let callback_result = self.call_callable_value(
            running_frame,
            &callback_value,
            vec![
                PhpValue::String(PhpString::from(&content_bytes[..])),
                PhpValue::Int(phase_value),
            ],
            call_line,
        );
        let callback_result = match callback_result {
            Ok(callback_result) => callback_result,
            Err(raised_error) => {
                // php-src's `PHP_OUTPUT_HANDLER_FAILURE`: the handler is
                // disabled and the content passes on unchanged.
                output_buffer.status_flags |= OUTPUT_HANDLER_DISABLED;
                return Err(CallbackFailure {
                    raised_error,
                    content_bytes,
                });
            }
        };
        if matches!(callback_result, PhpValue::Bool(false)) {
            output_buffer.status_flags |= OUTPUT_HANDLER_DISABLED;
            return Ok(content_bytes);
        }
        output_buffer.status_flags |= OUTPUT_HANDLER_PROCESSED;
        // `true` (and an empty string) means the callback ate it all.
        Ok(match callback_result {
            PhpValue::Bool(true) => Vec::new(),
            PhpValue::String(result_text) => result_text.get_byte_slice().to_vec(),
            other_value => crate::value_operation::convert_operand_to_string(
                &other_value,
                &self.runtime_setting,
                &mut self.diagnostic_items,
            )
            .map(|result_text| result_text.get_byte_slice().to_vec())
            .unwrap_or_default(),
        })
    }

    /// The end of the script: the shutdown functions, then the output
    /// buffers. Returns how the script stops if a shutdown function
    /// stops it (`exit`, an uncaught exception).
    pub(super) fn run_shutdown_functions(&mut self) -> Option<RunStop> {
        let mut call_index = 0;
        while call_index < self.engine_state.shutdown_call_items.len() {
            let (callable_value, argument_items) =
                self.engine_state.shutdown_call_items[call_index].clone();
            call_index += 1;
            if matches!(callable_value, PhpValue::Null) {
                continue;
            }
            let call_line = self.find_current_line();
            if let Err(raised_error) =
                self.call_callable_value(None, &callable_value, argument_items, call_line)
            {
                return match raised_error.stop_reason {
                    Some(run_stop) => Some(*run_stop),
                    None => self.stop_with_error(raised_error),
                };
            }
        }
        None
    }

    /// Registers (or replaces in place) a named shutdown function.
    pub(super) fn register_named_shutdown(&mut self, entry_name: &str, callable_value: PhpValue) {
        let engine_state = &mut self.engine_state;
        if let Some((_, call_index)) = engine_state
            .shutdown_name_items
            .iter()
            .find(|(registered_name, _)| registered_name == entry_name)
            && let Some(call_item) = engine_state.shutdown_call_items.get_mut(*call_index)
        {
            *call_item = (callable_value, Vec::new());
            return;
        }
        engine_state.shutdown_name_items.push((
            entry_name.to_string(),
            engine_state.shutdown_call_items.len(),
        ));
        engine_state
            .shutdown_call_items
            .push((callable_value, Vec::new()));
    }

    /// Removes a named shutdown function.
    pub(super) fn remove_named_shutdown(&mut self, entry_name: &str) {
        let engine_state = &mut self.engine_state;
        if let Some(name_index) = engine_state
            .shutdown_name_items
            .iter()
            .position(|(registered_name, _)| registered_name == entry_name)
        {
            let (_, call_index) = engine_state.shutdown_name_items.remove(name_index);
            if let Some(call_item) = engine_state.shutdown_call_items.get_mut(call_index) {
                *call_item = (PhpValue::Null, Vec::new());
            }
        }
    }

    /// Flushes every output buffer to standard output, innermost first.
    pub(super) fn flush_output_buffers(&mut self) {
        while !self.engine_state.output_buffer_items.is_empty() {
            let content_bytes = self
                .pop_output_buffer(OUTPUT_PHASE_FINAL, None, 0)
                .ok()
                .flatten()
                .unwrap_or_default();
            self.write_output_bytes(&content_bytes);
        }
    }

    /// An error that escaped a shutdown function or an exception handler.
    fn stop_with_error(&mut self, raised_error: RaisedError) -> Option<RunStop> {
        let thrown_object = match raised_error.thrown_object {
            Some(thrown_object) => thrown_object,
            None => {
                let top_frame = self.frame_items.pop()?;
                let line_number = self.find_current_line();
                let thrown_object = self.create_error_object(
                    &raised_error.thrown_error,
                    raised_error
                        .builtin_trace_entry
                        .map(|trace_entry| *trace_entry),
                    &top_frame,
                    line_number,
                );
                self.frame_items.push(top_frame);
                thrown_object
            }
        };
        Some(self.make_uncaught_stop(&thrown_object))
    }

    /// The `set_exception_handler()` handler, taken out (it runs once).
    pub(super) fn take_exception_handler(&mut self) -> Option<PhpValue> {
        let handler_value = self.engine_state.exception_handler_items.pop()?;
        self.engine_state.exception_handler_items.clear();
        (!matches!(handler_value, PhpValue::Null)).then_some(handler_value)
    }

    /// The error, notice and output functions.
    pub(super) fn call_engine_function(
        &mut self,
        builtin_function: BuiltinFunction,
        pending_call: &PendingCall,
        mut caller_frame: Option<&mut CallFrame>,
        call_line: u32,
    ) -> Result<PhpValue, RaisedError> {
        // A call written in a namespace (`set_error_handler()` resolved at
        // run time) is named without it, as PHP names the function.
        let short_name = match pending_call
            .display_name
            .get_byte_slice()
            .iter()
            .rposition(|name_byte| *name_byte == b'\\')
        {
            Some(separator_index) => {
                &pending_call.display_name.get_byte_slice()[separator_index + 1..]
            }
            None => pending_call.display_name.get_byte_slice(),
        };
        let function_name = String::from_utf8_lossy(short_name).into_owned();
        let trace_entry = TraceEntry::create_builtin(
            self.active_unit_path.clone(),
            call_line,
            &function_name,
            pending_call
                .positional_items
                .iter()
                .map(|argument_value| TraceArgument::create_positional(argument_value.clone()))
                .collect(),
        );
        let make_error = |class_name: &'static str, error_message: String| RaisedError {
            thrown_error: ThrownError::create_error(class_name, error_message),
            is_fatal_error: false,
            builtin_trace_entry: Some(Box::new(trace_entry.clone())),
            stop_reason: None,
            thrown_object: None,
        };
        let (minimum_count, parameter_name_items): (usize, &[&str]) = match builtin_function {
            BuiltinFunction::SetErrorHandler => (1, &["callback", "error_levels"]),
            BuiltinFunction::SetExceptionHandler => (1, &["callback"]),
            BuiltinFunction::TriggerError => (1, &["message", "error_level"]),
            BuiltinFunction::ErrorReporting => (0, &["error_level"]),
            BuiltinFunction::RegisterShutdownFunction => (1, &["callback"]),
            BuiltinFunction::HeaderRegisterCallback => (1, &["callback"]),
            BuiltinFunction::ObStart => (0, &["callback", "chunk_size", "flags"]),
            BuiltinFunction::ObGetStatus => (0, &["full_status"]),
            BuiltinFunction::IniGet => (1, &["option"]),
            BuiltinFunction::IniSet => (2, &["option", "value"]),
            _ => (0, &[]),
        };
        let is_variadic = builtin_function == BuiltinFunction::RegisterShutdownFunction;
        let mut argument_items: Vec<Option<PhpValue>> = vec![None; parameter_name_items.len()];
        let passed_count = pending_call.positional_items.len();
        if passed_count > parameter_name_items.len() && !is_variadic {
            let amount_text = if minimum_count == parameter_name_items.len() {
                "exactly"
            } else {
                "at most"
            };
            return Err(make_error(
                "ArgumentCountError",
                format!(
                    "{function_name}() expects {amount_text} {} argument{}, {passed_count} given",
                    parameter_name_items.len(),
                    if parameter_name_items.len() == 1 {
                        ""
                    } else {
                        "s"
                    }
                ),
            ));
        }
        for (argument_position, argument_value) in pending_call.positional_items.iter().enumerate()
        {
            if argument_position < argument_items.len() {
                argument_items[argument_position] = Some(argument_value.resolve_reference());
            }
        }
        for (argument_name, argument_value) in &pending_call.named_items {
            let Some(argument_position) = parameter_name_items
                .iter()
                .position(|parameter_name| parameter_name.as_bytes() == &argument_name[..])
            else {
                return Err(make_error(
                    "Error",
                    format!(
                        "Unknown named parameter ${}",
                        String::from_utf8_lossy(argument_name)
                    ),
                ));
            };
            argument_items[argument_position] = Some(argument_value.resolve_reference());
        }
        let given_count = argument_items.iter().filter(|item| item.is_some()).count();
        if given_count < minimum_count {
            let amount_text = if minimum_count == parameter_name_items.len() {
                "exactly"
            } else {
                "at least"
            };
            return Err(make_error(
                "ArgumentCountError",
                format!(
                    "{function_name}() expects {amount_text} {minimum_count} argument{}, {given_count} given",
                    if minimum_count == 1 { "" } else { "s" }
                ),
            ));
        }
        let read_int = |argument_value: &Option<PhpValue>, default_value: i64| match argument_value
        {
            Some(PhpValue::Int(int_value)) => *int_value,
            Some(PhpValue::Bool(bool_value)) => i64::from(*bool_value),
            Some(PhpValue::Float(float_value)) => *float_value as i64,
            Some(PhpValue::String(string_value)) => string_value
                .convert_to_lossy_text()
                .trim()
                .parse()
                .unwrap_or(default_value),
            _ => default_value,
        };
        let caller_scope = caller_frame
            .as_deref()
            .and_then(|caller_frame| caller_frame.scope_class.clone());
        let check_callable = |runner: &Self,
                              argument_value: &PhpValue,
                              argument_number: usize,
                              allows_null: bool|
         -> Result<(), RaisedError> {
            if (allows_null && matches!(argument_value, PhpValue::Null))
                || runner.check_callable_in_scope(argument_value, caller_scope.as_ref())
            {
                return Ok(());
            }
            let reason_text = if runner.check_callable_value(argument_value) {
                runner.describe_hidden_callable(argument_value)
            } else {
                describe_invalid_callback(argument_value)
            };
            Err(make_error(
                "TypeError",
                format!(
                    "{function_name}(): Argument #{argument_number} (${}) must be a valid callback{}, {reason_text}",
                    parameter_name_items[argument_number - 1],
                    if allows_null { " or null" } else { "" },
                ),
            ))
        };
        Ok(match builtin_function {
            BuiltinFunction::SetErrorHandler => {
                let handler_value = argument_items[0].clone().unwrap_or_default();
                check_callable(self, &handler_value, 1, true)?;
                let previous_value = self
                    .engine_state
                    .error_handler_items
                    .last()
                    .map(|handler_entry| handler_entry.handler_value.clone())
                    .unwrap_or_default();
                self.engine_state
                    .error_handler_items
                    .push(ErrorHandlerEntry {
                        handler_value,
                        level_mask: read_int(&argument_items[1], crate::error_output::E_ALL),
                    });
                previous_value
            }
            BuiltinFunction::RestoreErrorHandler => {
                self.engine_state.error_handler_items.pop();
                PhpValue::Bool(true)
            }
            // PHP 8.5: the handler `set_error_handler()` would return.
            BuiltinFunction::GetErrorHandler => self
                .engine_state
                .error_handler_items
                .last()
                .map(|handler_entry| handler_entry.handler_value.clone())
                .unwrap_or_default(),
            BuiltinFunction::SetExceptionHandler => {
                let handler_value = argument_items[0].clone().unwrap_or_default();
                check_callable(self, &handler_value, 1, true)?;
                let previous_value = self
                    .engine_state
                    .exception_handler_items
                    .last()
                    .cloned()
                    .unwrap_or_default();
                self.engine_state
                    .exception_handler_items
                    .push(handler_value);
                previous_value
            }
            BuiltinFunction::RestoreExceptionHandler => {
                self.engine_state.exception_handler_items.pop();
                PhpValue::Bool(true)
            }
            // PHP 8.5: the handler `set_exception_handler()` would return.
            BuiltinFunction::GetExceptionHandler => self
                .engine_state
                .exception_handler_items
                .last()
                .cloned()
                .unwrap_or_default(),
            BuiltinFunction::TriggerError => {
                let message_value = argument_items[0].clone().unwrap_or_default();
                let message_text = crate::value_operation::convert_operand_to_string(
                    &message_value,
                    &self.runtime_setting,
                    &mut self.diagnostic_items,
                )?
                .convert_to_lossy_text();
                let error_level = read_int(&argument_items[1], E_USER_NOTICE);
                if !matches!(
                    error_level,
                    E_USER_ERROR | E_USER_WARNING | E_USER_NOTICE | E_USER_DEPRECATED
                ) {
                    return Err(make_error(
                        "ValueError",
                        format!(
                            "{function_name}(): Argument #2 ($error_level) must be one of E_USER_ERROR, E_USER_WARNING, E_USER_NOTICE, or E_USER_DEPRECATED"
                        ),
                    ));
                }
                if error_level == E_USER_ERROR {
                    self.error_source_entry = Some(trace_entry.clone());
                    self.report_runtime_error(
                        8192,
                        &format!(
                            "Passing E_USER_ERROR to {function_name}() is deprecated since 8.4, throw an exception or call exit with a string message instead"
                        ),
                        call_line,
                        caller_frame.as_deref_mut(),
                    )?;
                    let has_handler =
                        self.engine_state
                            .error_handler_items
                            .last()
                            .is_some_and(|handler_entry| {
                                !matches!(handler_entry.handler_value, PhpValue::Null)
                                    && handler_entry.level_mask & E_USER_ERROR != 0
                            });
                    if has_handler {
                        self.error_source_entry = Some(trace_entry.clone());
                        self.report_runtime_error(
                            E_USER_ERROR,
                            &message_text,
                            call_line,
                            caller_frame.as_deref_mut(),
                        )?;
                        return Ok(PhpValue::Bool(true));
                    }
                    let trace_text = match caller_frame.as_deref() {
                        Some(caller_frame) => {
                            self.format_trace_text(Some(trace_entry.clone()), caller_frame)
                        }
                        None => "#0 {main}".to_string(),
                    };
                    return Err(RaisedError::from_stop(RunStop::Fatal(
                        message_text,
                        call_line,
                        trace_text,
                        self.active_unit_path.clone(),
                    )));
                }
                self.error_source_entry = Some(trace_entry.clone());
                self.report_runtime_error(error_level, &message_text, call_line, caller_frame)?;
                PhpValue::Bool(true)
            }
            BuiltinFunction::ErrorReporting => {
                let previous_level = self.engine_state.error_reporting;
                if let Some(new_level) = &argument_items[0]
                    && !matches!(new_level, PhpValue::Null)
                {
                    self.engine_state.error_reporting =
                        read_int(&argument_items[0], previous_level);
                    let level_text = PhpString::from(self.engine_state.error_reporting.to_string());
                    self.ini_store.store_value("error_reporting", level_text);
                }
                PhpValue::Int(previous_level)
            }
            BuiltinFunction::ErrorGetLast => match &self.engine_state.last_error {
                Some(last_error) => {
                    let mut error_array = PhpArray::create_empty();
                    for (entry_name, entry_value) in [
                        ("type", PhpValue::Int(last_error.error_type)),
                        ("message", PhpValue::from(last_error.error_message.as_str())),
                        (
                            "file",
                            PhpValue::String(PhpString::from(&*last_error.file_path)),
                        ),
                        ("line", PhpValue::Int(i64::from(last_error.line_number))),
                    ] {
                        error_array
                            .set_value(ArrayKey::String(PhpString::from(entry_name)), entry_value);
                    }
                    PhpValue::Array(error_array)
                }
                None => PhpValue::Null,
            },
            BuiltinFunction::ErrorClearLast => {
                self.engine_state.last_error = None;
                PhpValue::Null
            }
            BuiltinFunction::RegisterShutdownFunction => {
                let callable_value = argument_items[0].clone().unwrap_or_default();
                check_callable(self, &callable_value, 1, false)?;
                let extra_items = pending_call
                    .positional_items
                    .iter()
                    .skip(1)
                    .map(PhpValue::resolve_reference)
                    .collect();
                self.engine_state
                    .shutdown_call_items
                    .push((callable_value, extra_items));
                PhpValue::Null
            }
            BuiltinFunction::ObStart => {
                let callback_value = argument_items[0]
                    .clone()
                    .filter(|callback_value| !matches!(callback_value, PhpValue::Null));
                if let Some(callback_value) = &callback_value
                    && !self.check_callable_value(callback_value)
                {
                    self.diagnostic_items
                        .push(RuntimeDiagnostic::create_warning(format!(
                            "{function_name}(): {}",
                            describe_invalid_callback(callback_value)
                        )));
                    self.diagnostic_items
                        .push(RuntimeDiagnostic::create_notice(format!(
                            "{function_name}(): Failed to create buffer"
                        )));
                    return Ok(PhpValue::Bool(false));
                }
                // php-src treats a negative chunk size as 0, and keeps only
                // the ability bits of the flags
                // (`PHP_OUTPUT_HANDLER_ABILITY_FLAGS()`).
                let chunk_size =
                    usize::try_from(read_int(&argument_items[1], 0)).unwrap_or_default();
                let start_flags = read_int(&argument_items[2], OUTPUT_HANDLER_STDFLAGS) & 0xf0;
                let (handler_name, type_flag) = match &callback_value {
                    Some(callback_value) => {
                        (describe_output_handler(callback_value), OUTPUT_HANDLER_USER)
                    }
                    None => ("default output handler".to_string(), 0),
                };
                self.engine_state.output_buffer_items.push(OutputBuffer {
                    content_bytes: Vec::new(),
                    callback_value,
                    handler_name,
                    status_flags: start_flags | type_flag,
                    chunk_size,
                    buffer_size: compute_initial_size(chunk_size),
                });
                PhpValue::Bool(true)
            }
            BuiltinFunction::ObGetContents => match self.engine_state.output_buffer_items.last() {
                Some(output_buffer) => {
                    PhpValue::String(PhpString::from(&output_buffer.content_bytes[..]))
                }
                None => PhpValue::Bool(false),
            },
            BuiltinFunction::ObGetLength => match self.engine_state.output_buffer_items.last() {
                Some(output_buffer) => PhpValue::Int(output_buffer.content_bytes.len() as i64),
                None => PhpValue::Bool(false),
            },
            BuiltinFunction::ObGetLevel => {
                PhpValue::Int(self.engine_state.output_buffer_items.len() as i64)
            }
            BuiltinFunction::ObGetClean
            | BuiltinFunction::ObGetFlush
            | BuiltinFunction::ObEndClean
            | BuiltinFunction::ObEndFlush => {
                let is_flush = matches!(
                    builtin_function,
                    BuiltinFunction::ObGetFlush | BuiltinFunction::ObEndFlush
                );
                let returns_content = matches!(
                    builtin_function,
                    BuiltinFunction::ObGetClean | BuiltinFunction::ObGetFlush
                );
                let buffer_level = self.engine_state.output_buffer_items.len().wrapping_sub(1);
                let Some(output_buffer) = self.engine_state.output_buffer_items.last() else {
                    if builtin_function == BuiltinFunction::ObGetClean {
                        return Ok(PhpValue::Bool(false));
                    }
                    let failure_text = if is_flush {
                        "delete and flush buffer. No buffer to delete or flush"
                    } else {
                        "delete buffer. No buffer to delete"
                    };
                    self.diagnostic_items
                        .push(RuntimeDiagnostic::create_notice(format!(
                            "{function_name}(): Failed to {failure_text}"
                        )));
                    return Ok(PhpValue::Bool(false));
                };
                let raw_content = output_buffer.content_bytes.clone();
                // A buffer started without PHP_OUTPUT_HANDLER_REMOVABLE
                // stays (php-src's `php_output_stack_pop()`).
                if output_buffer.status_flags & OUTPUT_HANDLER_REMOVABLE == 0 {
                    let handler_name = output_buffer.handler_name.clone();
                    let action_word = if is_flush { "send" } else { "discard" };
                    self.diagnostic_items
                        .push(RuntimeDiagnostic::create_notice(format!(
                            "{function_name}(): Failed to {action_word} buffer of {handler_name} ({buffer_level})"
                        )));
                    if !returns_content {
                        return Ok(PhpValue::Bool(false));
                    }
                    self.diagnostic_items
                        .push(RuntimeDiagnostic::create_notice(format!(
                            "{function_name}(): Failed to delete buffer of {handler_name} ({buffer_level})"
                        )));
                    return Ok(PhpValue::String(PhpString::from(&raw_content[..])));
                }
                let output_phase =
                    OUTPUT_PHASE_FINAL | if is_flush { 0 } else { OUTPUT_PHASE_CLEAN };
                let processed_content = self
                    .pop_output_buffer(output_phase, caller_frame, call_line)?
                    .unwrap_or_default();
                if is_flush {
                    self.write_output_bytes(&processed_content);
                }
                if returns_content {
                    PhpValue::String(PhpString::from(&raw_content[..]))
                } else {
                    PhpValue::Bool(true)
                }
            }
            BuiltinFunction::ObClean | BuiltinFunction::ObFlush => {
                let is_flush = builtin_function == BuiltinFunction::ObFlush;
                let buffer_level = self.engine_state.output_buffer_items.len().wrapping_sub(1);
                let Some(mut output_buffer) = self.engine_state.output_buffer_items.pop() else {
                    let action_word = if is_flush { "flush" } else { "delete" };
                    self.diagnostic_items
                        .push(RuntimeDiagnostic::create_notice(format!(
                            "{function_name}(): Failed to {action_word} buffer. No buffer to {action_word}"
                        )));
                    return Ok(PhpValue::Bool(false));
                };
                let required_flag = if is_flush {
                    OUTPUT_HANDLER_FLUSHABLE
                } else {
                    OUTPUT_HANDLER_CLEANABLE
                };
                if output_buffer.status_flags & required_flag == 0 {
                    let action_word = if is_flush { "flush" } else { "delete" };
                    self.diagnostic_items
                        .push(RuntimeDiagnostic::create_notice(format!(
                            "{function_name}(): Failed to {action_word} buffer of {} ({buffer_level})",
                            output_buffer.handler_name
                        )));
                    self.engine_state.output_buffer_items.push(output_buffer);
                    return Ok(PhpValue::Bool(false));
                }
                let callback_result = self.run_output_callback(
                    &mut output_buffer,
                    if is_flush {
                        OUTPUT_PHASE_FLUSH
                    } else {
                        OUTPUT_PHASE_CLEAN
                    },
                    caller_frame,
                    call_line,
                );
                let callback_result = match callback_result {
                    Ok(processed_content) => {
                        if is_flush {
                            self.write_output_bytes(&processed_content);
                        }
                        Ok(())
                    }
                    Err(callback_failure) => {
                        if is_flush {
                            self.write_output_bytes(&callback_failure.content_bytes);
                        }
                        Err(callback_failure.raised_error)
                    }
                };
                self.engine_state.output_buffer_items.push(output_buffer);
                callback_result?;
                PhpValue::Bool(true)
            }
            BuiltinFunction::Flush => {
                if self.engine_state.output_buffer_items.is_empty() {
                    // A server's response goes to its client now (php-src's
                    // `sapi_flush()`); the command line flushes its output.
                    let sapi_connection = self
                        .vm_setting
                        .sapi_response
                        .borrow()
                        .sapi_connection
                        .0
                        .clone();
                    match sapi_connection {
                        Some(sapi_connection) => {
                            // A server sends the headers now: the header
                            // callback runs first (the command line's
                            // `flush()` sends none).
                            self.run_header_callback(caller_frame, call_line)?;
                            sapi_connection.flush_response()
                        }
                        None => {
                            let _ = self.standard_output.flush();
                        }
                    }
                }
                PhpValue::Null
            }
            BuiltinFunction::ObImplicitFlush => PhpValue::Null,
            BuiltinFunction::HeaderRegisterCallback => {
                let callable_value = argument_items[0].clone().unwrap_or_default();
                check_callable(self, &callable_value, 1, false)?;
                // php-src keeps it only while the headers can still go.
                let are_headers_sent = self.engine_state.output_start.is_some()
                    || self.vm_setting.sapi_response.borrow().are_headers_sent;
                self.engine_state.header_callback = (!are_headers_sent).then_some(callable_value);
                PhpValue::Bool(true)
            }
            BuiltinFunction::ObListHandlers => PhpValue::Array(PhpArray::create_list(
                self.engine_state
                    .output_buffer_items
                    .iter()
                    .map(|output_buffer| PhpValue::from(output_buffer.handler_name.as_str()))
                    .collect(),
            )),
            BuiltinFunction::ObGetStatus => {
                let status_items: Vec<PhpValue> = self
                    .engine_state
                    .output_buffer_items
                    .iter()
                    .enumerate()
                    .map(|(buffer_level, output_buffer)| {
                        create_buffer_status(output_buffer, buffer_level)
                    })
                    .collect();
                let is_full_status = argument_items[0].as_ref().is_some_and(|full_value| {
                    nphp_runtime::value_conversion::convert_to_bool(full_value, &mut Vec::new())
                });
                if is_full_status {
                    PhpValue::Array(PhpArray::create_list(status_items))
                } else {
                    status_items
                        .into_iter()
                        .next_back()
                        .unwrap_or_else(|| PhpValue::Array(PhpArray::create_empty()))
                }
            }
            BuiltinFunction::IniGet | BuiltinFunction::IniSet => {
                let option_value = argument_items[0].clone().unwrap_or_default();
                let option_name = match &option_value {
                    PhpValue::String(option_name) => option_name.convert_to_lossy_text(),
                    _ => String::new(),
                };
                let current_value = self.read_any_ini_value(&option_name);
                if builtin_function == BuiltinFunction::IniSet {
                    let new_value = argument_items[1].clone().unwrap_or_default();
                    if matches!(
                        new_value,
                        PhpValue::Array(_) | PhpValue::Object(_) | PhpValue::Resource(_)
                    ) {
                        return Err(make_error(
                            "TypeError",
                            format!(
                                "{}(): Argument #2 ($value) must be of type string|int|float|bool|null",
                                function_name.to_ascii_lowercase()
                            ),
                        ));
                    }
                    let Some(current_text) = current_value else {
                        return Ok(PhpValue::Bool(false));
                    };
                    let new_text = crate::value_operation::convert_operand_to_string(
                        &new_value,
                        &self.runtime_setting,
                        &mut self.diagnostic_items,
                    )?;
                    let is_changed = self.change_ini_value(
                        &option_name,
                        &new_text,
                        &current_text,
                        &function_name.to_ascii_lowercase(),
                    );
                    return Ok(if is_changed {
                        PhpValue::String(current_text)
                    } else {
                        PhpValue::Bool(false)
                    });
                }
                match current_value {
                    Some(current_text) => PhpValue::String(current_text),
                    None => PhpValue::Bool(false),
                }
            }
            other_function => unreachable!("not an engine function: {other_function:?}"),
        })
    }

    /// `ini_set()`: changes a setting a script may change, once its
    /// check accepts the value; false when it doesn't.
    pub(super) fn change_ini_value(
        &mut self,
        option_name: &str,
        new_text: &PhpString,
        current_text: &PhpString,
        function_label: &str,
    ) -> bool {
        let Some(ini_directive) = self.ini_store.directive_map.get(option_name) else {
            return false;
        };
        if ini_directive.access_level & super::ini_directive::INI_USER == 0 {
            return false;
        }
        let value_rule = ini_directive.value_rule;
        let setting_deprecation = self
            .extension_registry
            .ini_deprecation_map
            .get(option_name)
            .copied();
        let deprecation_message = setting_deprecation.map(|setting_deprecation| {
            format!(
                "{function_label}(): {}",
                setting_deprecation.deprecation_text
            )
        });
        if let Some(setting_deprecation) = setting_deprecation
            && setting_deprecation.deprecation_timing
                == nphp_ext_api::DeprecationTiming::BeforeCheck
            && let Some(deprecation_message) = &deprecation_message
        {
            self.diagnostic_items
                .push(RuntimeDiagnostic::create_deprecation(
                    deprecation_message.clone(),
                ));
        }
        // A setting's check (`date.timezone`) can reject the value: a
        // warning, and false; no warning when the check gives no text
        // (`mbstring.language`).
        let check_result = match self.extension_registry.ini_checker_map.get(option_name) {
            Some(check_value) => {
                nphp_ext_api::set_ini_output_start(
                    self.engine_state
                        .output_start
                        .as_ref()
                        .map(|(output_path, output_line)| (output_path.to_string(), *output_line)),
                );
                let check_result = check_value(new_text, current_text);
                for ini_diagnostic in nphp_ext_api::take_ini_diagnostic_items() {
                    let diagnostic_message = if ini_diagnostic.has_function_prefix {
                        format!("{function_label}(): {}", ini_diagnostic.diagnostic_message)
                    } else {
                        ini_diagnostic.diagnostic_message
                    };
                    self.diagnostic_items.push(RuntimeDiagnostic {
                        diagnostic_level: ini_diagnostic.diagnostic_level,
                        diagnostic_message,
                    });
                }
                check_result
            }
            None => Ok(()),
        };
        if let Err(warning_text) = check_result {
            if !warning_text.is_empty() {
                self.diagnostic_items
                    .push(RuntimeDiagnostic::create_warning(format!(
                        "{function_label}(): {warning_text}"
                    )));
            }
            return false;
        }
        let stored_value = self
            .ini_store
            .directive_map
            .get(option_name)
            .and_then(|ini_directive| ini_directive.current_value.clone());
        if !super::ini_directive::check_rule_value(
            value_rule,
            option_name,
            new_text,
            stored_value.as_ref(),
            false,
            &mut self.diagnostic_items,
        ) {
            return false;
        }
        if let Some(setting_deprecation) = setting_deprecation
            && setting_deprecation.deprecation_timing
                == nphp_ext_api::DeprecationTiming::RuntimeAfterCheck
            && let Some(deprecation_message) = deprecation_message
        {
            self.diagnostic_items
                .push(RuntimeDiagnostic::create_deprecation(deprecation_message));
        }
        self.write_any_ini_value(option_name, new_text);
        true
    }

    /// `ini_restore()`: the startup value again, for a setting a script
    /// may change.
    pub(super) fn restore_ini_value(&mut self, option_name: &str) {
        let Some(ini_directive) = self.ini_store.directive_map.get_mut(option_name) else {
            return;
        };
        if ini_directive.access_level & super::ini_directive::INI_USER == 0 {
            return;
        }
        let Some(original_value) = ini_directive.original_value.take() else {
            return;
        };
        ini_directive.current_value = original_value.clone();
        let restored_text = original_value
            .map(|original_value| original_value.convert_to_lossy_text())
            .unwrap_or_default();
        self.follow_ini_value(option_name, &restored_text);
    }

    /// `include_path` as the script sees it now.
    pub(super) fn get_include_path(&self) -> &str {
        self.engine_state
            .include_path
            .as_deref()
            .unwrap_or(&self.vm_setting.include_path)
    }

    /// An INI setting of the engine or of an extension.
    pub(super) fn read_any_ini_value(&self, option_name: &str) -> Option<PhpString> {
        self.ini_store.read_value(option_name)
    }

    /// Whether a boolean INI setting is on, read as php-src's
    /// `zend_ini_parse_bool()` does ("1", "on", "yes", "true").
    pub(super) fn is_ini_flag_on(&self, option_name: &str) -> bool {
        self.ini_store
            .read_value(option_name)
            .is_some_and(|setting_value| {
                let setting_text = setting_value.convert_to_lossy_text();
                let setting_text = setting_text.trim();
                ["true", "yes", "on"]
                    .iter()
                    .any(|true_word| setting_text.eq_ignore_ascii_case(true_word))
                    || setting_text
                        .split(|setting_char: char| !setting_char.is_ascii_digit())
                        .next()
                        .and_then(|digit_text| digit_text.parse::<i64>().ok())
                        .is_some_and(|setting_int| setting_int != 0)
            })
    }

    /// Changes an INI setting of the engine or of an extension; returns
    /// the old value, `None` when nothing owns the setting.
    pub(super) fn write_any_ini_value(
        &mut self,
        option_name: &str,
        new_value: &PhpString,
    ) -> Option<PhpString> {
        let old_value = self.ini_store.read_value(option_name)?;
        self.ini_store.store_value(option_name, new_value.clone());
        self.follow_ini_value(option_name, &new_value.convert_to_lossy_text());
        Some(old_value)
    }

    /// Makes the engine follow a setting it reads while it runs.
    fn follow_ini_value(&mut self, option_name: &str, new_text: &str) {
        if option_name == "memory_limit" {
            // The check accepted it: it is above what the request uses.
            let _ = nphp_runtime::allocation_counter::change_memory_limit(
                self.read_memory_limit_setting(),
            );
            return;
        }
        if option_name == "max_execution_time" {
            // php-src's `OnUpdateTimeout()`: the new limit counts from now.
            crate::execution_timer::arm_execution_timer(parse_c_int(new_text));
            return;
        }
        if option_name == "zend.enable_gc" {
            nphp_runtime::cycle_collector::set_collector_enabled(
                self.is_ini_flag_on("zend.enable_gc"),
            );
            return;
        }
        if matches!(option_name, "precision" | "serialize_precision") {
            let mut vm_setting = self.vm_setting.clone();
            vm_setting.runtime_setting = self.runtime_setting;
            vm_setting.apply_followed_setting(option_name, new_text);
            self.runtime_setting = vm_setting.runtime_setting;
            return;
        }
        if !matches!(
            option_name,
            "error_reporting" | "display_errors" | "include_path"
        ) {
            return;
        }
        let mut vm_setting = self.vm_setting.clone();
        vm_setting.apply_followed_setting(option_name, new_text);
        match option_name {
            "error_reporting" => {
                self.engine_state.error_reporting = if new_text.trim().is_empty() {
                    crate::error_output::E_ALL
                } else {
                    parse_c_int(new_text)
                }
            }
            "display_errors" => self.engine_state.error_display = Some(vm_setting.error_display),
            "include_path" => self.engine_state.include_path = Some(new_text.to_string()),
            _ => {}
        }
    }
}

/// C's `atoi()`: what PHP's `error_reporting` setting reads.
fn parse_c_int(value_text: &str) -> i64 {
    let trimmed_text = value_text.trim_start();
    let (sign_value, digit_text) = match trimmed_text.as_bytes().first() {
        Some(b'-') => (-1, &trimmed_text[1..]),
        Some(b'+') => (1, &trimmed_text[1..]),
        _ => (1, trimmed_text),
    };
    let digit_count = digit_text
        .bytes()
        .take_while(|digit_byte| digit_byte.is_ascii_digit())
        .count();
    let parsed_value = digit_text[..digit_count].parse::<i64>().unwrap_or(0);
    i64::from((sign_value * parsed_value) as i32)
}

/// Whether [`ScriptRunner::call_engine_function`] runs this built-in.
pub(super) fn is_engine_function(builtin_function: BuiltinFunction) -> bool {
    matches!(
        builtin_function,
        BuiltinFunction::SetErrorHandler
            | BuiltinFunction::RestoreErrorHandler
            | BuiltinFunction::GetErrorHandler
            | BuiltinFunction::SetExceptionHandler
            | BuiltinFunction::RestoreExceptionHandler
            | BuiltinFunction::GetExceptionHandler
            | BuiltinFunction::TriggerError
            | BuiltinFunction::ErrorReporting
            | BuiltinFunction::ErrorGetLast
            | BuiltinFunction::ErrorClearLast
            | BuiltinFunction::RegisterShutdownFunction
            | BuiltinFunction::ObStart
            | BuiltinFunction::ObGetContents
            | BuiltinFunction::ObGetLength
            | BuiltinFunction::ObGetLevel
            | BuiltinFunction::ObGetClean
            | BuiltinFunction::ObGetFlush
            | BuiltinFunction::ObEndClean
            | BuiltinFunction::ObEndFlush
            | BuiltinFunction::ObClean
            | BuiltinFunction::ObFlush
            | BuiltinFunction::Flush
            | BuiltinFunction::ObImplicitFlush
            | BuiltinFunction::HeaderRegisterCallback
            | BuiltinFunction::ObListHandlers
            | BuiltinFunction::ObGetStatus
            | BuiltinFunction::IniGet
            | BuiltinFunction::IniSet
    )
}

/// Why a value isn't a callback, as PHP words it.
pub(super) fn describe_invalid_callback(callback_value: &PhpValue) -> String {
    match callback_value {
        PhpValue::String(callback_name) => {
            let name_text = callback_name.convert_to_lossy_text();
            if name_text.contains("::") {
                format!(
                    "class \"{}\" not found",
                    name_text.split("::").next().unwrap_or("")
                )
            } else {
                format!("function \"{name_text}\" not found or invalid function name")
            }
        }
        PhpValue::Array(_) => "array callback must have exactly two members".to_string(),
        _ => "no array or string given".to_string(),
    }
}

/// php-src's `zend_objects_store_mark_destructed()`: after a fatal error
/// no destructor runs, not even for the objects already waiting for theirs.
fn mark_objects_destructed() {
    use nphp_runtime::php_object::{
        find_live_object, get_object_id_limit, take_pending_destructor_items,
    };
    for object_id in 1..get_object_id_limit() {
        if let Some(object_handle) = find_live_object(object_id) {
            object_handle.mark_destructed();
        }
    }
    for pending_handle in take_pending_destructor_items() {
        pending_handle.mark_destructed();
    }
}

/// php-src's `PHP_OUTPUT_HANDLER_INITBUF_SIZE()`: a buffer's first
/// allocation for a chunk size (rounded up to 4 KiB), and how much it
/// grows by.
fn compute_initial_size(chunk_size: usize) -> usize {
    if chunk_size > 0 {
        chunk_size.div_ceil(OUTPUT_ALIGN_SIZE) * OUTPUT_ALIGN_SIZE
    } else {
        OUTPUT_DEFAULT_SIZE
    }
}

/// An output callback's name, as `ob_get_status()` and
/// `ob_list_handlers()` show it (php-src's `zend_get_callable_name()`).
fn describe_output_handler(callback_value: &PhpValue) -> String {
    match callback_value.resolve_reference() {
        PhpValue::String(callable_text) => callable_text.convert_to_lossy_text(),
        PhpValue::Array(pair_array) => {
            let class_text = match pair_array
                .get_value(&ArrayKey::Int(0))
                .map(PhpValue::resolve_reference)
            {
                Some(PhpValue::Object(object_handle)) => object_handle.get_display_class_name(),
                Some(PhpValue::String(class_text)) => class_text.convert_to_lossy_text(),
                _ => String::new(),
            };
            let method_text = match pair_array
                .get_value(&ArrayKey::Int(1))
                .map(PhpValue::resolve_reference)
            {
                Some(PhpValue::String(method_text)) => method_text.convert_to_lossy_text(),
                _ => String::new(),
            };
            format!("{class_text}::{method_text}")
        }
        PhpValue::Object(object_handle) => {
            match super::closure_operation::read_closure_data(&object_handle) {
                Some(closure_payload) => {
                    super::closure_operation::downcast_closure(&closure_payload)
                        .function_label
                        .to_string()
                }
                None => format!("{}::__invoke", object_handle.get_display_class_name()),
            }
        }
        _ => "???".to_string(),
    }
}

/// One buffer's entry in `ob_get_status()`.
fn create_buffer_status(output_buffer: &OutputBuffer, buffer_level: usize) -> PhpValue {
    let mut status_array = PhpArray::create_empty();
    let entry_items: [(&str, PhpValue); 7] = [
        ("name", PhpValue::from(output_buffer.handler_name.as_str())),
        (
            "type",
            PhpValue::Int(output_buffer.status_flags & OUTPUT_HANDLER_USER),
        ),
        ("flags", PhpValue::Int(output_buffer.status_flags)),
        ("level", PhpValue::Int(buffer_level as i64)),
        ("chunk_size", PhpValue::Int(output_buffer.chunk_size as i64)),
        (
            "buffer_size",
            PhpValue::Int(output_buffer.buffer_size as i64),
        ),
        (
            "buffer_used",
            PhpValue::Int(output_buffer.content_bytes.len() as i64),
        ),
    ];
    for (entry_key, entry_value) in entry_items {
        status_array.set_value(ArrayKey::from(entry_key), entry_value);
    }
    PhpValue::Array(status_array)
}
