//! A small safe layer over the bundled PCRE2: compiling a PHP pattern
//! (`/regex/flags`) the way php-src's `pcre_get_compiled_regex_cache_ex()`
//! does, the compiled-pattern cache, and running matches with PHP's
//! limits (`pcre.backtrack_limit`, `pcre.recursion_limit`, `pcre.jit`).

use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::ptr;
use std::rc::Rc;

use nphp_ext_api::{NativeContext, NativeContextShortcut, PhpString, PhpValue};
use nphp_pcre2_sys::*;

/// `preg_last_error()` codes.
pub const PREG_NO_ERROR: i64 = 0;
pub const PREG_INTERNAL_ERROR: i64 = 1;
pub const PREG_BACKTRACK_LIMIT_ERROR: i64 = 2;
pub const PREG_RECURSION_LIMIT_ERROR: i64 = 3;
pub const PREG_BAD_UTF8_ERROR: i64 = 4;
pub const PREG_BAD_UTF8_OFFSET_ERROR: i64 = 5;
pub const PREG_JIT_STACKLIMIT_ERROR: i64 = 6;

/// An ovector entry of a group that didn't take part in the match.
pub const UNSET_OFFSET: usize = usize::MAX;

/// php-src's `PCRE_CACHE_SIZE`.
const PATTERN_CACHE_LIMIT: usize = 4096;
const JIT_STACK_MIN_SIZE: usize = 32 * 1024;
const JIT_STACK_MAX_SIZE: usize = 192 * 1024;

/// A compiled pattern and what the preg functions need to know about it.
pub struct CompiledPattern {
    pub capture_count: u32,
    pub compile_options: u32,
    /// The group names by group number, when the pattern names any.
    pub group_name_items: Option<Vec<Option<PhpString>>>,
    code_pointer: *mut pcre2_code_8,
}

impl CompiledPattern {
    pub fn is_utf(&self) -> bool {
        self.compile_options & PCRE2_UTF != 0
    }

    /// The byte length of the character at `start_index` (php-src's
    /// `calculate_unit_length()`).
    pub fn measure_unit_length(&self, subject_bytes: &[u8], start_index: usize) -> usize {
        if !self.is_utf() {
            return 1;
        }
        let mut end_index = start_index + 1;
        while end_index < subject_bytes.len() && subject_bytes[end_index] & 0xC0 == 0x80 {
            end_index += 1;
        }
        end_index - start_index
    }
}

impl Drop for CompiledPattern {
    fn drop(&mut self) {
        // SAFETY: the code was made by pcre2_compile and is freed once.
        unsafe { pcre2_code_free_8(self.code_pointer) };
    }
}

/// The per-process pcre state: the cache, the match context and the last
/// error.
pub struct PcreState {
    pub error_code: i64,
    /// The last subject a `u` pattern matched from its start without an
    /// error, so it is known to be valid UTF-8 (php-src flags the string
    /// itself with `IS_STR_VALID_UTF8`).
    valid_utf8_subject: Option<PhpString>,
    pattern_cache: HashMap<Vec<u8>, Rc<CompiledPattern>>,
    cache_order: VecDeque<Vec<u8>>,
    match_context: *mut pcre2_match_context_8,
    jit_stack: *mut pcre2_jit_stack_8,
    is_jit_broken: bool,
}

impl Default for PcreState {
    fn default() -> Self {
        // SAFETY: plain allocations with the default allocator.
        let (match_context, jit_stack) = unsafe {
            (
                pcre2_match_context_create_8(ptr::null_mut()),
                pcre2_jit_stack_create_8(JIT_STACK_MIN_SIZE, JIT_STACK_MAX_SIZE, ptr::null_mut()),
            )
        };
        PcreState {
            error_code: PREG_NO_ERROR,
            valid_utf8_subject: None,
            pattern_cache: HashMap::new(),
            cache_order: VecDeque::new(),
            match_context,
            jit_stack,
            is_jit_broken: false,
        }
    }
}

impl Drop for PcreState {
    fn drop(&mut self) {
        // SAFETY: both were created in default() and are freed once.
        unsafe {
            pcre2_match_context_free_8(self.match_context);
            pcre2_jit_stack_free_8(self.jit_stack);
        }
    }
}

