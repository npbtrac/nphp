//! Running other programs: `exec()`, `system()`, `passthru()`,
//! `shell_exec()` (and the backtick operator, which the compiler turns
//! into a `shell_exec()` call), `escapeshellarg()`, `escapeshellcmd()`
//! and `proc_nice()` (php-src's `exec.c`); `proc_open()` and the
//! "process" resource (`proc_open.c`); `popen()` and `pclose()`
//! (`file.c`).
//!
//! Children are started as PHP starts them on Linux: `posix_spawn(3)` of
//! `/bin/sh -c` for a command string (glibc's `popen(3)` adds `--`), or of
//! the program itself for a `proc_open()` command array. Their pipes are
//! streams (`php_stream::create_pipe_stream`), so the stream functions
//! and `stream_select()` work on them.

use std::cell::{Cell, RefCell};
use std::ffi::{CString, c_char, c_int};
use std::io;
use std::rc::Rc;

use nphp_ext_api::php_stream::{self, PhpStream, StreamOpenFlag};
use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpString,
    PhpValue, ResourceHandle, make_string_value,
};

use crate::misc_function::prepare_ctype_locale;

/// The type name of a `proc_open()` resource.
const PROCESS_RESOURCE_TYPE: &str = "process";

/// php-src's `EXEC_INPUT_BUF`: how much `exec()` reads per line at most.
const EXEC_INPUT_SIZE: usize = 4096;

unsafe extern "C" {
    static mut environ: *const *mut c_char;
    fn mblen(text_pointer: *const c_char, byte_count: usize) -> c_int;
}

/// php-src's `php_process_handle`: what a "process" resource holds.
struct ProcessHandle {
    command_text: PhpString,
    child_process: libc::pid_t,
    /// The parent ends of the pipes, which close with the process.
    pipe_items: RefCell<Vec<ResourceHandle>>,
    /// php-src's `cached_exit_wait_status_value`: the status of a child
    /// that exited, which `waitpid()` gives only once.
    cached_wait_status: Cell<Option<c_int>>,
    /// `proc_close()` ran: the child is waited for.
    is_closed: Cell<bool>,
}

/// php-src's `proc_open_rsrc_dtor()` without `FG(pclose_wait)`: the
/// resource was freed, so the pipes close and the child isn't waited for.
impl Drop for ProcessHandle {
    fn drop(&mut self) {
        for pipe_resource in self.pipe_items.take() {
            pipe_resource.close_resource();
        }
        if !self.is_closed.get() {
            let mut wait_status = 0;
            wait_for_process(self, &mut wait_status, libc::WNOHANG);
        }
    }
}

/// One entry of `proc_open()`'s `$descriptor_spec` (php-src's
/// `descriptorspec_item`).
struct ChildDescriptor {
    /// The descriptor number in the child.
    child_index: i32,
    /// What the child gets (moved to `child_index` there).
    child_end: i32,
    /// For a pipe, pseudo-terminal or socket: what the parent keeps.
    parent_end: Option<i32>,
    /// The parent end's stream mode, and its stream type.
    parent_mode: &'static [u8],
    stream_type: &'static str,
}

/// `exec(string $command, &$output = null, &$result_code = null): string|false`
pub fn run_exec(native_context: &mut dyn NativeContext) -> NativeResult {
    let command_text = read_command_argument(native_context, "command")?;
    let has_output = native_context.is_argument_passed(1);
    let mut output_array = None;
    if has_output {
        output_array = Some(match native_context.read_argument(1).resolve_reference() {
            PhpValue::Array(output_array) => output_array,
            _ => PhpArray::create_empty(),
        });
    }
    let (return_value, close_status) = run_shell_command(
        native_context,
        &command_text,
        if has_output {
            ExecMode::CollectLines
        } else {
            ExecMode::ReturnLast
        },
        output_array.as_mut(),
    );
    if let Some(output_array) = output_array {
        native_context.write_reference_argument(1, PhpValue::Array(output_array));
    }
    if native_context.is_argument_passed(2) {
        native_context.write_reference_argument(2, PhpValue::Int(close_status));
    }
    Ok(return_value)
}

/// `system(string $command, &$result_code = null): string|false`
pub fn run_system(native_context: &mut dyn NativeContext) -> NativeResult {
    run_printing_command(native_context, ExecMode::PrintLines)
}

/// `passthru(string $command, &$result_code = null): ?false`
pub fn run_passthru(native_context: &mut dyn NativeContext) -> NativeResult {
    run_printing_command(native_context, ExecMode::PrintRaw)
}

/// `shell_exec(string $command): string|false|null`, and the backtick
/// operator.
pub fn run_shell_exec(native_context: &mut dyn NativeContext) -> NativeResult {
    let command_text = read_command_argument(native_context, "command")?;
    native_context.flush_standard_output();
    let Ok((parent_end, child_process)) = open_command_pipe(command_text.get_byte_slice(), true)
    else {
        native_context.report_warning(&format!(
            "Unable to execute '{}'",
            String::from_utf8_lossy(command_text.get_byte_slice())
        ));
        return Ok(PhpValue::Bool(false));
    };
    let pipe_resource =
        php_stream::create_pipe_stream(parent_end, b"rb", Some(child_process), "STDIO");
    let output_bytes = match PhpStream::find_resource_stream(&pipe_resource) {
        Some(php_stream) => php_stream.read_remaining(native_context, None),
        None => Vec::new(),
    };
    php_stream::close_pipe_stream(native_context, &pipe_resource);
    Ok(if output_bytes.is_empty() {
        PhpValue::Null
    } else {
        make_string_value(&output_bytes)
    })
}

/// `escapeshellcmd(string $command): string` (php-src's
/// `php_escape_shell_cmd()`): shell metacharacters get a backslash, and
/// quotes too unless they come in pairs. Bytes that aren't a character of
/// the locale (UTF-8) are dropped.
pub fn run_escapeshellcmd(native_context: &mut dyn NativeContext) -> NativeResult {
    let command_text = read_command_argument_unchecked(native_context, "command")?;
    Ok(make_string_value(&escape_shell_command(
        command_text.get_byte_slice(),
    )?))
}

