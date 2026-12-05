//! PHP's `zlib` extension, ported from php-src's `ext/zlib` (PHP 8.5.13)
//! on the bundled zlib (`nphp_zlib_sys`):
//!
//! - `gzcompress()`, `gzdeflate()`, `gzencode()`, `zlib_encode()` and
//!   their decoders, as php-src's `php_zlib_encode()` and
//!   `php_zlib_decode()` run zlib;
//! - the incremental `deflate_init()` / `deflate_add()` and
//!   `inflate_init()` / `inflate_add()`, on `DeflateContext` and
//!   `InflateContext` objects;
//! - `gzopen()`, `gzfile()`, `readgzfile()` and the `compress.zlib://`
//!   wrapper (`gz_stream`), and the `gz*()` aliases of the file functions;
//! - the `zlib.deflate` and `zlib.inflate` stream filters (`zlib_filter`);
//! - `ob_gzhandler()` as a function an `ob_start()` buffer can call.
//!
//! Not here: `zlib.output_compression` only has its settings (nphp's
//! output layer has no internal output handlers to start at the beginning
//! of a request), and no HTTP headers are sent (the command line sends
//! none).

mod gz_stream;
mod zlib_filter;
mod zlib_state;

use std::cell::RefCell;
use std::ffi::c_int;
use std::rc::Rc;

use nphp_ext_api::{
    ArrayKey, ExtensionModule, IniEntry, NativeClass, NativeContext, NativeContextShortcut,
    NativeError, NativeHandler, NativeResult, ObjectPayload, PhpArray, PhpValue, make_string_value,
};
use nphp_zlib_sys as zlib;

use crate::zlib_state::ZlibStream;

/// The `zlib` extension.
pub static ZLIB_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "zlib",
    extension_version: "8.5.13",
    stub_source: include_str!("zlib.stub.php"),
    function_items: ZLIB_FUNCTION_ITEMS,
    method_items: &[],
    class_items: ZLIB_CLASS_ITEMS,
    constant_items: Some(add_zlib_constants),
    ini_items: ZLIB_INI_ITEMS,
    stream_wrapper_items: gz_stream::GZ_WRAPPER_ITEMS,
    stream_filter_items: zlib_filter::ZLIB_FILTER_ITEMS,
    socket_transport_items: &[],
};

/// `PHP_ZLIB_ENCODING_RAW`, `_GZIP`, `_DEFLATE` and `_ANY`: zlib's window
/// bits for each format.
const ENCODING_RAW: i64 = -0xf;
const ENCODING_GZIP: i64 = 0x1f;
const ENCODING_DEFLATE: i64 = 0x0f;
const ENCODING_ANY: i64 = 0x2f;

/// `PHP_OUTPUT_HANDLER_START`, `_CLEAN`, `_FLUSH` and `_FINAL`.
const OUTPUT_HANDLER_START: i64 = 1;
const OUTPUT_HANDLER_CLEAN: i64 = 2;
const OUTPUT_HANDLER_FLUSH: i64 = 4;
const OUTPUT_HANDLER_FINAL: i64 = 8;

/// `inflate_add()`'s output grows by this much at a time.
const INFLATE_CHUNK_SIZE: usize = 8192;

const OUTPUT_COMPRESSION_LEVEL_SETTING: &str = "zlib.output_compression_level";

const ZLIB_INI_ITEMS: &[IniEntry] = &[
    IniEntry {
        setting_name: "zlib.output_compression",
        default_value: "0",
        check_value: None,
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: OUTPUT_COMPRESSION_LEVEL_SETTING,
        default_value: "-1",
        check_value: None,
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: "zlib.output_handler",
        default_value: "",
        check_value: None,
        setting_deprecation: None,
    },
];

const ZLIB_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("ob_gzhandler", run_ob_gzhandler),
    ("zlib_get_coding_type", run_zlib_get_coding_type),
    ("gzfile", gz_stream::run_gzfile),
    ("gzopen", gz_stream::run_gzopen),
    ("readgzfile", gz_stream::run_readgzfile),
    ("zlib_encode", run_zlib_encode),
    ("zlib_decode", run_zlib_decode),
    ("gzdeflate", run_gzdeflate),
    ("gzencode", run_gzencode),
    ("gzcompress", run_gzcompress),
    ("gzinflate", run_gzinflate),
    ("gzdecode", run_gzdecode),
    ("gzuncompress", run_gzuncompress),
    ("gzwrite", nphp_ext_standard::run_fwrite),
    ("gzputs", nphp_ext_standard::run_fwrite),
    ("gzrewind", nphp_ext_standard::run_rewind),
    ("gzclose", nphp_ext_standard::run_fclose),
    ("gzeof", nphp_ext_standard::run_feof),
    ("gzgetc", nphp_ext_standard::run_fgetc),
    ("gzpassthru", nphp_ext_standard::run_fpassthru),
    ("gzseek", nphp_ext_standard::run_fseek),
    ("gztell", nphp_ext_standard::run_ftell),
    ("gzread", nphp_ext_standard::run_fread),
    ("gzgets", nphp_ext_standard::run_fgets),
    ("deflate_init", run_deflate_init),
    ("deflate_add", run_deflate_add),
    ("inflate_init", run_inflate_init),
    ("inflate_add", run_inflate_add),
    ("inflate_get_status", run_inflate_get_status),
    ("inflate_get_read_len", run_inflate_get_read_len),
];

