//! PHP's `exif` extension, ported from php-src's `ext/exif/exif.c`
//! (PHP 8.5.13): `exif_read_data()`, `exif_thumbnail()`,
//! `exif_imagetype()` and `exif_tagname()`.
//!
//! The parser (`exif_reader`) is php-src's, step for step: JPEG markers,
//! TIFF (Intel and Motorola), the EXIF, GPS and interoperability IFDs, the
//! maker notes of every vendor table php-src knows, HEIF's `meta` box,
//! thumbnails, the `UserComment` and Windows XP text fields and the
//! `exif.*` encoding settings. Its warnings, notices, limits (10 messages,
//! 1000 tags, 10 nesting levels) and quirks are php-src's too. Where
//! php-src works on pointers into the file's sections, the port works on
//! offsets into the same sections, with every php-src bounds check kept
//! (`exif_offset_info`), and reads past a buffer as zero bytes, so no
//! input can make it panic.
//!
//! The file is read whole through nphp's file access or streams (a path,
//! a URL or a stream resource), then parsed from memory as php-src parses
//! its stream: same sizes, same seeks, same short reads. Text conversion
//! (`exif.encode_unicode`, ...) is mbstring's (`EXIF_USE_MBSTRING` is 1,
//! as for the reference PHP): libmbfl's `mb_fast_convert()` with
//! mbstring's current substitution character.

mod exif_output;
mod exif_reader;
mod tag_table;
mod text_encoding;

use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::rc::Rc;

use nphp_ext_api::php_stream::{self, PhpStream, SEEK_END, SEEK_SET, StreamOpenFlag};
use nphp_ext_api::{
    ExtensionModule, FileKind, IniCheckDiagnostic, IniEntry, NativeContext, NativeContextShortcut,
    NativeError, NativeHandler, NativeResult, PhpString, PhpValue, make_string_value,
};
use nphp_ext_standard::image_size::{IMAGE_FILETYPE_UNKNOWN, ImageStream, find_image_type};

use crate::exif_reader::{ExifReader, FileStream, SourceDescription};

/// The `exif` extension.
pub static EXIF_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "exif",
    extension_version: "8.5.13",
    stub_source: include_str!("exif.stub.php"),
    function_items: EXIF_FUNCTION_ITEMS,
    method_items: &[],
    class_items: &[],
    constant_items: None,
    ini_items: EXIF_INI_ITEMS,
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

pub(crate) const ENCODE_UNICODE_SETTING: &str = "exif.encode_unicode";
pub(crate) const DECODE_UNICODE_MOTOROLA_SETTING: &str = "exif.decode_unicode_motorola";
pub(crate) const DECODE_UNICODE_INTEL_SETTING: &str = "exif.decode_unicode_intel";
pub(crate) const ENCODE_JIS_SETTING: &str = "exif.encode_jis";
pub(crate) const DECODE_JIS_MOTOROLA_SETTING: &str = "exif.decode_jis_motorola";
pub(crate) const DECODE_JIS_INTEL_SETTING: &str = "exif.decode_jis_intel";

/// php-src's `PHP_INI_BEGIN()` list for exif.
const EXIF_INI_ITEMS: &[IniEntry] = &[
    IniEntry {
        setting_name: ENCODE_UNICODE_SETTING,
        default_value: "ISO-8859-15",
        check_value: Some(check_encode_setting),
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: DECODE_UNICODE_MOTOROLA_SETTING,
        default_value: "UCS-2BE",
        check_value: Some(check_decode_setting),
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: DECODE_UNICODE_INTEL_SETTING,
        default_value: "UCS-2LE",
        check_value: Some(check_decode_setting),
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: ENCODE_JIS_SETTING,
        default_value: "",
        check_value: Some(check_encode_setting),
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: DECODE_JIS_MOTOROLA_SETTING,
        default_value: "JIS",
        check_value: Some(check_decode_setting),
        setting_deprecation: None,
    },
    IniEntry {
        setting_name: DECODE_JIS_INTEL_SETTING,
        default_value: "JIS",
        check_value: Some(check_decode_setting),
        setting_deprecation: None,
    },
];

const EXIF_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("exif_tagname", run_exif_tagname),
    ("exif_read_data", run_exif_read_data),
    ("exif_thumbnail", run_exif_thumbnail),
    ("exif_imagetype", run_exif_imagetype),
];

/// php-src's `OnUpdateEncode`: an empty value is accepted as it is.
fn check_encode_setting(new_value: &PhpString, current_value: &PhpString) -> Result<(), String> {
    if new_value.is_empty() {
        return Ok(());
    }
    check_decode_setting(new_value, current_value)
}