/// php-src's `php_escape_shell_cmd()`, for `escapeshellcmd()` and
/// `mail()`'s extra parameters.
pub(crate) fn escape_shell_command(command_bytes: &[u8]) -> Result<Vec<u8>, NativeError> {
    if command_bytes.is_empty() {
        return Ok(Vec::new());
    }
    let max_length = get_command_max_length();
    if command_bytes.len() > max_length.saturating_sub(3) {
        return Err(NativeError::create_value_error(format!(
            "Command exceeds the allowed length of {max_length} bytes"
        )));
    }
    prepare_ctype_locale();
    let mut escaped_bytes = Vec::with_capacity(command_bytes.len() * 2);
    let mut pending_quote: Option<u8> = None;
    let mut byte_index = 0;
    while byte_index < command_bytes.len() {
        let char_length = measure_locale_char(&command_bytes[byte_index..]);
        if char_length < 0 {
            byte_index += 1;
            continue;
        }
        if char_length > 1 {
            let char_end = byte_index + char_length as usize;
            escaped_bytes.extend_from_slice(&command_bytes[byte_index..char_end]);
            byte_index = char_end;
            continue;
        }
        let current_byte = command_bytes[byte_index];
        match current_byte {
            b'"' | b'\'' => {
                // A quote with its pair later stays; so does the pair.
                if pending_quote.is_none()
                    && command_bytes[byte_index + 1..].contains(&current_byte)
                {
                    pending_quote = Some(current_byte);
                } else if pending_quote == Some(current_byte) {
                    pending_quote = None;
                } else {
                    escaped_bytes.push(b'\\');
                }
                escaped_bytes.push(current_byte);
            }
            b'#' | b'&' | b';' | b'`' | b'|' | b'*' | b'?' | b'~' | b'<' | b'>' | b'^' | b'('
            | b')' | b'[' | b']' | b'{' | b'}' | b'$' | b'\\' | b'\n' | b'\xff' => {
                escaped_bytes.push(b'\\');
                escaped_bytes.push(current_byte);
            }
            _ => escaped_bytes.push(current_byte),
        }
        byte_index += 1;
    }
    if escaped_bytes.len() > max_length + 1 {
        return Err(NativeError::create_value_error(format!(
            "Escaped command exceeds the allowed length of {max_length} bytes"
        )));
    }
    Ok(escaped_bytes)
}

/// `escapeshellarg(string $arg): string` (php-src's
/// `php_escape_shell_arg()`): the argument in single quotes, each `'` as
/// `'\''`.
pub fn run_escapeshellarg(native_context: &mut dyn NativeContext) -> NativeResult {
    let argument_text = read_command_argument_unchecked(native_context, "arg")?;
    let argument_bytes = argument_text.get_byte_slice();
    let max_length = get_command_max_length();
    if argument_bytes.len() > max_length.saturating_sub(3) {
        return Err(NativeError::create_value_error(format!(
            "Argument exceeds the allowed length of {max_length} bytes"
        )));
    }
    prepare_ctype_locale();
    let mut escaped_bytes = Vec::with_capacity(argument_bytes.len() + 2);
    escaped_bytes.push(b'\'');
    let mut byte_index = 0;
    while byte_index < argument_bytes.len() {
        let char_length = measure_locale_char(&argument_bytes[byte_index..]);
        if char_length < 0 {
            byte_index += 1;
            continue;
        }
        if char_length > 1 {
            let char_end = byte_index + char_length as usize;
            escaped_bytes.extend_from_slice(&argument_bytes[byte_index..char_end]);
            byte_index = char_end;
            continue;
        }
        if argument_bytes[byte_index] == b'\'' {
            escaped_bytes.extend_from_slice(b"'\\'");
        }
        escaped_bytes.push(argument_bytes[byte_index]);
        byte_index += 1;
    }
    escaped_bytes.push(b'\'');
    if escaped_bytes.len() > max_length + 1 {
        return Err(NativeError::create_value_error(format!(
            "Escaped argument exceeds the allowed length of {max_length} bytes"
        )));
    }
    Ok(make_string_value(&escaped_bytes))
}

/// `proc_nice(int $priority): bool`
pub fn run_proc_nice(native_context: &mut dyn NativeContext) -> NativeResult {
    let priority_change = native_context.read_int_argument(0);
    // SAFETY: errno is this thread's; nice only changes this process's
    // priority.
    let has_failed = unsafe {
        *libc::__errno_location() = 0;
        libc::nice(priority_change as c_int);
        *libc::__errno_location() != 0
    };
    if has_failed {
        native_context
            .report_warning("Only a super user may attempt to increase the priority of a process");
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Bool(true))
}