const ZLIB_CLASS_ITEMS: &[NativeClass] = &[
    NativeClass {
        class_name: "InflateContext",
        create_payload: Some(create_inflate_payload),
    },
    NativeClass {
        class_name: "DeflateContext",
        create_payload: Some(create_deflate_payload),
    },
];

/// `ZLIB_VERSION` and `ZLIB_VERNUM`: the bundled zlib's.
fn add_zlib_constants(constant_items: &mut Vec<(String, PhpValue)>) {
    let version_text = &zlib::ZLIB_VERSION[..zlib::ZLIB_VERSION.len() - 1];
    constant_items.push(("ZLIB_VERSION".to_string(), make_string_value(version_text)));
    constant_items.push(("ZLIB_VERNUM".to_string(), PhpValue::Int(zlib::ZLIB_VERNUM)));
}

/// php-src's `PHP_ZLIB_BUFFER_SIZE_GUESS()`.
fn guess_buffer_size(input_length: usize) -> usize {
    (input_length as f64 * 1.015) as usize + 10 + 8 + 4 + 1
}

/// The `InflateContext` object's data (php-src's `php_zlib_context`).
struct InflatePayload {
    inflate_state: RefCell<Option<InflateState>>,
}

struct InflateState {
    zlib_stream: ZlibStream,
    /// The dictionary to give zlib when it asks for one.
    dictionary_bytes: Option<Vec<u8>>,
    /// The last `inflate()` status (`inflate_get_status()`).
    last_status: c_int,
}

/// The `DeflateContext` object's data.
struct DeflatePayload {
    deflate_state: RefCell<Option<ZlibStream>>,
}

impl ObjectPayload for InflatePayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        Vec::new()
    }

    fn describe_construct_error(&self) -> Option<String> {
        Some("Cannot directly construct InflateContext, use inflate_init() instead".to_string())
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn is_uncloneable(&self) -> bool {
        true
    }
}

impl ObjectPayload for DeflatePayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        Vec::new()
    }

    fn describe_construct_error(&self) -> Option<String> {
        Some("Cannot directly construct DeflateContext, use deflate_init() instead".to_string())
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn is_uncloneable(&self) -> bool {
        true
    }
}

fn create_inflate_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(InflatePayload {
        inflate_state: RefCell::new(None),
    })
}

fn create_deflate_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(DeflatePayload {
        deflate_state: RefCell::new(None),
    })
}

/// The data of the context object argument (its class is checked by the
/// declared type).
fn read_context_payload(
    native_context: &dyn NativeContext,
    parameter_index: usize,
) -> Option<Rc<dyn ObjectPayload>> {
    match native_context.read_argument(parameter_index) {
        PhpValue::Object(context_object) => context_object.get_native_payload(),
        _ => None,
    }
}

/// php-src's `php_zlib_encode()`: the whole input deflated in one call.
/// `Err` with zlib's status when it failed.
pub(crate) fn encode_bytes(
    input_bytes: &[u8],
    encoding_bits: i64,
    compression_level: i64,
) -> Result<Vec<u8>, c_int> {
    let mut zlib_stream = ZlibStream::open_deflate(
        compression_level as c_int,
        encoding_bits as c_int,
        zlib::MAX_MEM_LEVEL,
        zlib::Z_DEFAULT_STRATEGY,
    )?;
    let mut output_bytes = Vec::new();
    if output_bytes
        .try_reserve_exact(guess_buffer_size(input_bytes.len()))
        .is_err()
    {
        return Err(zlib::Z_MEM_ERROR);
    }
    output_bytes.resize(guess_buffer_size(input_bytes.len()), 0);
    let step_outcome = zlib_stream.run_step(input_bytes, &mut output_bytes, zlib::Z_FINISH);
    zlib_stream.end_stream();
    if step_outcome.step_status == zlib::Z_STREAM_END {
        output_bytes.truncate(zlib_stream.get_total_out() as usize);
        Ok(output_bytes)
    } else {
        Err(step_outcome.step_status)
    }
}

/// php-src's `php_zlib_inflate_rounds()`: inflates `input_bytes` (with
/// the NUL php-src's string has after it) in growing rounds, at most
/// `max_length` bytes when it isn't 0.
fn inflate_in_rounds(
    zlib_stream: &mut ZlibStream,
    input_bytes: &[u8],
    max_length: usize,
) -> Result<Vec<u8>, c_int> {
    let mut input_offset = 0;
    let mut buffer_size = if max_length > 0 && max_length < input_bytes.len() {
        max_length
    } else {
        input_bytes.len()
    };
    let mut output_bytes: Vec<u8> = Vec::new();
    let mut used_count = 0;
    let mut round_count = 0;
    let mut step_status;
    loop {
        if (max_length > 0 && max_length <= used_count)
            || output_bytes
                .try_reserve(buffer_size.saturating_sub(output_bytes.len()))
                .is_err()
        {
            step_status = zlib::Z_MEM_ERROR;
        } else {
            output_bytes.resize(buffer_size, 0);
            let step_outcome = zlib_stream.run_step(
                &input_bytes[input_offset..],
                &mut output_bytes[used_count..buffer_size],
                zlib::Z_NO_FLUSH,
            );
            step_status = step_outcome.step_status;
            input_offset += step_outcome.read_count;
            used_count += step_outcome.written_count;
            buffer_size = buffer_size.saturating_add((buffer_size >> 3) + 1);
        }
        round_count += 1;
        let is_continuing = step_status == zlib::Z_BUF_ERROR
            || (step_status == zlib::Z_OK && input_offset < input_bytes.len());
        if !is_continuing || round_count >= 100 {
            break;
        }
    }
    if step_status == zlib::Z_STREAM_END {
        output_bytes.truncate(used_count);
        Ok(output_bytes)
    } else if step_status == zlib::Z_OK {
        Err(zlib::Z_DATA_ERROR)
    } else {
        Err(step_status)
    }
}