/// php-src's `OnUpdateDecode`: the value must be a list of encodings
/// mbstring knows (`php_mb_parse_encoding_list()`, which warns about the
/// first unknown one).
fn check_decode_setting(new_value: &PhpString, _current_value: &PhpString) -> Result<(), String> {
    let Some(invalid_name) = text_encoding::find_invalid_list_encoding(new_value.get_byte_slice())
    else {
        return Ok(());
    };
    nphp_ext_api::report_ini_diagnostic(IniCheckDiagnostic {
        diagnostic_level: nphp_ext_api::DiagnosticLevel::Warning,
        diagnostic_message: format!(
            "INI setting contains invalid encoding \"{}\"",
            String::from_utf8_lossy(&invalid_name)
        ),
        has_function_prefix: true,
    });
    Err(format!(
        "Illegal encoding ignored: '{}'",
        String::from_utf8_lossy(cut_at_nul(new_value.get_byte_slice()))
    ))
}

/// The bytes before the first NUL, as C reads a string.
pub(crate) fn cut_at_nul(text_bytes: &[u8]) -> &[u8] {
    match text_bytes.iter().position(|text_byte| *text_byte == 0) {
        Some(nul_index) => &text_bytes[..nul_index],
        None => text_bytes,
    }
}

/// `exif_tagname(int $index): string|false`
fn run_exif_tagname(native_context: &mut dyn NativeContext) -> NativeResult {
    let tag_index = native_context.read_int_argument(0);
    // php-src passes the index to an `int` parameter.
    let tag_number = tag_index as i32;
    let tag_name = if (0..=0xFFFF).contains(&tag_number) {
        exif_reader::find_tag_name(tag_number as u32, tag_table::IFD_TAG_ITEMS)
    } else {
        None
    };
    match tag_name {
        Some(tag_name) if tag_index >= 0 => Ok(make_string_value(tag_name.as_bytes())),
        _ => Ok(PhpValue::Bool(false)),
    }
}

/// php-src's `exif_read_data()`'s and `exif_thumbnail()`'s first
/// argument: a stream resource, or a file name (`try_convert_to_string`).
enum FileArgument {
    StreamResource(Rc<PhpStream>),
    FilePath(PhpString),
}

fn read_file_argument(native_context: &mut dyn NativeContext) -> Result<FileArgument, NativeError> {
    let argument_value = native_context.read_argument(0).resolve_reference();
    if let PhpValue::Resource(resource_handle) = &argument_value {
        return match PhpStream::find_resource_stream(resource_handle) {
            Some(php_stream) => Ok(FileArgument::StreamResource(php_stream)),
            None => {
                let function_name = native_context.get_function_name();
                Err(NativeError::create_type_error(format!(
                    "{function_name}(): supplied resource is not a valid stream resource"
                )))
            }
        };
    }
    let path_text = native_context.convert_to_string(&argument_value)?;
    if path_text.is_empty() {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "file",
            "must not be empty",
        ));
    }
    if path_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "file",
            "must not contain any null bytes",
        ));
    }
    Ok(FileArgument::FilePath(path_text))
}

/// php-src's `exif_read_from_file()` and `exif_read_from_stream()`: the
/// image's bytes and what `exif_read_from_impl()` learns about the file,
/// or `None` after "Unable to open file".
fn open_file_source(
    native_context: &mut dyn NativeContext,
    file_argument: &FileArgument,
) -> Result<Option<SourceDescription>, NativeError> {
    match file_argument {
        FileArgument::StreamResource(php_stream) => {
            Ok(Some(read_stream_source(native_context, php_stream, true)))
        }
        FileArgument::FilePath(path_text) => {
            let path_bytes = path_text.get_byte_slice();
            if php_stream::needs_stream_open(native_context, path_bytes) {
                let open_flag = StreamOpenFlag::default();
                let Some(resource_handle) =
                    php_stream::open_stream(native_context, path_bytes, b"rb", open_flag, None)?
                else {
                    native_context.report_warning("Unable to open file");
                    return Ok(None);
                };
                let Some(php_stream) = PhpStream::find_resource_stream(&resource_handle) else {
                    native_context.report_warning("Unable to open file");
                    return Ok(None);
                };
                let file_source = read_stream_source(native_context, &php_stream, false);
                php_stream::close_stream_resource(native_context, &resource_handle);
                return Ok(Some(file_source));
            }
            Ok(read_plain_source(native_context, path_bytes))
        }
    }
}