/// `popen(string $command, string $mode)`: a stream to the command's
/// standard input or from its standard output.
pub fn run_popen(native_context: &mut dyn NativeContext) -> NativeResult {
    let command_text = read_command_argument_unchecked(native_context, "command")?;
    let mode_text = native_context.read_string_argument(1);
    let mode_bytes = mode_text.get_byte_slice();
    let mut posix_mode = mode_bytes.to_vec();
    if let Some(binary_index) = posix_mode.iter().position(|mode_byte| *mode_byte == b'b') {
        posix_mode.remove(binary_index);
    }
    if !matches!(posix_mode.as_slice(), b"r" | b"w" | b"rb" | b"wb") {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "mode",
            "must be one of \"r\", \"rb\", \"w\", or \"wb\"",
        ));
    }
    native_context.flush_standard_output();
    // glibc's `popen()` knows "r" and "w" only: a second "b" is invalid.
    let pipe_result = if posix_mode.len() == 1 {
        open_command_pipe(command_text.get_byte_slice(), posix_mode[0] == b'r')
    } else {
        Err(io::Error::from_raw_os_error(libc::EINVAL))
    };
    match pipe_result {
        Ok((parent_end, child_process)) => Ok(PhpValue::Resource(php_stream::create_pipe_stream(
            parent_end,
            mode_bytes,
            Some(child_process),
            "STDIO",
        ))),
        Err(io_error) => {
            let mut shown_bytes = command_text.get_byte_slice().to_vec();
            shown_bytes.push(b',');
            shown_bytes.extend_from_slice(&posix_mode);
            php_stream::report_path_warning(
                native_context,
                &shown_bytes,
                &php_stream::describe_io_error(&io_error),
            );
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `pclose($handle): int`: closes the stream; for a `popen()` stream,
/// after its command ended, with the command's exit status.
pub fn run_pclose(native_context: &mut dyn NativeContext) -> NativeResult {
    let (resource_handle, php_stream) =
        php_stream::read_stream_argument(native_context, 0, "handle")?;
    if php_stream.is_fclose_refused() {
        native_context
            .report_warning("cannot close the provided stream, as it must not be manually closed");
        return Ok(PhpValue::Int(-1));
    }
    drop(php_stream);
    Ok(PhpValue::Int(php_stream::close_pipe_stream(
        native_context,
        &resource_handle,
    )))
}

/// `proc_open(array|string $command, array $descriptor_spec, &$pipes,
/// ?string $cwd = null, ?array $env_vars = null, ?array $options = null)`.
/// `$options` only matter on Windows.
pub fn run_proc_open(native_context: &mut dyn NativeContext) -> NativeResult {
    let command_value = native_context.read_argument(0).resolve_reference();
    let (command_text, argument_items) = match &command_value {
        PhpValue::Array(command_array) => {
            if command_array.is_empty() {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    1,
                    "command",
                    "must not be empty",
                ));
            }
            let mut argument_items = Vec::new();
            for (_, element_value) in command_array.iterate_entry_items() {
                let element_text =
                    native_context.convert_to_string(&element_value.resolve_reference())?;
                if argument_items.is_empty() && element_text.is_empty() {
                    return Err(NativeError::create_value_error(
                        "First element must contain a non-empty program name",
                    ));
                }
                if element_text.get_byte_slice().contains(&0) {
                    return Err(NativeError::create_value_error(format!(
                        "Command array element {} contains a null byte",
                        argument_items.len() + 1
                    )));
                }
                argument_items.push(element_text);
            }
            (argument_items[0].clone(), Some(argument_items))
        }
        _ => (native_context.read_string_argument(0), None),
    };
    let working_directory = native_context
        .read_optional_string_argument(3)
        .map(|directory_text| make_c_string(directory_text.get_byte_slice()));
    let environment_items = match native_context.read_argument(4).resolve_reference() {
        PhpValue::Array(environment_array) => {
            Some(build_environment_items(native_context, &environment_array)?)
        }
        _ => None,
    };
    let descriptor_spec = native_context.read_array_argument(1);
    let mut descriptor_items: Vec<ChildDescriptor> = Vec::new();
    let mut pty_pair: Option<(i32, i32)> = None;
    let setup_result = set_up_descriptor_items(
        native_context,
        &descriptor_spec,
        &mut descriptor_items,
        &mut pty_pair,
    );
    let spawn_result = match setup_result {
        Ok(true) => {
            native_context.flush_standard_output();
            spawn_child_process(
                &descriptor_items,
                command_text.get_byte_slice(),
                argument_items.as_deref(),
                working_directory.as_ref(),
                environment_items.as_deref(),
            )
            .map_err(|warning_text| {
                native_context.report_warning(&warning_text);
                None
            })
        }
        Ok(false) => Err(None),
        Err(native_error) => Err(Some(native_error)),
    };
    if let Some((master_end, slave_end)) = pty_pair {
        close_descriptor_pair(master_end, slave_end);
    }
    let child_process = match spawn_result {
        Ok(child_process) => child_process,
        Err(failure_reason) => {
            for descriptor_item in &descriptor_items {
                close_child_descriptor(descriptor_item, true);
            }
            return match failure_reason {
                Some(native_error) => Err(native_error),
                None => Ok(PhpValue::Bool(false)),
            };
        }
    };
    let mut pipe_array = PhpArray::create_empty();
    let mut pipe_items = Vec::new();
    for descriptor_item in &descriptor_items {
        close_child_descriptor(descriptor_item, false);
        if let Some(parent_end) = descriptor_item.parent_end {
            let pipe_resource = php_stream::create_pipe_stream(
                parent_end,
                descriptor_item.parent_mode,
                None,
                descriptor_item.stream_type,
            );
            pipe_array.set_value(
                ArrayKey::Int(i64::from(descriptor_item.child_index)),
                PhpValue::Resource(pipe_resource.clone()),
            );
            pipe_items.push(pipe_resource);
        }
    }
    native_context.write_reference_argument(2, PhpValue::Array(pipe_array));
    let process_handle = ProcessHandle {
        command_text,
        child_process,
        pipe_items: RefCell::new(pipe_items),
        cached_wait_status: Cell::new(None),
        is_closed: Cell::new(false),
    };
    Ok(PhpValue::Resource(ResourceHandle::create_resource(
        PROCESS_RESOURCE_TYPE,
        Rc::new(process_handle),
    )))
}

/// `proc_close($process): int`: closes the pipes, waits for the child and
/// gives its exit status.
pub fn run_proc_close(native_context: &mut dyn NativeContext) -> NativeResult {
    let (resource_handle, process_handle) = read_process_argument(native_context)?;
    let pipe_items = process_handle.pipe_items.take();
    for pipe_resource in &pipe_items {
        php_stream::close_stream_resource(native_context, pipe_resource);
    }
    let mut wait_status = 0;
    let close_status = loop {
        let waited_process = wait_for_process(&process_handle, &mut wait_status, 0);
        if waited_process == -1 && io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
            continue;
        }
        if waited_process <= 0 {
            break -1;
        }
        break php_stream::convert_wait_status(wait_status);
    };
    process_handle.is_closed.set(true);
    resource_handle.close_resource();
    Ok(PhpValue::Int(close_status))
}