/// php-src's `php_zlib_decode()`: `Err` with zlib's status when it
/// failed. Any encoding (`ZLIB_ENCODING_ANY`) tries raw deflate after a
/// data error.
pub(crate) fn decode_bytes(
    input_bytes: &[u8],
    mut encoding_bits: i64,
    max_length: usize,
) -> Result<Vec<u8>, c_int> {
    if input_bytes.is_empty() {
        return Err(zlib::Z_DATA_ERROR);
    }
    // php-src's input is NUL-terminated, and zlib gets the NUL too.
    let mut terminated_bytes = Vec::with_capacity(input_bytes.len() + 1);
    terminated_bytes.extend_from_slice(input_bytes);
    terminated_bytes.push(0);
    loop {
        let mut zlib_stream = ZlibStream::open_inflate(encoding_bits as c_int)?;
        match inflate_in_rounds(&mut zlib_stream, &terminated_bytes, max_length) {
            Ok(output_bytes) => return Ok(output_bytes),
            Err(zlib::Z_DATA_ERROR) if encoding_bits == ENCODING_ANY => {
                encoding_bits = ENCODING_RAW;
            }
            Err(error_status) => return Err(error_status),
        }
    }
}

/// Makes `extra_count` more bytes of room; false when memory ran out
/// (php-src's memory limit stops the script there; nphp fails the call
/// instead of aborting).
fn grow_output_buffer(output_bytes: &mut Vec<u8>, extra_count: usize) -> bool {
    if output_bytes.try_reserve(extra_count).is_err() {
        return false;
    }
    output_bytes.resize(output_bytes.len() + extra_count, 0);
    true
}

fn report_zlib_error(native_context: &mut dyn NativeContext, error_status: c_int) {
    native_context.report_warning(&zlib::describe_zlib_error(error_status));
}

/// php-src's `PHP_ZLIB_ENCODE_FUNC`: `zlib_encode()` (`default_encoding`
/// `None`) takes the encoding second and the level third; the others take
/// the level second.
fn run_encode_function(
    native_context: &mut dyn NativeContext,
    default_encoding: Option<i64>,
) -> NativeResult {
    let input_text = native_context.read_string_argument(0);
    let (compression_level, encoding_bits) = match default_encoding {
        Some(_) => (
            native_context.read_int_argument(1),
            native_context.read_int_argument(2),
        ),
        None => (
            native_context.read_int_argument(2),
            native_context.read_int_argument(1),
        ),
    };
    let (level_position, encoding_position) = if default_encoding.is_some() {
        (2, 3)
    } else {
        (3, 2)
    };
    if !(-1..=9).contains(&compression_level) {
        return Err(native_context.create_argument_error(
            "ValueError",
            level_position,
            "level",
            "must be between -1 and 9",
        ));
    }
    if ![ENCODING_RAW, ENCODING_GZIP, ENCODING_DEFLATE].contains(&encoding_bits) {
        return Err(native_context.create_argument_error(
            "ValueError",
            encoding_position,
            "encoding",
            "must be one of ZLIB_ENCODING_RAW, ZLIB_ENCODING_GZIP, or ZLIB_ENCODING_DEFLATE",
        ));
    }
    match encode_bytes(
        input_text.get_byte_slice(),
        encoding_bits,
        compression_level,
    ) {
        Ok(output_bytes) => Ok(make_string_value(&output_bytes)),
        Err(error_status) => {
            report_zlib_error(native_context, error_status);
            Ok(PhpValue::Bool(false))
        }
    }
}

/// php-src's `PHP_ZLIB_DECODE_FUNC`.
fn run_decode_function(native_context: &mut dyn NativeContext, encoding_bits: i64) -> NativeResult {
    let input_text = native_context.read_string_argument(0);
    let max_length = native_context.read_int_argument(1);
    if max_length < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "max_length",
            "must be greater than or equal to 0",
        ));
    }
    match decode_bytes(
        input_text.get_byte_slice(),
        encoding_bits,
        max_length as usize,
    ) {
        Ok(output_bytes) => Ok(make_string_value(&output_bytes)),
        Err(error_status) => {
            report_zlib_error(native_context, error_status);
            Ok(PhpValue::Bool(false))
        }
    }
}

/// `zlib_encode(string $data, int $encoding, int $level = -1): string|false`
fn run_zlib_encode(native_context: &mut dyn NativeContext) -> NativeResult {
    run_encode_function(native_context, None)
}