/// php-src's `pcre_handle_exec_error()`: the `preg_last_error()` code of a
/// PCRE2 match error.
pub fn convert_match_error(match_result: i32) -> i64 {
    match match_result {
        PCRE2_ERROR_MATCHLIMIT => PREG_BACKTRACK_LIMIT_ERROR,
        PCRE2_ERROR_DEPTHLIMIT => PREG_RECURSION_LIMIT_ERROR,
        PCRE2_ERROR_BADUTFOFFSET => PREG_BAD_UTF8_OFFSET_ERROR,
        PCRE2_ERROR_JIT_STACKLIMIT => PREG_JIT_STACKLIMIT_ERROR,
        PCRE2_ERROR_UTF8_ERR21..=PCRE2_ERROR_UTF8_ERR1 => PREG_BAD_UTF8_ERROR,
        _ => PREG_INTERNAL_ERROR,
    }
}

/// The options of `preg_match()`'s first match: in `u` mode the subject's
/// UTF-8 is checked, unless it is known to be valid and the offset is at
/// the start of a character (php-src's `is_known_valid_utf8()`).
pub fn pick_match_options(
    native_context: &mut dyn NativeContext,
    compiled_pattern: &CompiledPattern,
    subject_text: &PhpString,
    start_offset: usize,
) -> u32 {
    if !compiled_pattern.is_utf() {
        return PCRE2_NO_UTF_CHECK;
    }
    let subject_bytes = subject_text.get_byte_slice();
    let is_known_valid = native_context
        .get_extension_state()
        .get_state::<PcreState>()
        .valid_utf8_subject
        .as_ref()
        .is_some_and(|valid_subject| valid_subject.is_same_buffer(subject_text));
    if is_known_valid
        && subject_bytes
            .get(start_offset)
            .is_none_or(|offset_byte| offset_byte & 0xC0 != 0x80)
    {
        PCRE2_NO_UTF_CHECK
    } else {
        0
    }
}

/// Remembers that a subject is valid UTF-8.
pub fn remember_valid_subject(native_context: &mut dyn NativeContext, subject_text: &PhpString) {
    native_context
        .get_extension_state()
        .get_state::<PcreState>()
        .valid_utf8_subject = Some(subject_text.clone());
}

pub fn write_error_code(native_context: &mut dyn NativeContext, error_code: i64) {
    native_context
        .get_extension_state()
        .get_state::<PcreState>()
        .error_code = error_code;
}

pub fn read_error_code(native_context: &mut dyn NativeContext) -> i64 {
    native_context
        .get_extension_state()
        .get_state::<PcreState>()
        .error_code
}

/// PHP's `OnUpdateLong`: the leading integer of the setting.
fn read_int_setting(
    native_context: &mut dyn NativeContext,
    setting_name: &str,
    default_value: i64,
) -> i64 {
    match native_context.read_ini_value(setting_name) {
        Some(setting_text) => native_context.convert_to_int(&PhpValue::String(setting_text)),
        None => default_value,
    }
}

/// PHP's `zend_ini_parse_bool()`.
fn read_bool_setting(native_context: &mut dyn NativeContext, setting_name: &str) -> bool {
    let Some(setting_text) = native_context.read_ini_value(setting_name) else {
        return true;
    };
    let setting_bytes = setting_text.get_byte_slice().to_ascii_lowercase();
    if matches!(setting_bytes.as_slice(), b"true" | b"yes" | b"on") {
        return true;
    }
    native_context.convert_to_int(&PhpValue::String(setting_text)) != 0
}

/// A match run: the match data of one pattern, with the match context
/// set up from the INI settings.
pub struct MatchSession {
    pub compiled_pattern: Rc<CompiledPattern>,
    match_data: *mut pcre2_match_data_8,
    match_context: *mut pcre2_match_context_8,
}