/// `proc_get_status($process): array`
pub fn run_proc_get_status(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, process_handle) = read_process_argument(native_context)?;
    let mut status_array = PhpArray::create_empty();
    let mut set_entry = |entry_name: &str, entry_value: PhpValue| {
        status_array.set_value(ArrayKey::String(entry_name.as_bytes().into()), entry_value);
    };
    set_entry(
        "command",
        PhpValue::String(process_handle.command_text.clone()),
    );
    set_entry(
        "pid",
        PhpValue::Int(i64::from(process_handle.child_process)),
    );
    let mut wait_status = 0;
    let waited_process = wait_for_process(
        &process_handle,
        &mut wait_status,
        libc::WNOHANG | libc::WUNTRACED,
    );
    let (mut is_running, mut is_signaled, mut is_stopped) = (true, false, false);
    let (mut exit_code, mut term_signal, mut stop_signal) = (-1, 0, 0);
    if waited_process == process_handle.child_process {
        if libc::WIFEXITED(wait_status) {
            is_running = false;
            exit_code = libc::WEXITSTATUS(wait_status);
        }
        if libc::WIFSIGNALED(wait_status) {
            is_running = false;
            is_signaled = true;
            term_signal = libc::WTERMSIG(wait_status);
        }
        if libc::WIFSTOPPED(wait_status) {
            is_stopped = true;
            stop_signal = libc::WSTOPSIG(wait_status);
        }
    } else if waited_process == -1 {
        is_running = false;
    }
    set_entry(
        "cached",
        PhpValue::Bool(process_handle.cached_wait_status.get().is_some()),
    );
    set_entry("running", PhpValue::Bool(is_running));
    set_entry("signaled", PhpValue::Bool(is_signaled));
    set_entry("stopped", PhpValue::Bool(is_stopped));
    set_entry("exitcode", PhpValue::Int(i64::from(exit_code)));
    set_entry("termsig", PhpValue::Int(i64::from(term_signal)));
    set_entry("stopsig", PhpValue::Int(i64::from(stop_signal)));
    Ok(PhpValue::Array(status_array))
}

/// `proc_terminate($process, int $signal = 15): bool`
pub fn run_proc_terminate(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, process_handle) = read_process_argument(native_context)?;
    let signal_number = native_context.read_int_argument(1);
    // SAFETY: kill only sends the signal to our child.
    let kill_result = unsafe { libc::kill(process_handle.child_process, signal_number as c_int) };
    Ok(PhpValue::Bool(kill_result == 0))
}

/// What `php_exec()` does with the command's output (its `type`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum ExecMode {
    /// `exec()` without `$output`: only the last line is kept.
    ReturnLast,
    /// `system()`: each line is printed as it comes.
    PrintLines,
    /// `exec()` with `$output`: the lines go into the array.
    CollectLines,
    /// `passthru()`: the raw output is printed.
    PrintRaw,
}

/// `system()` and `passthru()`.
fn run_printing_command(
    native_context: &mut dyn NativeContext,
    exec_mode: ExecMode,
) -> NativeResult {
    let command_text = read_command_argument(native_context, "command")?;
    let (return_value, close_status) =
        run_shell_command(native_context, &command_text, exec_mode, None);
    if native_context.is_argument_passed(1) {
        native_context.write_reference_argument(1, PhpValue::Int(close_status));
    }
    Ok(return_value)
}

/// php-src's `php_exec()`: the return value and the exit status.
fn run_shell_command(
    native_context: &mut dyn NativeContext,
    command_text: &PhpString,
    exec_mode: ExecMode,
    mut output_array: Option<&mut PhpArray>,
) -> (PhpValue, i64) {
    native_context.flush_standard_output();
    let Ok((parent_end, child_process)) = open_command_pipe(command_text.get_byte_slice(), true)
    else {
        native_context.report_warning(&format!(
            "Unable to fork [{}]",
            String::from_utf8_lossy(command_text.get_byte_slice())
        ));
        return (PhpValue::Bool(false), -1);
    };
    let pipe_resource =
        php_stream::create_pipe_stream(parent_end, b"rb", Some(child_process), "STDIO");
    let Some(php_stream) = PhpStream::find_resource_stream(&pipe_resource) else {
        return (PhpValue::Bool(false), -1);
    };
    let mut return_value = PhpValue::Null;
    if exec_mode == ExecMode::PrintRaw {
        loop {
            match php_stream.read_bytes(native_context, EXEC_INPUT_SIZE) {
                Some(chunk_bytes) if !chunk_bytes.is_empty() => {
                    native_context.write_output(&chunk_bytes);
                }
                _ => break,
            }
        }
    } else {
        let mut line_bytes = Vec::new();
        let mut last_line: Option<Vec<u8>> = None;
        while let Some(chunk_bytes) = php_stream.read_line(native_context, Some(EXEC_INPUT_SIZE)) {
            line_bytes.extend_from_slice(&chunk_bytes);
            if chunk_bytes.last() != Some(&b'\n') && !php_stream.is_at_end(native_context) {
                continue;
            }
            handle_output_line(
                native_context,
                exec_mode,
                output_array.as_deref_mut(),
                &line_bytes,
            );
            last_line = Some(std::mem::take(&mut line_bytes));
        }
        if !line_bytes.is_empty() {
            handle_output_line(native_context, exec_mode, output_array, &line_bytes);
            last_line = Some(line_bytes);
        }
        let last_line = last_line.unwrap_or_default();
        return_value = make_string_value(strip_trailing_space(&last_line));
    }
    drop(php_stream);
    let close_status = php_stream::close_pipe_stream(native_context, &pipe_resource);
    (return_value, close_status)
}

/// php-src's `handle_line()`.
fn handle_output_line(
    native_context: &mut dyn NativeContext,
    exec_mode: ExecMode,
    output_array: Option<&mut PhpArray>,
    line_bytes: &[u8],
) {
    match exec_mode {
        ExecMode::PrintLines => {
            native_context.write_output(line_bytes);
            native_context.flush_standard_output();
        }
        ExecMode::CollectLines => {
            if let Some(output_array) = output_array {
                let _ =
                    output_array.push_value(make_string_value(strip_trailing_space(line_bytes)));
            }
        }
        _ => {}
    }
}

/// php-src's `strip_trailing_whitespace()` (C's `isspace()`).
fn strip_trailing_space(line_bytes: &[u8]) -> &[u8] {
    let kept_length = line_bytes
        .iter()
        .rposition(|line_byte| {
            !matches!(line_byte, b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r')
        })
        .map_or(0, |last_index| last_index + 1);
    &line_bytes[..kept_length]
}

/// A command argument (`Z_PARAM_PATH`): a `ValueError` when it is empty
/// or has a NUL byte.
fn read_command_argument(
    native_context: &mut dyn NativeContext,
    parameter_name: &str,
) -> Result<PhpString, NativeError> {
    let command_text = read_command_argument_unchecked(native_context, parameter_name)?;
    if command_text.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            parameter_name,
            "must not be empty",
        ));
    }
    Ok(command_text)
}