/// `zlib_decode(string $data, int $max_length = 0): string|false`
fn run_zlib_decode(native_context: &mut dyn NativeContext) -> NativeResult {
    run_decode_function(native_context, ENCODING_ANY)
}

/// `gzdeflate(string $data, int $level = -1, int $encoding = ZLIB_ENCODING_RAW): string|false`
fn run_gzdeflate(native_context: &mut dyn NativeContext) -> NativeResult {
    run_encode_function(native_context, Some(ENCODING_RAW))
}

/// `gzencode(string $data, int $level = -1, int $encoding = ZLIB_ENCODING_GZIP): string|false`
fn run_gzencode(native_context: &mut dyn NativeContext) -> NativeResult {
    run_encode_function(native_context, Some(ENCODING_GZIP))
}

/// `gzcompress(string $data, int $level = -1, int $encoding = ZLIB_ENCODING_DEFLATE): string|false`
fn run_gzcompress(native_context: &mut dyn NativeContext) -> NativeResult {
    run_encode_function(native_context, Some(ENCODING_DEFLATE))
}

/// `gzinflate(string $data, int $max_length = 0): string|false`
fn run_gzinflate(native_context: &mut dyn NativeContext) -> NativeResult {
    run_decode_function(native_context, ENCODING_RAW)
}

/// `gzdecode(string $data, int $max_length = 0): string|false`
fn run_gzdecode(native_context: &mut dyn NativeContext) -> NativeResult {
    run_decode_function(native_context, ENCODING_GZIP)
}

/// `gzuncompress(string $data, int $max_length = 0): string|false`
fn run_gzuncompress(native_context: &mut dyn NativeContext) -> NativeResult {
    run_decode_function(native_context, ENCODING_DEFLATE)
}

/// The entries of an options argument (`array|object`): an object's
/// property table, as php-src's `HASH_OF()`.
fn read_option_table(option_value: &PhpValue) -> PhpArray {
    match option_value.resolve_reference() {
        PhpValue::Array(option_array) => option_array,
        PhpValue::Object(option_object) => option_object.get_property_table(),
        _ => PhpArray::create_empty(),
    }
}

fn find_option_value(option_table: &PhpArray, option_name: &str) -> Option<PhpValue> {
    option_table
        .get_value(&ArrayKey::from(option_name))
        .map(PhpValue::resolve_reference)
}

/// php-src's `zlib_create_dictionary_string()`: the `dictionary` option
/// (a string, or an array of strings joined with NUL bytes after each);
/// `Ok(None)` without one.
fn read_dictionary_option(
    native_context: &mut dyn NativeContext,
    option_table: &PhpArray,
) -> Result<Option<Vec<u8>>, NativeError> {
    let Some(option_value) = find_option_value(option_table, "dictionary") else {
        return Ok(None);
    };
    match option_value {
        PhpValue::String(dictionary_text) => Ok(Some(dictionary_text.get_byte_slice().to_vec())),
        PhpValue::Array(dictionary_array) => {
            if dictionary_array.is_empty() {
                return Ok(None);
            }
            let mut dictionary_bytes = Vec::new();
            for (_, entry_value) in dictionary_array.iterate_entry_items() {
                let entry_text =
                    native_context.convert_to_string(&entry_value.resolve_reference())?;
                if entry_text.get_length() == 0 {
                    return Err(native_context.create_argument_error(
                        "ValueError",
                        2,
                        "options",
                        "must not contain empty strings",
                    ));
                }
                if entry_text.get_byte_slice().contains(&0) {
                    return Err(native_context.create_argument_error(
                        "ValueError",
                        2,
                        "options",
                        "must not contain strings with null bytes",
                    ));
                }
                dictionary_bytes.extend_from_slice(entry_text.get_byte_slice());
                dictionary_bytes.push(0);
            }
            Ok(Some(dictionary_bytes))
        }
        other_value => Err(native_context.create_argument_error(
            "TypeError",
            2,
            "options",
            &format!(
                "must be of type zero-terminated string or array, {} given",
                nphp_ext_api::php_stream::describe_value_name(&other_value)
            ),
        )),
    }
}

/// php-src's window adjustment: the encoding's window bits with the
/// window size (logarithm) asked for.
fn adjust_window_bits(encoding_bits: i64, window_size: i64) -> c_int {
    if encoding_bits < 0 {
        (encoding_bits + 15 - window_size) as c_int
    } else {
        (encoding_bits - (15 - window_size)) as c_int
    }
}