/// A plain file opened by name: php-src's plain-files stream, with its
/// `stat()` of the path.
fn read_plain_source(
    native_context: &mut dyn NativeContext,
    path_bytes: &[u8],
) -> Option<SourceDescription> {
    let file_access = native_context.get_file_access();
    let file_path = Path::new(std::ffi::OsStr::from_bytes(path_bytes));
    let Ok(file_metadata) = file_access.read_file_metadata(file_path, true) else {
        native_context.report_warning("Unable to open file");
        return None;
    };
    if file_metadata.file_kind != FileKind::PlainFile {
        // open(2) of a directory or a device succeeds; php-src's stat()
        // check then refuses it.
        return Some(SourceDescription::create_refused());
    }
    let Ok(file_bytes) = file_access.read_file_bytes(file_path) else {
        native_context.report_warning("Unable to open file");
        return None;
    };
    Some(SourceDescription {
        file_stream: FileStream::create_stream(file_bytes),
        file_name: Some(find_base_name(path_bytes).to_vec()),
        file_date_time: file_metadata.modify_time,
        file_size: file_metadata.file_size,
        is_refused: false,
        stream_position: 0,
    })
}

/// php-src's `exif_read_from_stream()` up to the scan: rewinds the stream
/// (when it isn't at the start), takes the file's name, time and size
/// from `stat()` of a plain file's path or the size from seeking to the
/// end, and reads the stream's bytes.
fn read_stream_source(
    native_context: &mut dyn NativeContext,
    php_stream: &Rc<PhpStream>,
    is_caller_stream: bool,
) -> SourceDescription {
    let old_position = php_stream.get_position();
    if old_position != 0 {
        php_stream.seek_position(native_context, 0, SEEK_SET);
    }
    let meta_description = php_stream.describe_meta_data();
    let mut file_name = None;
    let mut file_date_time = 0;
    let mut file_size = 0u64;
    if meta_description.stream_type == "STDIO" {
        if let Some(uri_bytes) = &meta_description.uri_text {
            let file_access = native_context.get_file_access();
            let file_path = Path::new(std::ffi::OsStr::from_bytes(uri_bytes));
            if let Ok(file_metadata) = file_access.read_file_metadata(file_path, true) {
                if file_metadata.file_kind != FileKind::PlainFile {
                    let mut refused_source = SourceDescription::create_refused();
                    refused_source.stream_position = if is_caller_stream {
                        old_position.max(0) as u64
                    } else {
                        0
                    };
                    return refused_source;
                }
                file_name = Some(find_base_name(uri_bytes).to_vec());
                file_date_time = file_metadata.modify_time;
                file_size = file_metadata.file_size;
            }
        }
    } else {
        php_stream.seek_position(native_context, 0, SEEK_END);
        file_size = php_stream.get_position().max(0) as u64;
        php_stream.seek_position(native_context, 0, SEEK_SET);
    }
    // php-src reads nothing from a file smaller than 2 bytes.
    let file_bytes = if file_size >= 2 {
        php_stream.read_remaining(native_context, None)
    } else {
        Vec::new()
    };
    SourceDescription {
        file_stream: FileStream::create_stream(file_bytes),
        file_name,
        file_date_time,
        file_size,
        is_refused: false,
        stream_position: if is_caller_stream {
            old_position.max(0) as u64
        } else {
            0
        },
    }
}

/// Puts a caller's stream where php-src leaves it: back at its old
/// position, or (when it was at the start) where the parser stopped.
fn restore_stream_position(
    native_context: &mut dyn NativeContext,
    file_argument: &FileArgument,
    old_position: u64,
    parser_position: u64,
) {
    if let FileArgument::StreamResource(php_stream) = file_argument {
        let target_position = if old_position != 0 {
            old_position
        } else {
            parser_position
        };
        if php_stream.get_position() != target_position as i64 {
            php_stream.seek_position(native_context, target_position as i64, SEEK_SET);
        }
    }
}

/// php-src's `php_basename()` (in the C locale): the last part of a path.
fn find_base_name(path_bytes: &[u8]) -> &[u8] {
    let mut end_index = path_bytes.len();
    while end_index > 0 && path_bytes[end_index - 1] == b'/' {
        end_index -= 1;
    }
    let trimmed_path = &path_bytes[..end_index];
    match trimmed_path
        .iter()
        .rposition(|path_byte| *path_byte == b'/')
    {
        Some(slash_index) => &trimmed_path[slash_index + 1..],
        None => trimmed_path,
    }
}

/// Runs the parser over a source: php-src's `exif_read_from_impl()`.
fn read_exif_source<'context>(
    native_context: &'context mut dyn NativeContext,
    file_source: SourceDescription,
    read_thumbnail: bool,
) -> (ExifReader<'context>, bool) {
    let is_refused = file_source.is_refused;
    let mut exif_reader = ExifReader::create_reader(native_context, file_source, read_thumbnail);
    if is_refused {
        exif_reader.report_exif_error(false, "Not a file".to_string());
        return (exif_reader, false);
    }
    let scan_result = exif_reader.scan_file_header();
    (exif_reader, scan_result)
}