/// A path-like string argument (`Z_PARAM_PATH`): a `ValueError` when it
/// has a NUL byte.
fn read_command_argument_unchecked(
    native_context: &mut dyn NativeContext,
    parameter_name: &str,
) -> Result<PhpString, NativeError> {
    let command_text = native_context.read_string_argument(0);
    if command_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            parameter_name,
            "must not contain any null bytes",
        ));
    }
    Ok(command_text)
}

/// The process of argument 1 (`$process`): a `TypeError` when it isn't
/// an open "process" resource.
fn read_process_argument(
    native_context: &mut dyn NativeContext,
) -> Result<(ResourceHandle, Rc<ProcessHandle>), NativeError> {
    let argument_value = native_context.read_argument(0).resolve_reference();
    let PhpValue::Resource(resource_handle) = argument_value else {
        return Err(php_stream::create_resource_type_error(
            native_context,
            0,
            "process",
            &argument_value,
        ));
    };
    match resource_handle.get_payload::<ProcessHandle>() {
        Some(process_handle) => Ok((resource_handle, process_handle)),
        None => Err(NativeError::create_type_error(format!(
            "{}(): supplied resource is not a valid process resource",
            native_context.get_function_name()
        ))),
    }
}

/// php-src's `waitpid_cached()`.
fn wait_for_process(
    process_handle: &ProcessHandle,
    wait_status: &mut c_int,
    wait_option: c_int,
) -> libc::pid_t {
    if let Some(cached_status) = process_handle.cached_wait_status.get() {
        *wait_status = cached_status;
        return process_handle.child_process;
    }
    // SAFETY: waitpid fills the status of our own child.
    let waited_process =
        unsafe { libc::waitpid(process_handle.child_process, wait_status, wait_option) };
    if waited_process > 0 && libc::WIFEXITED(*wait_status) {
        process_handle.cached_wait_status.set(Some(*wait_status));
    }
    waited_process
}

/// php-src's `cmd_max_len`: the system's longest command line.
fn get_command_max_length() -> usize {
    // SAFETY: sysconf only reads a system setting.
    let max_length = unsafe { libc::sysconf(libc::_SC_ARG_MAX) };
    usize::try_from(max_length).unwrap_or(4096)
}

/// php-src's `php_mblen()`: the length of the locale's character at the
/// start of the bytes, negative when they don't start one.
fn measure_locale_char(remaining_bytes: &[u8]) -> c_int {
    // SAFETY: mblen reads at most `remaining_bytes.len()` bytes.
    unsafe { mblen(remaining_bytes.as_ptr().cast(), remaining_bytes.len()) }
}

/// A C string of the bytes, which end at a NUL byte as in C.
fn make_c_string(text_bytes: &[u8]) -> CString {
    let text_end = text_bytes
        .iter()
        .position(|text_byte| *text_byte == 0)
        .unwrap_or(text_bytes.len());
    CString::new(&text_bytes[..text_end]).unwrap_or_default()
}

/// php-src's `php_array_to_envp()`: `name=value` for a string key, the
/// value alone otherwise; empty values are left out.
fn build_environment_items(
    native_context: &mut dyn NativeContext,
    environment_array: &PhpArray,
) -> Result<Vec<CString>, NativeError> {
    let mut environment_items = Vec::new();
    for (entry_key, entry_value) in environment_array.iterate_entry_items() {
        let value_text = native_context.convert_to_string(&entry_value.resolve_reference())?;
        if value_text.is_empty() {
            continue;
        }
        let mut entry_bytes = Vec::new();
        if let ArrayKey::String(key_text) = &entry_key
            && !key_text.is_empty()
        {
            entry_bytes.extend_from_slice(key_text.get_byte_slice());
            entry_bytes.push(b'=');
        }
        entry_bytes.extend_from_slice(value_text.get_byte_slice());
        environment_items.push(make_c_string(&entry_bytes));
    }
    Ok(environment_items)
}

/// Walks `$descriptor_spec` (php-src's loop in `proc_open()`): `Ok(false)`
/// after a warning, `Err` for an exception. The descriptors made so far
/// stay in `descriptor_items`, for the caller to close.
fn set_up_descriptor_items(
    native_context: &mut dyn NativeContext,
    descriptor_spec: &PhpArray,
    descriptor_items: &mut Vec<ChildDescriptor>,
    pty_pair: &mut Option<(i32, i32)>,
) -> Result<bool, NativeError> {
    for (entry_key, entry_value) in descriptor_spec.iterate_entry_items() {
        let ArrayKey::Int(child_index) = entry_key else {
            return Err(native_context.create_argument_error(
                "ValueError",
                2,
                "descriptor_spec",
                "must be an integer indexed array",
            ));
        };
        let child_index = child_index as i32;
        let descriptor_item = match entry_value.resolve_reference() {
            PhpValue::Resource(resource_handle) => {
                set_up_stream_descriptor(native_context, &resource_handle, descriptor_items.len())?
            }
            PhpValue::Array(spec_array) => set_up_array_descriptor(
                native_context,
                &spec_array,
                descriptor_items,
                child_index,
                pty_pair,
            )?,
            _ => {
                return Err(native_context.create_argument_error(
                    "ValueError",
                    2,
                    "descriptor_spec",
                    "must only contain arrays and streams",
                ));
            }
        };
        let Some(mut descriptor_item) = descriptor_item else {
            return Ok(false);
        };
        descriptor_item.child_index = child_index;
        descriptor_items.push(descriptor_item);
    }
    Ok(true)
}