/// `inflate_init(int $encoding, array|object $options = []): InflateContext|false`
fn run_inflate_init(native_context: &mut dyn NativeContext) -> NativeResult {
    let encoding_bits = native_context.read_int_argument(0);
    let option_table = read_option_table(&native_context.read_argument(1));
    let window_size = match find_option_value(&option_table, "window") {
        Some(option_value) => native_context.convert_to_int(&option_value),
        None => 15,
    };
    if !(8..=15).contains(&window_size) {
        return Err(NativeError::create_value_error(format!(
            "zlib window size (logarithm) ({window_size}) must be within 8..15"
        )));
    }
    if ![ENCODING_RAW, ENCODING_GZIP, ENCODING_DEFLATE].contains(&encoding_bits) {
        return Err(NativeError::create_value_error(
            "Encoding mode must be ZLIB_ENCODING_RAW, ZLIB_ENCODING_GZIP or ZLIB_ENCODING_DEFLATE",
        ));
    }
    let mut dictionary_bytes = read_dictionary_option(native_context, &option_table)?;
    let context_object = native_context.create_bare_object("InflateContext")?;
    let Ok(mut zlib_stream) =
        ZlibStream::open_inflate(adjust_window_bits(encoding_bits, window_size))
    else {
        native_context.report_warning("Failed allocating zlib.inflate context");
        return Ok(PhpValue::Bool(false));
    };
    if encoding_bits == ENCODING_RAW
        && let Some(raw_dictionary) =
            dictionary_bytes.take_if(|raw_dictionary| !raw_dictionary.is_empty())
        && zlib_stream.set_dictionary(&raw_dictionary) == zlib::Z_DATA_ERROR
    {
        native_context.report_warning(
            "Dictionary does not match expected dictionary (incorrect adler32 hash)",
        );
    }
    if let Some(context_payload) = context_object.get_native_payload()
        && let Some(inflate_payload) = context_payload.as_any().downcast_ref::<InflatePayload>()
    {
        *inflate_payload.inflate_state.borrow_mut() = Some(InflateState {
            zlib_stream,
            dictionary_bytes,
            last_status: zlib::Z_OK,
        });
    }
    Ok(PhpValue::Object(context_object))
}

/// The flush modes `deflate_add()` and `inflate_add()` take.
fn check_flush_mode(
    native_context: &mut dyn NativeContext,
    flush_mode: i64,
) -> Result<c_int, NativeError> {
    match flush_mode as c_int {
        zlib::Z_NO_FLUSH
        | zlib::Z_PARTIAL_FLUSH
        | zlib::Z_SYNC_FLUSH
        | zlib::Z_FULL_FLUSH
        | zlib::Z_BLOCK
        | zlib::Z_FINISH
            if i64::from(flush_mode as c_int) == flush_mode =>
        {
            Ok(flush_mode as c_int)
        }
        _ => Err(native_context.create_argument_error(
            "ValueError",
            3,
            "flush_mode",
            "must be one of ZLIB_NO_FLUSH, ZLIB_PARTIAL_FLUSH, ZLIB_SYNC_FLUSH, ZLIB_FULL_FLUSH, ZLIB_BLOCK, or ZLIB_FINISH",
        )),
    }
}

/// `inflate_add(InflateContext $context, string $data, int $flush_mode = ZLIB_SYNC_FLUSH): string|false`
fn run_inflate_add(native_context: &mut dyn NativeContext) -> NativeResult {
    let context_payload = read_context_payload(native_context, 0);
    let input_text = native_context.read_string_argument(1);
    let flush_argument = native_context.read_int_argument(2);
    let flush_mode = check_flush_mode(native_context, flush_argument)?;
    let Some(context_payload) = context_payload else {
        return Ok(PhpValue::Bool(false));
    };
    let Some(inflate_payload) = context_payload.as_any().downcast_ref::<InflatePayload>() else {
        return Ok(PhpValue::Bool(false));
    };
    let mut state_guard = inflate_payload.inflate_state.borrow_mut();
    let Some(inflate_state) = state_guard.as_mut() else {
        return Ok(PhpValue::Bool(false));
    };
    // Reset lazily, so the read length stays until the next call.
    if inflate_state.last_status == zlib::Z_STREAM_END {
        inflate_state.last_status = zlib::Z_OK;
        inflate_state.zlib_stream.reset_stream();
    }
    let input_bytes = input_text.get_byte_slice();
    if input_bytes.is_empty() && flush_mode != zlib::Z_FINISH {
        return Ok(make_string_value(b""));
    }
    let mut output_bytes = vec![0u8; input_bytes.len().max(INFLATE_CHUNK_SIZE)];
    let mut input_offset = 0;
    let mut used_count = 0;
    loop {
        let step_outcome = inflate_state.zlib_stream.run_step(
            &input_bytes[input_offset..],
            &mut output_bytes[used_count..],
            flush_mode,
        );
        input_offset += step_outcome.read_count;
        used_count += step_outcome.written_count;
        inflate_state.last_status = step_outcome.step_status;
        let is_output_full = used_count == output_bytes.len();
        match step_outcome.step_status {
            zlib::Z_OK if is_output_full => {
                if !grow_output_buffer(&mut output_bytes, INFLATE_CHUNK_SIZE) {
                    drop(state_guard);
                    report_zlib_error(native_context, zlib::Z_MEM_ERROR);
                    return Ok(PhpValue::Bool(false));
                }
            }
            zlib::Z_OK | zlib::Z_STREAM_END => break,
            zlib::Z_BUF_ERROR if flush_mode == zlib::Z_FINISH && is_output_full => {
                if !grow_output_buffer(&mut output_bytes, INFLATE_CHUNK_SIZE) {
                    drop(state_guard);
                    report_zlib_error(native_context, zlib::Z_MEM_ERROR);
                    return Ok(PhpValue::Bool(false));
                }
            }
            zlib::Z_BUF_ERROR => break,
            zlib::Z_NEED_DICT => match inflate_state.dictionary_bytes.take() {
                Some(dictionary_bytes) => {
                    if inflate_state.zlib_stream.set_dictionary(&dictionary_bytes)
                        == zlib::Z_DATA_ERROR
                    {
                        drop(state_guard);
                        native_context.report_warning(
                            "Dictionary does not match expected dictionary (incorrect adler32 hash)",
                        );
                        return Ok(PhpValue::Bool(false));
                    }
                }
                None => {
                    drop(state_guard);
                    native_context.report_warning(
                        "Inflating this data requires a preset dictionary, please specify it in the options array of inflate_init()",
                    );
                    return Ok(PhpValue::Bool(false));
                }
            },
            error_status => {
                drop(state_guard);
                report_zlib_error(native_context, error_status);
                return Ok(PhpValue::Bool(false));
            }
        }
    }
    output_bytes.truncate(used_count);
    Ok(make_string_value(&output_bytes))
}