impl MatchSession {
    pub fn create(
        native_context: &mut dyn NativeContext,
        compiled_pattern: Rc<CompiledPattern>,
    ) -> Self {
        let backtrack_limit = read_int_setting(native_context, "pcre.backtrack_limit", 1_000_000);
        let recursion_limit = read_int_setting(native_context, "pcre.recursion_limit", 100_000);
        let is_jit_enabled = read_bool_setting(native_context, "pcre.jit");
        let pcre_state = native_context
            .get_extension_state()
            .get_state::<PcreState>();
        let match_context = pcre_state.match_context;
        // SAFETY: the context and stack live as long as the state; the
        // match data is made for this pattern and freed in drop().
        let match_data = unsafe {
            pcre2_set_match_limit_8(match_context, backtrack_limit as u32);
            pcre2_set_depth_limit_8(match_context, recursion_limit as u32);
            let jit_stack = if is_jit_enabled && !pcre_state.is_jit_broken {
                pcre_state.jit_stack
            } else {
                ptr::null_mut()
            };
            pcre2_jit_stack_assign_8(match_context, None, jit_stack.cast::<c_void>());
            pcre2_match_data_create_from_pattern_8(compiled_pattern.code_pointer, ptr::null_mut())
        };
        MatchSession {
            compiled_pattern,
            match_data,
            match_context,
        }
    }

    /// Runs `pcre2_match()`; the result is PCRE2's return code.
    pub fn run_match(
        &mut self,
        subject_bytes: &[u8],
        start_offset: usize,
        match_options: u32,
    ) -> i32 {
        // SAFETY: the subject outlives the call; the match data was made
        // for this pattern.
        unsafe {
            pcre2_match_8(
                self.compiled_pattern.code_pointer,
                subject_bytes.as_ptr(),
                subject_bytes.len(),
                start_offset,
                match_options,
                self.match_data,
                self.match_context,
            )
        }
    }

    /// The ovector: two offsets per group.
    pub fn read_offset_items(&self) -> Vec<usize> {
        let pair_count = self.compiled_pattern.capture_count as usize + 1;
        // SAFETY: the match data holds at least capture_count + 1 pairs.
        unsafe {
            let offset_pointer = pcre2_get_ovector_pointer_8(self.match_data);
            std::slice::from_raw_parts(offset_pointer, pair_count * 2).to_vec()
        }
    }

    /// The name of the last `(*MARK)` passed, if any.
    pub fn read_mark(&self) -> Option<Vec<u8>> {
        // SAFETY: the mark is a NUL-terminated string inside the pattern.
        unsafe {
            let mark_pointer = pcre2_get_mark_8(self.match_data);
            if mark_pointer.is_null() {
                return None;
            }
            Some(
                std::ffi::CStr::from_ptr(mark_pointer.cast())
                    .to_bytes()
                    .to_vec(),
            )
        }
    }
}

impl Drop for MatchSession {
    fn drop(&mut self) {
        // SAFETY: made in create() and freed once.
        unsafe { pcre2_match_data_free_8(self.match_data) };
    }
}

fn read_error_message(error_number: i32) -> String {
    let mut message_buffer = [0u8; 128];
    // SAFETY: the buffer's length is passed.
    let message_length = unsafe {
        pcre2_get_error_message_8(
            error_number,
            message_buffer.as_mut_ptr(),
            message_buffer.len(),
        )
    };
    let message_length = if message_length < 0 {
        message_buffer
            .iter()
            .position(|message_byte| *message_byte == 0)
            .unwrap_or(0)
    } else {
        message_length as usize
    };
    String::from_utf8_lossy(&message_buffer[..message_length]).into_owned()
}

/// Reports a compile problem as a warning and remembers an internal error.
fn report_compile_failure(
    native_context: &mut dyn NativeContext,
    warning_message: &str,
) -> Option<Rc<CompiledPattern>> {
    native_context.report_warning(warning_message);
    write_error_code(native_context, PREG_INTERNAL_ERROR);
    None
}