/// A stream given in `$descriptor_spec` (php-src's
/// `set_proc_descriptor_from_resource()`): the child gets a copy of its
/// descriptor.
fn set_up_stream_descriptor(
    native_context: &mut dyn NativeContext,
    resource_handle: &ResourceHandle,
    descriptor_number: usize,
) -> Result<Option<ChildDescriptor>, NativeError> {
    let Some(php_stream) = PhpStream::find_resource_stream(resource_handle) else {
        return Err(NativeError::create_type_error(format!(
            "{}(): supplied resource is not a valid stream resource",
            native_context.get_function_name()
        )));
    };
    let Some(file_descriptor) = php_stream.cast_to_descriptor(native_context, false, false) else {
        return Ok(None);
    };
    Ok(
        duplicate_descriptor(native_context, file_descriptor, descriptor_number as i64)
            .map(make_standard_descriptor),
    )
}

/// An array in `$descriptor_spec` (php-src's
/// `set_proc_descriptor_from_array()`).
fn set_up_array_descriptor(
    native_context: &mut dyn NativeContext,
    spec_array: &PhpArray,
    descriptor_items: &[ChildDescriptor],
    child_index: i32,
    pty_pair: &mut Option<(i32, i32)>,
) -> Result<Option<ChildDescriptor>, NativeError> {
    let spec_kind = read_spec_string(native_context, spec_array, 0, "handle qualifier")?;
    match spec_kind.get_byte_slice() {
        b"pipe" => {
            let pipe_mode =
                read_spec_string(native_context, spec_array, 1, "mode parameter for 'pipe'")?;
            let mut pipe_ends = [0; 2];
            // SAFETY: pipe fills the two descriptors.
            if unsafe { libc::pipe(pipe_ends.as_mut_ptr()) } != 0 {
                let io_error = io::Error::last_os_error();
                native_context.report_warning(&format!(
                    "Unable to create pipe {}",
                    php_stream::describe_io_error(&io_error)
                ));
                return Ok(None);
            }
            let is_child_reading = !pipe_mode.get_byte_slice().starts_with(b"w");
            let (parent_end, child_end, parent_mode) = if is_child_reading {
                (pipe_ends[1], pipe_ends[0], b"w".as_slice())
            } else {
                (pipe_ends[0], pipe_ends[1], b"r".as_slice())
            };
            set_close_on_exec(parent_end);
            Ok(Some(ChildDescriptor {
                child_index,
                child_end,
                parent_end: Some(parent_end),
                parent_mode,
                stream_type: "STDIO",
            }))
        }
        b"socket" => {
            let mut socket_ends = [0; 2];
            // SAFETY: socketpair fills the two descriptors.
            if unsafe {
                libc::socketpair(
                    libc::AF_UNIX,
                    libc::SOCK_STREAM,
                    0,
                    socket_ends.as_mut_ptr(),
                )
            } != 0
            {
                let io_error = io::Error::last_os_error();
                native_context.report_warning(&format!(
                    "Unable to create socket pair: {}",
                    php_stream::describe_io_error(&io_error)
                ));
                return Ok(None);
            }
            set_close_on_exec(socket_ends[0]);
            Ok(Some(ChildDescriptor {
                child_index,
                child_end: socket_ends[1],
                parent_end: Some(socket_ends[0]),
                parent_mode: b"r+",
                stream_type: "generic_socket",
            }))
        }
        b"file" => {
            let file_path = read_spec_string(
                native_context,
                spec_array,
                1,
                "file name parameter for 'file'",
            )?;
            let file_mode =
                read_spec_string(native_context, spec_array, 2, "mode parameter for 'file'")?;
            let open_flag = StreamOpenFlag {
                use_include_path: false,
                report_errors: true,
                is_for_include: false,
                is_header_only: false,
            };
            let Some(file_resource) = php_stream::open_stream(
                native_context,
                file_path.get_byte_slice(),
                file_mode.get_byte_slice(),
                open_flag,
                None,
            )?
            else {
                return Ok(None);
            };
            let Some(php_stream) = PhpStream::find_resource_stream(&file_resource) else {
                return Ok(None);
            };
            let Some(file_descriptor) = php_stream.cast_to_descriptor(native_context, false, false)
            else {
                return Ok(None);
            };
            // php-src releases the stream and keeps its descriptor: here
            // the child gets a copy and the stream closes.
            // SAFETY: dup only copies the stream's own descriptor.
            let child_end = unsafe { libc::dup(file_descriptor) };
            drop(php_stream);
            php_stream::close_stream_resource(native_context, &file_resource);
            if child_end < 0 {
                return Ok(None);
            }
            Ok(Some(make_standard_descriptor(child_end)))
        }
        b"redirect" => {
            let redirect_target = match spec_array.get_value(&ArrayKey::Int(1)) {
                None => {
                    return Err(NativeError::create_value_error(
                        "Missing redirection target",
                    ));
                }
                Some(target_value) => target_value.resolve_reference(),
            };
            let PhpValue::Int(redirect_target) = redirect_target else {
                return Err(NativeError::create_value_error(format!(
                    "Redirection target must be of type int, {} given",
                    php_stream::describe_value_name(&redirect_target)
                )));
            };
            let redirect_target = redirect_target as i32;
            let found_end = descriptor_items
                .iter()
                .find(|descriptor_item| descriptor_item.child_index == redirect_target)
                .map(|descriptor_item| descriptor_item.child_end);
            let redirect_end = match found_end {
                Some(child_end) => child_end,
                None if (0..=2).contains(&redirect_target) => redirect_target,
                None => {
                    native_context
                        .report_warning(&format!("Redirection target {redirect_target} not found"));
                    return Ok(None);
                }
            };
            Ok(
                duplicate_descriptor(native_context, redirect_end, i64::from(child_index))
                    .map(make_standard_descriptor),
            )
        }
        b"null" => {
            // SAFETY: the path is NUL-terminated.
            let child_end = unsafe { libc::open(c"/dev/null".as_ptr(), libc::O_RDWR) };
            if child_end < 0 {
                let io_error = io::Error::last_os_error();
                native_context.report_warning(&format!(
                    "Failed to open /dev/null: {}",
                    php_stream::describe_io_error(&io_error)
                ));
                return Ok(None);
            }
            Ok(Some(make_standard_descriptor(child_end)))
        }
        b"pty" => {
            let (master_end, slave_end) = match *pty_pair {
                Some(opened_pair) => opened_pair,
                None => {
                    let (mut master_end, mut slave_end) = (-1, -1);
                    // SAFETY: openpty fills the two descriptors.
                    let open_result = unsafe {
                        libc::openpty(
                            &mut master_end,
                            &mut slave_end,
                            std::ptr::null_mut(),
                            std::ptr::null(),
                            std::ptr::null(),
                        )
                    };
                    if open_result != 0 {
                        let io_error = io::Error::last_os_error();
                        native_context.report_warning(&format!(
                            "Could not open PTY (pseudoterminal): {}",
                            php_stream::describe_io_error(&io_error)
                        ));
                        return Ok(None);
                    }
                    *pty_pair = Some((master_end, slave_end));
                    (master_end, slave_end)
                }
            };
            // SAFETY: dup only copies the pseudo-terminal's descriptors.
            let (child_end, parent_end) = unsafe { (libc::dup(slave_end), libc::dup(master_end)) };
            Ok(Some(ChildDescriptor {
                child_index,
                child_end,
                parent_end: Some(parent_end),
                parent_mode: b"r+",
                stream_type: "STDIO",
            }))
        }
        other_kind => {
            native_context.report_warning(&format!(
                "{} is not a valid descriptor spec/mode",
                String::from_utf8_lossy(other_kind)
            ));
            Ok(None)
        }
    }
}