/// `inflate_get_status(InflateContext $context): int`
fn run_inflate_get_status(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(read_inflate_value(
        native_context,
        |inflate_state| i64::from(inflate_state.last_status),
    )))
}

/// `inflate_get_read_len(InflateContext $context): int`
fn run_inflate_get_read_len(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(read_inflate_value(
        native_context,
        |inflate_state| inflate_state.zlib_stream.get_total_in() as i64,
    )))
}

fn read_inflate_value(
    native_context: &mut dyn NativeContext,
    read_state: impl Fn(&InflateState) -> i64,
) -> i64 {
    read_context_payload(native_context, 0)
        .and_then(|context_payload| {
            let inflate_payload = context_payload.as_any().downcast_ref::<InflatePayload>()?;
            let state_guard = inflate_payload.inflate_state.borrow();
            state_guard.as_ref().map(&read_state)
        })
        .unwrap_or(0)
}

/// `deflate_init(int $encoding, array|object $options = []): DeflateContext|false`
fn run_deflate_init(native_context: &mut dyn NativeContext) -> NativeResult {
    let encoding_bits = native_context.read_int_argument(0);
    let option_table = read_option_table(&native_context.read_argument(1));
    let mut read_int_option =
        |option_name: &str, default_value: i64| match find_option_value(&option_table, option_name)
        {
            Some(option_value) => native_context.convert_to_int(&option_value),
            None => default_value,
        };
    let compression_level = read_int_option("level", -1);
    if !(-1..=9).contains(&compression_level) {
        return Err(NativeError::create_value_error(
            "deflate_init(): \"level\" option must be between -1 and 9",
        ));
    }
    let memory_level = read_int_option("memory", 8);
    if !(1..=9).contains(&memory_level) {
        return Err(NativeError::create_value_error(
            "deflate_init(): \"memory\" option must be between 1 and 9",
        ));
    }
    let window_size = read_int_option("window", 15);
    if !(8..=15).contains(&window_size) {
        return Err(NativeError::create_value_error(
            "deflate_init(): \"window\" option must be between 8 and 15",
        ));
    }
    let compression_strategy = read_int_option("strategy", i64::from(zlib::Z_DEFAULT_STRATEGY));
    if ![
        zlib::Z_FILTERED,
        zlib::Z_HUFFMAN_ONLY,
        zlib::Z_RLE,
        zlib::Z_FIXED,
        zlib::Z_DEFAULT_STRATEGY,
    ]
    .map(i64::from)
    .contains(&compression_strategy)
    {
        return Err(NativeError::create_value_error(
            "deflate_init(): \"strategy\" option must be one of ZLIB_FILTERED, ZLIB_HUFFMAN_ONLY, ZLIB_RLE, ZLIB_FIXED, or ZLIB_DEFAULT_STRATEGY",
        ));
    }
    if ![ENCODING_RAW, ENCODING_GZIP, ENCODING_DEFLATE].contains(&encoding_bits) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "encoding",
            "must be one of ZLIB_ENCODING_RAW, ZLIB_ENCODING_GZIP, or ZLIB_ENCODING_DEFLATE",
        ));
    }
    let dictionary_bytes = read_dictionary_option(native_context, &option_table)?;
    let context_object = native_context.create_bare_object("DeflateContext")?;
    let Ok(mut zlib_stream) = ZlibStream::open_deflate(
        compression_level as c_int,
        adjust_window_bits(encoding_bits, window_size),
        memory_level as c_int,
        compression_strategy as c_int,
    ) else {
        native_context.report_warning("Failed allocating zlib.deflate context");
        return Ok(PhpValue::Bool(false));
    };
    if let Some(dictionary_bytes) = dictionary_bytes {
        zlib_stream.set_dictionary(&dictionary_bytes);
    }
    if let Some(context_payload) = context_object.get_native_payload()
        && let Some(deflate_payload) = context_payload.as_any().downcast_ref::<DeflatePayload>()
    {
        *deflate_payload.deflate_state.borrow_mut() = Some(zlib_stream);
    }
    Ok(PhpValue::Object(context_object))
}