/// `exif_read_data($file, ?string $required_sections = null, bool $as_arrays = false, bool $read_thumbnail = false): array|false`
fn run_exif_read_data(native_context: &mut dyn NativeContext) -> NativeResult {
    let file_argument = read_file_argument(native_context)?;
    let required_sections = native_context.read_optional_string_argument(1);
    let as_arrays = native_context.read_bool_argument(2);
    let read_thumbnail = native_context.read_bool_argument(3);
    let sections_needed = match &required_sections {
        Some(section_text) => exif_output::parse_section_list(section_text.get_byte_slice()),
        None => 0,
    };
    let Some(file_source) = open_file_source(native_context, &file_argument)? else {
        return Ok(PhpValue::Bool(false));
    };
    let old_position = file_source.stream_position;
    let (mut exif_reader, scan_result) =
        read_exif_source(native_context, file_source, read_thumbnail);
    let parser_position = exif_reader.get_stream_position();
    let read_result = exif_reader.build_read_result(scan_result, sections_needed, as_arrays);
    drop(exif_reader);
    restore_stream_position(
        native_context,
        &file_argument,
        old_position,
        parser_position,
    );
    if nphp_ext_api::nphp_runtime::allocation_counter::has_pending_limit_error() {
        return Err(NativeError::create_limit_error());
    }
    Ok(read_result)
}

/// `exif_thumbnail($file, &$width = null, &$height = null, &$image_type = null): string|false`
fn run_exif_thumbnail(native_context: &mut dyn NativeContext) -> NativeResult {
    let file_argument = read_file_argument(native_context)?;
    let wants_width = native_context.is_argument_passed(1);
    let wants_height = native_context.is_argument_passed(2);
    let wants_type = native_context.is_argument_passed(3);
    let Some(file_source) = open_file_source(native_context, &file_argument)? else {
        return Ok(PhpValue::Bool(false));
    };
    let old_position = file_source.stream_position;
    let (mut exif_reader, scan_result) = read_exif_source(native_context, file_source, true);
    let parser_position = exif_reader.get_stream_position();
    let thumbnail_result = if scan_result {
        exif_reader.take_thumbnail_result(wants_width || wants_height)
    } else {
        None
    };
    drop(exif_reader);
    restore_stream_position(
        native_context,
        &file_argument,
        old_position,
        parser_position,
    );
    if nphp_ext_api::nphp_runtime::allocation_counter::has_pending_limit_error() {
        return Err(NativeError::create_limit_error());
    }
    let Some(thumbnail_result) = thumbnail_result else {
        return Ok(PhpValue::Bool(false));
    };
    if wants_width {
        native_context
            .write_reference_argument(1, PhpValue::Int(thumbnail_result.thumbnail_width as i64));
    }
    if wants_height {
        native_context
            .write_reference_argument(2, PhpValue::Int(thumbnail_result.thumbnail_height as i64));
    }
    if wants_type {
        native_context.write_reference_argument(3, PhpValue::Int(thumbnail_result.thumbnail_type));
    }
    Ok(make_string_value(&thumbnail_result.thumbnail_bytes))
}

/// `exif_imagetype(string $filename): int|false`
fn run_exif_imagetype(native_context: &mut dyn NativeContext) -> NativeResult {
    let path_text = native_context.read_string_argument(0);
    if path_text.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "filename",
            "must not contain any null bytes",
        ));
    }
    let open_flag = StreamOpenFlag {
        report_errors: true,
        ..StreamOpenFlag::default()
    };
    let Some(resource_handle) = php_stream::open_stream(
        native_context,
        path_text.get_byte_slice(),
        b"rb",
        open_flag,
        None,
    )?
    else {
        return Ok(PhpValue::Bool(false));
    };
    let image_bytes = match PhpStream::find_resource_stream(&resource_handle) {
        Some(php_stream) => php_stream.read_remaining(native_context, None),
        None => Vec::new(),
    };
    php_stream::close_stream_resource(native_context, &resource_handle);
    let mut image_stream = ImageStream::create_stream(&image_bytes, false);
    let image_type = find_image_type(
        native_context,
        &mut image_stream,
        path_text.get_byte_slice(),
    );
    if image_type == IMAGE_FILETYPE_UNKNOWN {
        return Ok(PhpValue::Bool(false));
    }
    Ok(PhpValue::Int(image_type))
}