/// php-src's `get_string_parameter()`: a `ValueError` when the entry is
/// missing.
fn read_spec_string(
    native_context: &mut dyn NativeContext,
    spec_array: &PhpArray,
    entry_index: i64,
    parameter_label: &str,
) -> Result<PhpString, NativeError> {
    match spec_array.get_value(&ArrayKey::Int(entry_index)) {
        Some(entry_value) => native_context.convert_to_string(&entry_value.resolve_reference()),
        None => Err(NativeError::create_value_error(format!(
            "Missing {parameter_label}"
        ))),
    }
}

/// A descriptor the child gets as it is, with nothing kept by the parent.
fn make_standard_descriptor(child_end: i32) -> ChildDescriptor {
    ChildDescriptor {
        child_index: 0,
        child_end,
        parent_end: None,
        parent_mode: b"",
        stream_type: "STDIO",
    }
}

/// php-src's `dup_proc_descriptor()`.
fn duplicate_descriptor(
    native_context: &mut dyn NativeContext,
    file_descriptor: i32,
    descriptor_number: i64,
) -> Option<i32> {
    // SAFETY: dup only copies the descriptor.
    let copied_descriptor = unsafe { libc::dup(file_descriptor) };
    if copied_descriptor < 0 {
        let io_error = io::Error::last_os_error();
        native_context.report_warning(&format!(
            "Failed to dup() for descriptor {descriptor_number}: {}",
            php_stream::describe_io_error(&io_error)
        ));
        return None;
    }
    Some(copied_descriptor)
}

/// Closes the child's end (after the spawn, or on failure, the parent's
/// end too: php-src's `close_all_descriptors()`).
fn close_child_descriptor(descriptor_item: &ChildDescriptor, closes_parent_end: bool) {
    // SAFETY: both descriptors belong to this `proc_open()` call.
    unsafe {
        libc::close(descriptor_item.child_end);
        if closes_parent_end && let Some(parent_end) = descriptor_item.parent_end {
            libc::close(parent_end);
        }
    }
}

fn close_descriptor_pair(first_descriptor: i32, second_descriptor: i32) {
    // SAFETY: both descriptors belong to this `proc_open()` call.
    unsafe {
        libc::close(first_descriptor);
        libc::close(second_descriptor);
    }
}

/// php-src's `make_descriptor_cloexec()`.
fn set_close_on_exec(file_descriptor: i32) {
    // SAFETY: fcntl only sets the descriptor's flag.
    unsafe { libc::fcntl(file_descriptor, libc::F_SETFD, libc::FD_CLOEXEC) };
}

/// `posix_spawn_file_actions_t`, destroyed when dropped.
struct SpawnFileAction {
    action_storage: Box<libc::posix_spawn_file_actions_t>,
}

impl SpawnFileAction {
    fn create_file_action() -> SpawnFileAction {
        // SAFETY: the actions object is plain data, which init fills.
        let mut action_storage: Box<libc::posix_spawn_file_actions_t> =
            Box::new(unsafe { std::mem::zeroed() });
        // SAFETY: as above.
        unsafe { libc::posix_spawn_file_actions_init(&mut *action_storage) };
        SpawnFileAction { action_storage }
    }

    fn get_action_pointer(&mut self) -> *mut libc::posix_spawn_file_actions_t {
        &mut *self.action_storage
    }
}

impl Drop for SpawnFileAction {
    fn drop(&mut self) {
        // SAFETY: the actions object was initialized.
        unsafe { libc::posix_spawn_file_actions_destroy(self.get_action_pointer()) };
    }
}