/// `deflate_add(DeflateContext $context, string $data, int $flush_mode = ZLIB_SYNC_FLUSH): string|false`
fn run_deflate_add(native_context: &mut dyn NativeContext) -> NativeResult {
    let context_payload = read_context_payload(native_context, 0);
    let input_text = native_context.read_string_argument(1);
    let flush_argument = native_context.read_int_argument(2);
    let flush_mode = check_flush_mode(native_context, flush_argument)?;
    let input_bytes = input_text.get_byte_slice();
    if input_bytes.is_empty() && flush_mode != zlib::Z_FINISH {
        return Ok(make_string_value(b""));
    }
    let Some(context_payload) = context_payload else {
        return Ok(PhpValue::Bool(false));
    };
    let Some(deflate_payload) = context_payload.as_any().downcast_ref::<DeflatePayload>() else {
        return Ok(PhpValue::Bool(false));
    };
    let mut state_guard = deflate_payload.deflate_state.borrow_mut();
    let Some(zlib_stream) = state_guard.as_mut() else {
        return Ok(PhpValue::Bool(false));
    };
    let mut output_bytes = vec![0u8; guess_buffer_size(input_bytes.len()).max(64)];
    let mut input_offset = 0;
    let mut used_count = 0;
    let step_status = loop {
        // More room: 64 bytes at a time, as php-src grows it.
        if used_count == output_bytes.len() && !grow_output_buffer(&mut output_bytes, 64) {
            break zlib::Z_MEM_ERROR;
        }
        let step_outcome = zlib_stream.run_step(
            &input_bytes[input_offset..],
            &mut output_bytes[used_count..],
            flush_mode,
        );
        input_offset += step_outcome.read_count;
        used_count += step_outcome.written_count;
        if step_outcome.step_status != zlib::Z_OK || used_count != output_bytes.len() {
            break step_outcome.step_status;
        }
    };
    match step_status {
        zlib::Z_OK => {}
        zlib::Z_STREAM_END => zlib_stream.reset_stream(),
        error_status => {
            drop(state_guard);
            native_context.report_warning(&format!(
                "zlib error ({})",
                zlib::describe_zlib_error(error_status)
            ));
            return Ok(PhpValue::Bool(false));
        }
    }
    output_bytes.truncate(used_count);
    Ok(make_string_value(&output_bytes))
}

/// The output compression of one request: the coding the client accepts
/// and `ob_gzhandler()`'s deflate state.
#[derive(Default)]
struct OutputCompressionState {
    /// `ZLIBG(compression_coding)`: 0 until found, then the encoding.
    compression_coding: i64,
    gzhandler_state: Option<OutputCompressor>,
}

/// php-src's `php_zlib_context` of the output handler.
#[derive(Default)]
struct OutputCompressor {
    zlib_stream: Option<ZlibStream>,
    pending_bytes: Vec<u8>,
}

/// php-src's `php_zlib_output_encoding()`: the encoding the client's
/// `Accept-Encoding` asks for (gzip first), 0 for none.
fn find_output_encoding(native_context: &mut dyn NativeContext) -> i64 {
    let compression_state = native_context
        .get_extension_state()
        .get_state::<OutputCompressionState>();
    if compression_state.compression_coding == 0
        && let Some(accept_encoding) = std::env::var_os("HTTP_ACCEPT_ENCODING")
    {
        let accept_bytes = accept_encoding.as_encoded_bytes();
        if accept_bytes
            .windows(4)
            .any(|window_bytes| window_bytes == b"gzip")
        {
            compression_state.compression_coding = ENCODING_GZIP;
        } else if accept_bytes
            .windows(7)
            .any(|window_bytes| window_bytes == b"deflate")
        {
            compression_state.compression_coding = ENCODING_DEFLATE;
        }
    }
    compression_state.compression_coding
}

/// php-src's `php_zlib_output_handler_ex()`: the compressed output of one
/// call; `Err` when zlib failed.
fn compress_output_chunk(
    output_compressor: &mut OutputCompressor,
    compression_level: i64,
    compression_coding: i64,
    handler_flags: i64,
    input_bytes: &[u8],
) -> Result<Vec<u8>, ()> {
    let open_stream = || {
        ZlibStream::open_deflate(
            compression_level as c_int,
            compression_coding as c_int,
            zlib::MAX_MEM_LEVEL,
            zlib::Z_DEFAULT_STRATEGY,
        )
        .map_err(|_| ())
    };
    if handler_flags & OUTPUT_HANDLER_START != 0 {
        output_compressor.zlib_stream = Some(open_stream()?);
    }
    if handler_flags & OUTPUT_HANDLER_CLEAN != 0 {
        output_compressor.zlib_stream = None;
        if handler_flags & OUTPUT_HANDLER_FINAL != 0 {
            return Ok(Vec::new());
        }
        output_compressor.zlib_stream = Some(open_stream()?);
        output_compressor.pending_bytes.clear();
        return Ok(Vec::new());
    }
    output_compressor
        .pending_bytes
        .extend_from_slice(input_bytes);
    let mut output_bytes = vec![0u8; guess_buffer_size(input_bytes.len())];
    let flush_mode = if handler_flags & OUTPUT_HANDLER_FINAL != 0 {
        zlib::Z_FINISH
    } else if handler_flags & OUTPUT_HANDLER_FLUSH != 0 {
        zlib::Z_FULL_FLUSH
    } else {
        zlib::Z_SYNC_FLUSH
    };
    let Some(zlib_stream) = output_compressor.zlib_stream.as_mut() else {
        return Err(());
    };
    let step_outcome = zlib_stream.run_step(
        &output_compressor.pending_bytes,
        &mut output_bytes,
        flush_mode,
    );
    match step_outcome.step_status {
        zlib::Z_OK if flush_mode != zlib::Z_FINISH => {}
        zlib::Z_STREAM_END => {}
        _ => {
            output_compressor.zlib_stream = None;
            return Err(());
        }
    }
    output_compressor
        .pending_bytes
        .drain(..step_outcome.read_count);
    output_bytes.truncate(step_outcome.written_count);
    if handler_flags & OUTPUT_HANDLER_FINAL != 0 {
        output_compressor.zlib_stream = None;
    }
    Ok(output_bytes)
}