/// Compiles `/pattern/flags`, from the cache when it was compiled before.
/// A bad pattern warns and gives `None`.
pub fn compile_pattern(
    native_context: &mut dyn NativeContext,
    regex_bytes: &[u8],
) -> Option<Rc<CompiledPattern>> {
    if let Some(cached_pattern) = native_context
        .get_extension_state()
        .get_state::<PcreState>()
        .pattern_cache
        .get(regex_bytes)
    {
        return Some(cached_pattern.clone());
    }
    let mut scan_index = 0;
    while scan_index < regex_bytes.len()
        && matches!(
            regex_bytes[scan_index],
            b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c
        )
    {
        scan_index += 1;
    }
    if scan_index >= regex_bytes.len() {
        return report_compile_failure(native_context, "Empty regular expression");
    }
    let start_delimiter = regex_bytes[scan_index];
    scan_index += 1;
    if start_delimiter.is_ascii_alphanumeric() || start_delimiter == b'\\' || start_delimiter == 0 {
        return report_compile_failure(
            native_context,
            "Delimiter must not be alphanumeric, backslash, or NUL byte",
        );
    }
    let end_delimiter = match start_delimiter {
        b'(' => b')',
        b'[' => b']',
        b'{' => b'}',
        b'<' => b'>',
        other_byte => other_byte,
    };
    let pattern_start = scan_index;
    let mut bracket_depth = 1;
    while scan_index < regex_bytes.len() {
        let current_byte = regex_bytes[scan_index];
        if current_byte == b'\\' && scan_index + 1 < regex_bytes.len() {
            scan_index += 1;
        } else if current_byte == end_delimiter {
            if start_delimiter == end_delimiter {
                break;
            }
            bracket_depth -= 1;
            if bracket_depth <= 0 {
                break;
            }
        } else if current_byte == start_delimiter {
            bracket_depth += 1;
        }
        scan_index += 1;
    }
    if scan_index >= regex_bytes.len() {
        let delimiter_char = end_delimiter as char;
        let warning_message = if start_delimiter == end_delimiter {
            format!("No ending delimiter '{delimiter_char}' found")
        } else {
            format!("No ending matching delimiter '{delimiter_char}' found")
        };
        return report_compile_failure(native_context, &warning_message);
    }
    let pattern_bytes = &regex_bytes[pattern_start..scan_index];
    let mut compile_options = 0u32;
    let mut extra_options = 0u32;
    for modifier_byte in &regex_bytes[scan_index + 1..] {
        match modifier_byte {
            b'i' => compile_options |= PCRE2_CASELESS,
            b'm' => compile_options |= PCRE2_MULTILINE,
            b'n' => compile_options |= PCRE2_NO_AUTO_CAPTURE,
            b's' => compile_options |= PCRE2_DOTALL,
            b'x' => compile_options |= PCRE2_EXTENDED,
            b'A' => compile_options |= PCRE2_ANCHORED,
            b'D' => compile_options |= PCRE2_DOLLAR_ENDONLY,
            b'r' => extra_options |= PCRE2_EXTRA_CASELESS_RESTRICT,
            b'S' | b'X' | b' ' | b'\n' | b'\r' => {}
            b'U' => compile_options |= PCRE2_UNGREEDY,
            b'u' => compile_options |= PCRE2_UTF | PCRE2_UCP | PCRE2_NEVER_BACKSLASH_C,
            b'J' => compile_options |= PCRE2_DUPNAMES,
            0 => return report_compile_failure(native_context, "NUL byte is not a valid modifier"),
            other_byte => {
                let warning_message = format!("Unknown modifier '{}'", *other_byte as char);
                return report_compile_failure(native_context, &warning_message);
            }
        }
    }
    let mut error_number = 0i32;
    let mut error_offset = 0usize;
    // SAFETY: the pattern bytes outlive the call; the compile context is
    // freed right after.
    let code_pointer = unsafe {
        let compile_context = pcre2_compile_context_create_8(ptr::null_mut());
        pcre2_set_compile_extra_options_8(compile_context, extra_options);
        let code_pointer = pcre2_compile_8(
            pattern_bytes.as_ptr(),
            pattern_bytes.len(),
            compile_options,
            &mut error_number,
            &mut error_offset,
            compile_context,
        );
        pcre2_compile_context_free_8(compile_context);
        code_pointer
    };
    if code_pointer.is_null() {
        let error_message = if error_number as u32 == PCRE2_ERROR_BACKSLASH_C_CALLER_DISABLED {
            "using \\C is incompatible with the 'u' modifier".to_string()
        } else {
            read_error_message(error_number)
        };
        return report_compile_failure(
            native_context,
            &format!("Compilation failed: {error_message} at offset {error_offset}"),
        );
    }
    let read_info = |info_kind: u32| -> u32 {
        let mut info_value = 0u32;
        // SAFETY: each of these kinds writes a uint32_t.
        unsafe {
            pcre2_pattern_info_8(
                code_pointer,
                info_kind,
                (&mut info_value as *mut u32).cast(),
            )
        };
        info_value
    };
    if compile_options & PCRE2_NEVER_BACKSLASH_C == 0
        && read_info(PCRE2_INFO_HASBACKSLASHC) != 0
        && read_info(PCRE2_INFO_ALLOPTIONS) & PCRE2_UTF != 0
    {
        // SAFETY: freed once; nothing else holds it.
        unsafe { pcre2_code_free_8(code_pointer) };
        return report_compile_failure(
            native_context,
            "Compilation failed: using \\C is incompatible with UTF-8 mode",
        );
    }
    let is_jit_enabled = read_bool_setting(native_context, "pcre.jit");
    let pcre_state = native_context
        .get_extension_state()
        .get_state::<PcreState>();
    if is_jit_enabled && !pcre_state.is_jit_broken {
        // SAFETY: the code is valid.
        let jit_result = unsafe { pcre2_jit_compile_8(code_pointer, PCRE2_JIT_COMPLETE) };
        if jit_result == PCRE2_ERROR_NOMEMORY {
            pcre_state.is_jit_broken = true;
            native_context.report_warning(
                "Allocation of JIT memory failed, PCRE JIT will be disabled. This is likely caused by security restrictions. Either grant PHP permission to allocate executable memory, or set pcre.jit=0",
            );
        } else if jit_result < 0 && jit_result != PCRE2_ERROR_JIT_BADOPTION {
            let warning_message =
                format!("JIT compilation failed: {}", read_error_message(jit_result));
            native_context.report_warning(&warning_message);
            write_error_code(native_context, PREG_INTERNAL_ERROR);
        }
    }
    let capture_count = read_info(PCRE2_INFO_CAPTURECOUNT);
    let name_count = read_info(PCRE2_INFO_NAMECOUNT);
    let group_name_items = (name_count > 0).then(|| {
        let entry_size = read_info(PCRE2_INFO_NAMEENTRYSIZE) as usize;
        let mut table_pointer: *const u8 = ptr::null();
        // SAFETY: NAMETABLE writes a pointer to name_count entries of
        // entry_size bytes: a big-endian group number, then the NUL-ended
        // name.
        unsafe {
            pcre2_pattern_info_8(
                code_pointer,
                PCRE2_INFO_NAMETABLE,
                (&mut table_pointer as *mut *const u8).cast(),
            )
        };
        let mut name_items = vec![None; capture_count as usize + 1];
        for entry_index in 0..name_count as usize {
            // SAFETY: see above.
            let entry_bytes = unsafe {
                std::slice::from_raw_parts(table_pointer.add(entry_index * entry_size), entry_size)
            };
            let group_number = usize::from(entry_bytes[0]) * 0x100 + usize::from(entry_bytes[1]);
            let name_length = entry_bytes[2..]
                .iter()
                .position(|name_byte| *name_byte == 0)
                .unwrap_or(entry_size - 2);
            if let Some(name_slot) = name_items.get_mut(group_number) {
                *name_slot = Some(PhpString::from(&entry_bytes[2..2 + name_length]));
            }
        }
        name_items
    });
    let compiled_pattern = Rc::new(CompiledPattern {
        capture_count,
        compile_options,
        group_name_items,
        code_pointer,
    });
    let pcre_state = native_context
        .get_extension_state()
        .get_state::<PcreState>();
    if pcre_state.pattern_cache.len() >= PATTERN_CACHE_LIMIT {
        for _ in 0..PATTERN_CACHE_LIMIT / 8 {
            if let Some(oldest_key) = pcre_state.cache_order.pop_front() {
                pcre_state.pattern_cache.remove(&oldest_key);
            }
        }
    }
    pcre_state
        .pattern_cache
        .insert(regex_bytes.to_vec(), compiled_pattern.clone());
    pcre_state.cache_order.push_back(regex_bytes.to_vec());
    Some(compiled_pattern)
}