/// php-src's `posix_spawn()` branch of `proc_open()`: the child, or the
/// warning.
fn spawn_child_process(
    descriptor_items: &[ChildDescriptor],
    command_bytes: &[u8],
    argument_items: Option<&[PhpString]>,
    working_directory: Option<&CString>,
    environment_items: Option<&[CString]>,
) -> Result<libc::pid_t, String> {
    let mut file_action = SpawnFileAction::create_file_action();
    let action_pointer = file_action.get_action_pointer();
    for descriptor_item in descriptor_items {
        // SAFETY: the actions object is initialized; the calls only record
        // what the child does.
        unsafe {
            if let Some(parent_end) = descriptor_item.parent_end {
                let action_result =
                    libc::posix_spawn_file_actions_addclose(action_pointer, parent_end);
                if action_result != 0 {
                    return Err(format!(
                        "Cannot close file descriptor {parent_end}: {}",
                        describe_error_number(action_result)
                    ));
                }
            }
            if descriptor_item.child_end != descriptor_item.child_index {
                let action_result = libc::posix_spawn_file_actions_adddup2(
                    action_pointer,
                    descriptor_item.child_end,
                    descriptor_item.child_index,
                );
                if action_result != 0 {
                    return Err(format!(
                        "Unable to copy file descriptor {} (for pipe) into file descriptor {}: {}",
                        descriptor_item.child_end,
                        descriptor_item.child_index,
                        describe_error_number(action_result)
                    ));
                }
                let action_result = libc::posix_spawn_file_actions_addclose(
                    action_pointer,
                    descriptor_item.child_end,
                );
                if action_result != 0 {
                    return Err(format!(
                        "Cannot close file descriptor {}: {}",
                        descriptor_item.child_end,
                        describe_error_number(action_result)
                    ));
                }
            }
        }
    }
    if let Some(working_directory) = working_directory {
        // SAFETY: as above; the path is NUL-terminated.
        let action_result = unsafe {
            libc::posix_spawn_file_actions_addchdir_np(action_pointer, working_directory.as_ptr())
        };
        if action_result != 0 {
            return Err(format!(
                "posix_spawn_file_actions_addchdir_np() failed: {}",
                describe_error_number(action_result)
            ));
        }
    }
    let environment_pointer_items: Option<Vec<*mut c_char>> =
        environment_items.map(collect_argument_pointers);
    let environment_pointer = match &environment_pointer_items {
        Some(pointer_items) => pointer_items.as_ptr(),
        // SAFETY: `environ` is the process's environment, which nothing
        // changes while the child starts.
        None => unsafe { environ.cast() },
    };
    let mut child_process: libc::pid_t = 0;
    let spawn_result = match argument_items {
        Some(argument_items) => {
            let argument_strings: Vec<CString> = argument_items
                .iter()
                .map(|argument_text| make_c_string(argument_text.get_byte_slice()))
                .collect();
            let argument_pointer_items = collect_argument_pointers(&argument_strings);
            // SAFETY: every pointer is a NUL-terminated string, the lists
            // end with a null pointer.
            unsafe {
                libc::posix_spawnp(
                    &mut child_process,
                    argument_strings[0].as_ptr(),
                    action_pointer,
                    std::ptr::null(),
                    argument_pointer_items.as_ptr(),
                    environment_pointer,
                )
            }
        }
        None => {
            let argument_strings = [
                CString::from(c"sh"),
                CString::from(c"-c"),
                make_c_string(command_bytes),
            ];
            let argument_pointer_items = collect_argument_pointers(&argument_strings);
            // SAFETY: as above.
            unsafe {
                libc::posix_spawn(
                    &mut child_process,
                    c"/bin/sh".as_ptr(),
                    action_pointer,
                    std::ptr::null(),
                    argument_pointer_items.as_ptr(),
                    environment_pointer,
                )
            }
        }
    };
    drop(file_action);
    if spawn_result != 0 {
        return Err(format!(
            "posix_spawn() failed: {}",
            describe_error_number(spawn_result)
        ));
    }
    Ok(child_process)
}

/// glibc's `popen()`: a pipe to `/bin/sh -c -- command`'s standard
/// output (`is_read_mode`) or input; the parent's end and the child. The
/// child closes the other `popen()` streams' descriptors, and the parent's
/// end isn't close-on-exec: `proc_open()` children keep it, as in PHP.
pub(crate) fn open_command_pipe(
    command_bytes: &[u8],
    is_read_mode: bool,
) -> io::Result<(i32, libc::pid_t)> {
    let mut pipe_ends = [0; 2];
    // SAFETY: pipe2 fills the two descriptors.
    if unsafe { libc::pipe2(pipe_ends.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let (parent_end, mut child_end, child_index) = if is_read_mode {
        (pipe_ends[0], pipe_ends[1], 1)
    } else {
        (pipe_ends[1], pipe_ends[0], 0)
    };
    // The child's end must not already be the descriptor it becomes, or
    // it would stay close-on-exec.
    if child_end == child_index {
        // SAFETY: fcntl copies the descriptor, which this call owns.
        let moved_end = unsafe { libc::fcntl(child_end, libc::F_DUPFD_CLOEXEC, 0) };
        // SAFETY: the old descriptor belongs to this call.
        unsafe { libc::close(child_end) };
        if moved_end < 0 {
            let io_error = io::Error::last_os_error();
            // SAFETY: as above.
            unsafe { libc::close(parent_end) };
            return Err(io_error);
        }
        child_end = moved_end;
    }
    let mut file_action = SpawnFileAction::create_file_action();
    let argument_strings = [
        CString::from(c"sh"),
        CString::from(c"-c"),
        CString::from(c"--"),
        make_c_string(command_bytes),
    ];
    let argument_pointer_items = collect_argument_pointers(&argument_strings);
    let mut child_process: libc::pid_t = 0;
    // SAFETY: the actions object is initialized, the argument list ends
    // with a null pointer and `environ` is the process's environment.
    let spawn_result = unsafe {
        libc::posix_spawn_file_actions_adddup2(
            file_action.get_action_pointer(),
            child_end,
            child_index,
        );
        for popen_descriptor in php_stream::collect_popen_descriptors() {
            if popen_descriptor != child_index {
                libc::posix_spawn_file_actions_addclose(
                    file_action.get_action_pointer(),
                    popen_descriptor,
                );
            }
        }
        libc::posix_spawn(
            &mut child_process,
            c"/bin/sh".as_ptr(),
            file_action.get_action_pointer(),
            std::ptr::null(),
            argument_pointer_items.as_ptr(),
            environ.cast(),
        )
    };
    // SAFETY: the child's end belongs to this call.
    unsafe { libc::close(child_end) };
    if spawn_result != 0 {
        // SAFETY: as above.
        unsafe { libc::close(parent_end) };
        return Err(io::Error::from_raw_os_error(spawn_result));
    }
    // SAFETY: fcntl only clears the descriptor's flag.
    unsafe { libc::fcntl(parent_end, libc::F_SETFD, 0) };
    Ok((parent_end, child_process))
}

/// `argv`: the strings' pointers, then a null pointer.
fn collect_argument_pointers(argument_strings: &[CString]) -> Vec<*mut c_char> {
    argument_strings
        .iter()
        .map(|argument_string| argument_string.as_ptr().cast_mut())
        .chain(std::iter::once(std::ptr::null_mut()))
        .collect()
}

/// C's `strerror()`.
fn describe_error_number(error_number: c_int) -> String {
    php_stream::describe_io_error(&io::Error::from_raw_os_error(error_number))
}