/// `ob_gzhandler(string $data, int $flags): string|false`: false when the
/// client accepts no compressed output (always, from the command line
/// without `HTTP_ACCEPT_ENCODING`).
fn run_ob_gzhandler(native_context: &mut dyn NativeContext) -> NativeResult {
    let input_text = native_context.read_string_argument(0);
    let handler_flags = native_context.read_int_argument(1);
    let compression_coding = find_output_encoding(native_context);
    if compression_coding == 0 {
        return Ok(PhpValue::Bool(false));
    }
    let compression_level = native_context
        .read_ini_value(OUTPUT_COMPRESSION_LEVEL_SETTING)
        .map(|level_text| {
            nphp_ext_api::nphp_runtime::value_conversion::convert_to_int(
                &PhpValue::String(level_text),
                &mut Vec::new(),
            )
        })
        .unwrap_or(-1);
    let compression_state = native_context
        .get_extension_state()
        .get_state::<OutputCompressionState>();
    let output_compressor = compression_state
        .gzhandler_state
        .get_or_insert_with(OutputCompressor::default);
    match compress_output_chunk(
        output_compressor,
        compression_level,
        compression_coding,
        handler_flags,
        input_text.get_byte_slice(),
    ) {
        Ok(output_bytes) => Ok(make_string_value(&output_bytes)),
        Err(()) => {
            compression_state.gzhandler_state = None;
            Ok(PhpValue::Bool(false))
        }
    }
}

/// Whether `zlib.output_compression` is on (php-src's
/// `OnUpdate_zlib_output_compression()`: "on", "off" or a size).
fn is_output_compression_on(native_context: &dyn NativeContext) -> bool {
    let Some(setting_text) = native_context.read_ini_value("zlib.output_compression") else {
        return false;
    };
    let setting_bytes = setting_text.get_byte_slice();
    if setting_bytes.eq_ignore_ascii_case(b"on") {
        return true;
    }
    if setting_bytes.eq_ignore_ascii_case(b"off") {
        return false;
    }
    let digit_count = setting_bytes
        .iter()
        .skip_while(|setting_byte| setting_byte.is_ascii_whitespace())
        .take_while(|setting_byte| setting_byte.is_ascii_digit())
        .filter(|setting_byte| **setting_byte != b'0')
        .count();
    digit_count > 0
}

/// `zlib_get_coding_type(): string|false`: the coding of the output
/// compression, which php-src finds when `zlib.output_compression` turns
/// on (nphp: when it is on here).
fn run_zlib_get_coding_type(native_context: &mut dyn NativeContext) -> NativeResult {
    if is_output_compression_on(native_context) {
        find_output_encoding(native_context);
    }
    let compression_state = native_context
        .get_extension_state()
        .get_state::<OutputCompressionState>();
    Ok(match compression_state.compression_coding {
        ENCODING_GZIP => make_string_value(b"gzip"),
        ENCODING_DEFLATE => make_string_value(b"deflate"),
        _ => PhpValue::Bool(false),
    })
}

/// The text of a PHP string up to its first NUL, as C reads it.
pub(crate) fn cut_at_nul(text_bytes: &[u8]) -> &[u8] {
    match text_bytes.iter().position(|text_byte| *text_byte == 0) {
        Some(nul_index) => &text_bytes[..nul_index],
        None => text_bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_encode_then_decode_each_format() {
        let source_bytes = b"The quick brown fox jumps over the lazy dog".repeat(20);
        for encoding_bits in [ENCODING_RAW, ENCODING_GZIP, ENCODING_DEFLATE] {
            let packed_bytes = encode_bytes(&source_bytes, encoding_bits, -1).unwrap();
            assert_eq!(
                decode_bytes(&packed_bytes, encoding_bits, 0).unwrap(),
                source_bytes
            );
            assert_eq!(
                decode_bytes(&packed_bytes, ENCODING_ANY, 0).unwrap(),
                source_bytes
            );
        }
    }

    #[test]
    fn test_decode_rejects_garbage_and_limits() {
        assert_eq!(
            decode_bytes(b"not compressed", ENCODING_DEFLATE, 0),
            Err(zlib::Z_DATA_ERROR)
        );
        assert_eq!(decode_bytes(b"", ENCODING_ANY, 0), Err(zlib::Z_DATA_ERROR));
        let packed_bytes = encode_bytes(&[b'a'; 1000], ENCODING_DEFLATE, 9).unwrap();
        assert_eq!(
            decode_bytes(&packed_bytes, ENCODING_DEFLATE, 10),
            Err(zlib::Z_MEM_ERROR)
        );
    }
}
