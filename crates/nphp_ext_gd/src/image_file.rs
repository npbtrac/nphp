//! Making images, reading them from files and strings, and writing them
//! (php-src's `imagecreate*()`, `_php_image_create_from()`,
//! `_php_image_create_from_string()`, `_php_image_output()`,
//! `create_output_context()` and the `image<format>()` functions).
//!
//! php-src reads a plain file through a `FILE*` and any other stream into
//! memory; nphp reads every file through its streams into memory and
//! gives libgd the bytes (`gdNewDynamicCtxEx()`), which decodes them the
//! same way. Written images are made in memory (`gdNewDynamicCtx()`) and
//! then sent to the output, the file or the stream.

use std::ffi::{CString, c_int, c_void};

use nphp_ext_api::php_stream::{self, PhpStream, StreamOpenFlag};
use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpString, PhpValue,
    ResourceHandle,
};
use nphp_libgd_sys as gd_sys;

use crate::{
    create_image_value, create_type_error, create_value_error, read_image_argument,
    report_gd_messages, run_gd_call,
};

/// The image formats php-src's `_php_image_create_from()` reads.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ImageKind {
    GifImage,
    JpegImage,
    PngImage,
    WebpImage,
    XbmImage,
    WbmpImage,
    GdFormat,
    Gd2Format,
    Gd2Part,
    BmpImage,
    TgaImage,
}

const INT_MAX_VALUE: i64 = i32::MAX as i64;

/// The flags php-src opens image files with (`REPORT_ERRORS|IGNORE_PATH`).
const IMAGE_OPEN_FLAG: StreamOpenFlag = StreamOpenFlag {
    use_include_path: false,
    report_errors: true,
    is_for_include: false,
    is_header_only: false,
};

fn run_create_blank(native_context: &mut dyn NativeContext, is_true_color: bool) -> NativeResult {
    let image_width = native_context.read_int_argument(0);
    let image_height = native_context.read_int_argument(1);
    if image_width <= 0 || image_width >= INT_MAX_VALUE {
        return Err(create_value_error(
            native_context,
            1,
            "width",
            "must be greater than 0",
        ));
    }
    if image_height <= 0 || image_height >= INT_MAX_VALUE {
        return Err(create_value_error(
            native_context,
            2,
            "height",
            "must be greater than 0",
        ));
    }
    run_gd_call(native_context, |native_context| {
        // SAFETY: libgd checks the size and returns null when it can't.
        let image_pointer = unsafe {
            if is_true_color {
                gd_sys::gdImageCreateTrueColor(image_width as c_int, image_height as c_int)
            } else {
                gd_sys::gdImageCreate(image_width as c_int, image_height as c_int)
            }
        };
        if image_pointer.is_null() {
            return Ok(PhpValue::Bool(false));
        }
        create_image_value(native_context, image_pointer)
    })
}

/// `imagecreatetruecolor()`.
pub(crate) fn run_imagecreatetruecolor(native_context: &mut dyn NativeContext) -> NativeResult {
    run_create_blank(native_context, true)
}

/// `imagecreate()`.
pub(crate) fn run_imagecreate(native_context: &mut dyn NativeContext) -> NativeResult {
    run_create_blank(native_context, false)
}

/// Decodes image bytes with a `gdImageCreateFrom*Ctx()` function; null
/// when they aren't an image of that format.
fn decode_image_bytes(
    image_bytes: &[u8],
    decode_image: impl FnOnce(gd_sys::gdIOCtxPtr) -> gd_sys::gdImagePtr,
) -> gd_sys::gdImagePtr {
    // libgd reads from its own copy, as php-src gives it a copy.
    let mut buffer_bytes = image_bytes.to_vec();
    if buffer_bytes.is_empty() {
        buffer_bytes.reserve(1);
    }
    // SAFETY: the context reads the buffer, which outlives it; it doesn't
    // free it (free flag 0).
    let io_context = unsafe {
        gd_sys::gdNewDynamicCtxEx(
            image_bytes.len() as c_int,
            buffer_bytes.as_mut_ptr().cast::<c_void>(),
            0,
        )
    };
    if io_context.is_null() {
        return std::ptr::null_mut();
    }
    let image_pointer = decode_image(io_context);
    // SAFETY: the context was made above and is freed once.
    unsafe {
        if let Some(free_context) = (*io_context).gd_free {
            free_context(io_context);
        }
    }
    image_pointer
}

/// `gd.jpeg_ignore_warning` as php-src's `INI_INT()` reads it.
fn read_jpeg_ignore_warning(native_context: &dyn NativeContext) -> c_int {
    let setting_text = native_context
        .read_ini_value("gd.jpeg_ignore_warning")
        .unwrap_or_else(|| PhpString::from("1"));
    let setting_bytes = setting_text.get_byte_slice();
    let mut byte_index = 0;
    while setting_bytes
        .get(byte_index)
        .is_some_and(u8::is_ascii_whitespace)
    {
        byte_index += 1;
    }
    let is_negative = setting_bytes.get(byte_index) == Some(&b'-');
    if matches!(setting_bytes.get(byte_index), Some(b'-' | b'+')) {
        byte_index += 1;
    }
    let mut setting_value: i64 = 0;
    while let Some(digit_byte) = setting_bytes
        .get(byte_index)
        .filter(|digit_byte| digit_byte.is_ascii_digit())
    {
        setting_value = setting_value
            .saturating_mul(10)
            .saturating_add(i64::from(digit_byte - b'0'));
        byte_index += 1;
    }
    if is_negative {
        setting_value = -setting_value;
    }
    setting_value as c_int
}

/// The image in `image_bytes`, read as `image_kind`.
fn decode_image_kind(
    native_context: &dyn NativeContext,
    image_kind: ImageKind,
    image_bytes: &[u8],
    part_area: (c_int, c_int, c_int, c_int),
) -> gd_sys::gdImagePtr {
    let ctx_reader: gd_sys::CtxReader = match image_kind {
        ImageKind::GifImage => gd_sys::gdImageCreateFromGifCtx,
        ImageKind::PngImage => gd_sys::gdImageCreateFromPngCtx,
        ImageKind::WebpImage => gd_sys::gdImageCreateFromWebpCtx,
        ImageKind::WbmpImage => gd_sys::gdImageCreateFromWBMPCtx,
        ImageKind::GdFormat => gd_sys::gdImageCreateFromGdCtx,
        ImageKind::Gd2Format => gd_sys::gdImageCreateFromGd2Ctx,
        ImageKind::BmpImage => gd_sys::gdImageCreateFromBmpCtx,
        ImageKind::TgaImage => gd_sys::gdImageCreateFromTgaCtx,
        ImageKind::JpegImage => {
            let ignore_warning = read_jpeg_ignore_warning(native_context);
            return decode_image_bytes(image_bytes, |io_context| {
                // SAFETY: a valid context over the image bytes.
                unsafe { gd_sys::gdImageCreateFromJpegCtxEx(io_context, ignore_warning) }
            });
        }
        ImageKind::Gd2Part => {
            let (part_x, part_y, part_width, part_height) = part_area;
            return decode_image_bytes(image_bytes, |io_context| {
                // SAFETY: as above; libgd checks the area.
                unsafe {
                    gd_sys::gdImageCreateFromGd2PartCtx(
                        io_context,
                        part_x,
                        part_y,
                        part_width,
                        part_height,
                    )
                }
            });
        }
        ImageKind::XbmImage => {
            // SAFETY: the glue reads the bytes through an in-memory FILE*.
            return unsafe {
                gd_sys::nphp_gd_create_from_xbm_bytes(
                    image_bytes.as_ptr().cast::<c_void>(),
                    image_bytes.len(),
                )
            };
        }
    };
    // SAFETY: a valid context over the image bytes.
    decode_image_bytes(image_bytes, |io_context| unsafe { ctx_reader(io_context) })
}

/// php-src's `_php_image_create_from()`.
fn run_create_from_file(
    native_context: &mut dyn NativeContext,
    image_kind: ImageKind,
    kind_name: &str,
) -> NativeResult {
    let file_path = native_context.read_string_argument(0);
    if file_path.get_byte_slice().contains(&0) {
        return Err(create_value_error(
            native_context,
            1,
            "filename",
            "must not contain any null bytes",
        ));
    }
    let mut part_area = (0, 0, 0, 0);
    if image_kind == ImageKind::Gd2Part {
        let part_width = native_context.read_int_argument(3);
        let part_height = native_context.read_int_argument(4);
        if part_width < 1 {
            return Err(create_value_error(
                native_context,
                4,
                "width",
                "must be greater than or equal to 1",
            ));
        }
        if part_height < 1 {
            return Err(create_value_error(
                native_context,
                5,
                "height",
                "must be greater than or equal to 1",
            ));
        }
        part_area = (
            native_context.read_int_argument(1) as c_int,
            native_context.read_int_argument(2) as c_int,
            part_width as c_int,
            part_height as c_int,
        );
    }
    run_gd_call(native_context, |native_context| {
        let Some(stream_resource) = php_stream::open_stream(
            native_context,
            file_path.get_byte_slice(),
            b"rb",
            IMAGE_OPEN_FLAG,
            None,
        )?
        else {
            return Ok(PhpValue::Bool(false));
        };
        let image_bytes = match PhpStream::find_resource_stream(&stream_resource) {
            Some(php_stream) => php_stream.read_remaining(native_context, None),
            None => Vec::new(),
        };
        if image_bytes.len() as u64 > INT_MAX_VALUE as u64 {
            crate::report_gd_warning(
                native_context,
                &format!("Cannot read images with more than {INT_MAX_VALUE} bytes"),
            );
            php_stream::close_stream_resource(native_context, &stream_resource);
            return Ok(PhpValue::Bool(false));
        }
        let image_pointer = decode_image_kind(native_context, image_kind, &image_bytes, part_area);
        report_gd_messages(native_context);
        php_stream::close_stream_resource(native_context, &stream_resource);
        if image_pointer.is_null() {
            crate::report_gd_warning(
                native_context,
                &format!(
                    "\"{}\" is not a valid {kind_name} file",
                    String::from_utf8_lossy(file_path.get_byte_slice())
                ),
            );
            return Ok(PhpValue::Bool(false));
        }
        create_image_value(native_context, image_pointer)
    })
}

/// `imagecreatefromgif()`.
pub(crate) fn run_imagecreatefromgif(native_context: &mut dyn NativeContext) -> NativeResult {
    run_create_from_file(native_context, ImageKind::GifImage, "GIF")
}

/// `imagecreatefromjpeg()`.
pub(crate) fn run_imagecreatefromjpeg(native_context: &mut dyn NativeContext) -> NativeResult {
    run_create_from_file(native_context, ImageKind::JpegImage, "JPEG")
}

/// `imagecreatefrompng()`.
pub(crate) fn run_imagecreatefrompng(native_context: &mut dyn NativeContext) -> NativeResult {
    run_create_from_file(native_context, ImageKind::PngImage, "PNG")
}

/// `imagecreatefromwebp()`.
pub(crate) fn run_imagecreatefromwebp(native_context: &mut dyn NativeContext) -> NativeResult {
    run_create_from_file(native_context, ImageKind::WebpImage, "WEBP")
}

/// `imagecreatefromxbm()`.
pub(crate) fn run_imagecreatefromxbm(native_context: &mut dyn NativeContext) -> NativeResult {
    run_create_from_file(native_context, ImageKind::XbmImage, "XBM")
}

/// `imagecreatefromwbmp()`.
pub(crate) fn run_imagecreatefromwbmp(native_context: &mut dyn NativeContext) -> NativeResult {
    run_create_from_file(native_context, ImageKind::WbmpImage, "WBMP")
}

/// `imagecreatefromgd()`.
pub(crate) fn run_imagecreatefromgd(native_context: &mut dyn NativeContext) -> NativeResult {
    run_create_from_file(native_context, ImageKind::GdFormat, "GD")
}

/// `imagecreatefromgd2()`.
pub(crate) fn run_imagecreatefromgd2(native_context: &mut dyn NativeContext) -> NativeResult {
    run_create_from_file(native_context, ImageKind::Gd2Format, "GD2")
}

/// `imagecreatefromgd2part()`.
pub(crate) fn run_imagecreatefromgd2part(native_context: &mut dyn NativeContext) -> NativeResult {
    run_create_from_file(native_context, ImageKind::Gd2Part, "GD2")
}

/// `imagecreatefrombmp()`.
pub(crate) fn run_imagecreatefrombmp(native_context: &mut dyn NativeContext) -> NativeResult {
    run_create_from_file(native_context, ImageKind::BmpImage, "BMP")
}

/// `imagecreatefromtga()`.
pub(crate) fn run_imagecreatefromtga(native_context: &mut dyn NativeContext) -> NativeResult {
    run_create_from_file(native_context, ImageKind::TgaImage, "TGA")
}

/// What `imagecreatefromstring()` finds the data to be (php-src's
/// `_php_image_type()`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum StringImageType {
    /// A format nphp's libgd reads.
    DecodableImage(ImageKind),
    /// AVIF, which this build can't read.
    AvifImage,
    UnrecognizedData,
}

/// Whether the data is an AVIF image (php-src's `php_is_image_avif()`):
/// an ISO base media file whose `ftyp` box names the `avif` or `avis`
/// brand.
fn is_avif_data(image_bytes: &[u8]) -> bool {
    if image_bytes.len() < 16 || &image_bytes[4..8] != b"ftyp" {
        return false;
    }
    let box_size = u32::from_be_bytes([
        image_bytes[0],
        image_bytes[1],
        image_bytes[2],
        image_bytes[3],
    ]) as usize;
    let box_end = box_size.min(image_bytes.len());
    if box_end < 16 {
        return false;
    }
    let is_avif_brand = |brand_bytes: &[u8]| brand_bytes == b"avif" || brand_bytes == b"avis";
    if is_avif_brand(&image_bytes[8..12]) {
        return true;
    }
    image_bytes[16..box_end]
        .as_chunks::<4>()
        .0
        .iter()
        .any(|brand_bytes| is_avif_brand(brand_bytes))
}

fn find_string_image_type(image_bytes: &[u8]) -> StringImageType {
    if image_bytes.len() < 12 {
        return StringImageType::UnrecognizedData;
    }
    let image_kind = if image_bytes.starts_with(b"gd2") {
        ImageKind::Gd2Format
    } else if image_bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        ImageKind::JpegImage
    } else if image_bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        ImageKind::PngImage
    } else if image_bytes.starts_with(b"GIF") {
        ImageKind::GifImage
    } else if image_bytes.starts_with(b"BM") {
        ImageKind::BmpImage
    } else if image_bytes.starts_with(b"RIFF") && &image_bytes[8..12] == b"WEBP" {
        ImageKind::WebpImage
    } else if is_avif_data(image_bytes) {
        return StringImageType::AvifImage;
    } else if image_bytes[0] == 0 {
        ImageKind::WbmpImage
    } else {
        return StringImageType::UnrecognizedData;
    };
    StringImageType::DecodableImage(image_kind)
}

/// `imagecreatefromstring()`.
pub(crate) fn run_imagecreatefromstring(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_data = native_context.read_string_argument(0);
    let image_bytes = image_data.get_byte_slice();
    if image_bytes.len() as u64 > INT_MAX_VALUE as u64 {
        return Err(create_value_error(native_context, 1, "data", "is too long"));
    }
    run_gd_call(native_context, |native_context| {
        let (ctx_reader, kind_name): (gd_sys::CtxReader, &str) =
            match find_string_image_type(image_bytes) {
                StringImageType::DecodableImage(image_kind) => match image_kind {
                    ImageKind::JpegImage => (gd_sys::gdImageCreateFromJpegCtx, "JPEG"),
                    ImageKind::PngImage => (gd_sys::gdImageCreateFromPngCtx, "PNG"),
                    ImageKind::GifImage => (gd_sys::gdImageCreateFromGifCtx, "GIF"),
                    ImageKind::WbmpImage => (gd_sys::gdImageCreateFromWBMPCtx, "WBMP"),
                    ImageKind::BmpImage => (gd_sys::gdImageCreateFromBmpCtx, "BMP"),
                    ImageKind::WebpImage => (gd_sys::gdImageCreateFromWebpCtx, "WEBP"),
                    _ => (gd_sys::gdImageCreateFromGd2Ctx, "GD2"),
                },
                StringImageType::AvifImage => {
                    crate::report_gd_warning(native_context, "No AVIF support in this PHP build");
                    return Ok(PhpValue::Bool(false));
                }
                StringImageType::UnrecognizedData => {
                    crate::report_gd_warning(native_context, "Data is not in a recognized format");
                    return Ok(PhpValue::Bool(false));
                }
            };
        // SAFETY: a valid context over the data.
        let image_pointer =
            decode_image_bytes(image_bytes, |io_context| unsafe { ctx_reader(io_context) });
        report_gd_messages(native_context);
        if image_pointer.is_null() {
            crate::report_gd_warning(
                native_context,
                &format!("Passed data is not in \"{kind_name}\" format"),
            );
            crate::report_gd_warning(
                native_context,
                "Couldn't create GD Image Stream out of Data",
            );
            return Ok(PhpValue::Bool(false));
        }
        create_image_value(native_context, image_pointer)
    })
}

/// Where an image is written (php-src's `create_output_context()`).
enum OutputTarget {
    /// The script's output (`php_write()`).
    ScriptOutput,
    /// A stream; closed afterwards when the function opened it.
    StreamTarget {
        stream_resource: ResourceHandle,
        should_close: bool,
    },
}

/// php-src's `create_output_context()` for argument `parameter_index`
/// (`$file`): `None` when the function returns false.
fn open_output_target(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Result<Option<OutputTarget>, NativeError> {
    let target_value = native_context
        .read_argument(parameter_index)
        .resolve_reference();
    match target_value {
        PhpValue::Null => Ok(Some(OutputTarget::ScriptOutput)),
        PhpValue::Resource(stream_resource) => {
            if PhpStream::find_resource_stream(&stream_resource).is_none() {
                return Ok(None);
            }
            Ok(Some(OutputTarget::StreamTarget {
                stream_resource,
                should_close: false,
            }))
        }
        PhpValue::String(file_path) => {
            if file_path.get_byte_slice().contains(&0) {
                return Err(create_type_error(
                    native_context,
                    parameter_index + 1,
                    "file",
                    "must not contain null bytes",
                ));
            }
            let Some(stream_resource) = php_stream::open_stream(
                native_context,
                file_path.get_byte_slice(),
                b"wb",
                IMAGE_OPEN_FLAG,
                None,
            )?
            else {
                return Ok(None);
            };
            Ok(Some(OutputTarget::StreamTarget {
                stream_resource,
                should_close: true,
            }))
        }
        other_value => {
            let value_name = php_stream::describe_value_name(&other_value);
            Err(create_type_error(
                native_context,
                parameter_index + 1,
                "file",
                &format!("must be a file name or a stream resource, {value_name} given"),
            ))
        }
    }
}

/// Sends the written bytes to the target and closes a stream the function
/// opened (php-src's `gd_free` of the output context).
fn finish_output_target(
    native_context: &mut dyn NativeContext,
    output_target: OutputTarget,
    image_bytes: &[u8],
) {
    match output_target {
        OutputTarget::ScriptOutput => {
            if !image_bytes.is_empty() {
                native_context.write_output(image_bytes);
            }
        }
        OutputTarget::StreamTarget {
            stream_resource,
            should_close,
        } => {
            if let Some(php_stream) = PhpStream::find_resource_stream(&stream_resource) {
                if !image_bytes.is_empty() {
                    php_stream.write_bytes(native_context, image_bytes);
                }
                if should_close {
                    php_stream::close_stream_resource(native_context, &stream_resource);
                }
            }
        }
    }
}

/// Runs a libgd writer on an in-memory context and returns what it wrote.
fn collect_written_bytes(write_image: impl FnOnce(gd_sys::gdIOCtxPtr)) -> Vec<u8> {
    // SAFETY: a new growing in-memory context.
    let io_context = unsafe { gd_sys::gdNewDynamicCtx(2048, std::ptr::null_mut()) };
    if io_context.is_null() {
        return Vec::new();
    }
    write_image(io_context);
    let mut data_size: c_int = 0;
    // SAFETY: the context is a dynamic one; the data is libgd's memory,
    // copied and then freed.
    unsafe {
        let data_pointer = gd_sys::gdDPExtractData(io_context, &mut data_size);
        let written_bytes = if data_pointer.is_null() || data_size <= 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(data_pointer.cast::<u8>(), data_size as usize).to_vec()
        };
        gd_sys::release_gd_memory(data_pointer);
        if let Some(free_context) = (*io_context).gd_free {
            free_context(io_context);
        }
        written_bytes
    }
}

/// The first palette entry that is black (php-src's default foreground
/// of `imagexbm()` and `imagewbmp()`): the number of colours when none is.
fn find_black_foreground(image_pointer: gd_sys::gdImagePtr) -> c_int {
    // SAFETY: a live image.
    let gd_image = unsafe { &*image_pointer };
    let mut color_index: c_int = 0;
    while color_index < gd_image.colorsTotal {
        let (red_value, green_value, blue_value) = if gd_image.trueColor != 0 {
            (
                (color_index & 0xFF0000) >> 16,
                (color_index & 0x00FF00) >> 8,
                color_index & 0x0000FF,
            )
        } else {
            let palette_index = color_index as usize;
            (
                gd_image.red[palette_index],
                gd_image.green[palette_index],
                gd_image.blue[palette_index],
            )
        };
        if red_value == 0 && green_value == 0 && blue_value == 0 {
            break;
        }
        color_index += 1;
    }
    color_index
}

/// Writes an image with a libgd writer to the target of argument 1
/// (`$file`), after `check_arguments` (which runs once the target is
/// open, as php-src checks the quality after creating the context).
fn run_image_output(
    native_context: &mut dyn NativeContext,
    check_arguments: impl FnOnce(&mut dyn NativeContext) -> Result<(), NativeError>,
    write_image: impl FnOnce(gd_sys::gdImagePtr, gd_sys::gdIOCtxPtr),
) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    run_gd_call(native_context, |native_context| {
        let Some(output_target) = open_output_target(native_context, 1)? else {
            return Ok(PhpValue::Bool(false));
        };
        if let Err(argument_error) = check_arguments(native_context) {
            finish_output_target(native_context, output_target, &[]);
            return Err(argument_error);
        }
        let image_bytes =
            collect_written_bytes(|io_context| write_image(image_pointer, io_context));
        report_gd_messages(native_context);
        finish_output_target(native_context, output_target, &image_bytes);
        Ok(PhpValue::Bool(true))
    })
}

/// `imagegif()`.
pub(crate) fn run_imagegif(native_context: &mut dyn NativeContext) -> NativeResult {
    run_image_output(
        native_context,
        |_native_context| Ok(()),
        // SAFETY: a live image and context.
        |image_pointer, io_context| unsafe { gd_sys::gdImageGifCtx(image_pointer, io_context) },
    )
}

/// `imagepng()`.
pub(crate) fn run_imagepng(native_context: &mut dyn NativeContext) -> NativeResult {
    let png_quality = native_context.read_int_argument(2);
    let png_filters = native_context.read_int_argument(3);
    run_image_output(
        native_context,
        |native_context| {
            if !(-1..=9).contains(&png_quality) {
                return Err(create_value_error(
                    native_context,
                    3,
                    "quality",
                    "must be between -1 and 9",
                ));
            }
            Ok(())
        },
        // SAFETY: a live image and context.
        |image_pointer, io_context| unsafe {
            gd_sys::gdImagePngCtxEx(
                image_pointer,
                io_context,
                png_quality as c_int,
                png_filters as c_int,
            )
        },
    )
}

/// `imagewebp()`.
pub(crate) fn run_imagewebp(native_context: &mut dyn NativeContext) -> NativeResult {
    let webp_quality = native_context.read_int_argument(2);
    run_image_output(
        native_context,
        |native_context| {
            if webp_quality < -1 {
                return Err(create_value_error(
                    native_context,
                    3,
                    "quality",
                    "must be greater than or equal to -1",
                ));
            }
            Ok(())
        },
        // SAFETY: a live image and context.
        |image_pointer, io_context| unsafe {
            gd_sys::gdImageWebpCtx(image_pointer, io_context, webp_quality as c_int)
        },
    )
}

/// `imagejpeg()`.
pub(crate) fn run_imagejpeg(native_context: &mut dyn NativeContext) -> NativeResult {
    let jpeg_quality = native_context.read_int_argument(2);
    run_image_output(
        native_context,
        |native_context| {
            if !(-1..=100).contains(&jpeg_quality) {
                return Err(create_value_error(
                    native_context,
                    3,
                    "quality",
                    "must be at between -1 and 100",
                ));
            }
            Ok(())
        },
        // SAFETY: a live image and context.
        |image_pointer, io_context| unsafe {
            gd_sys::gdImageJpegCtx(image_pointer, io_context, jpeg_quality as c_int)
        },
    )
}

/// `imagewbmp()`.
pub(crate) fn run_imagewbmp(native_context: &mut dyn NativeContext) -> NativeResult {
    let foreground_color = native_context.read_optional_int_argument(2);
    run_image_output(
        native_context,
        |_native_context| Ok(()),
        |image_pointer, io_context| {
            let foreground_color = match foreground_color {
                Some(foreground_color) => foreground_color as c_int,
                None => find_black_foreground(image_pointer),
            };
            // SAFETY: a live image and context.
            unsafe { gd_sys::gdImageWBMPCtx(image_pointer, foreground_color, io_context) }
        },
    )
}

/// `imagebmp()`.
pub(crate) fn run_imagebmp(native_context: &mut dyn NativeContext) -> NativeResult {
    let is_compressed = native_context.read_bool_argument(2);
    run_image_output(
        native_context,
        |_native_context| Ok(()),
        // SAFETY: a live image and context.
        |image_pointer, io_context| unsafe {
            gd_sys::gdImageBmpCtx(image_pointer, io_context, c_int::from(is_compressed))
        },
    )
}

/// `imagexbm()`: the file name (without folders and `.xbm`) names the
/// image in the XBM source.
pub(crate) fn run_imagexbm(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let file_path = native_context.read_optional_string_argument(1);
    if file_path
        .as_ref()
        .is_some_and(|file_path| file_path.get_byte_slice().contains(&0))
    {
        return Err(create_value_error(
            native_context,
            2,
            "filename",
            "must not contain any null bytes",
        ));
    }
    let foreground_color = native_context.read_optional_int_argument(2);
    run_gd_call(native_context, |native_context| {
        let output_target = match &file_path {
            Some(file_path) => {
                let Some(stream_resource) = php_stream::open_stream(
                    native_context,
                    file_path.get_byte_slice(),
                    b"wb",
                    IMAGE_OPEN_FLAG,
                    None,
                )?
                else {
                    return Ok(PhpValue::Bool(false));
                };
                OutputTarget::StreamTarget {
                    stream_resource,
                    should_close: true,
                }
            }
            None => OutputTarget::ScriptOutput,
        };
        let foreground_color = match foreground_color {
            Some(foreground_color) => foreground_color as c_int,
            None => find_black_foreground(image_pointer),
        };
        let name_text = CString::new(
            file_path
                .as_ref()
                .map(|file_path| file_path.get_byte_slice().to_vec())
                .unwrap_or_default(),
        )
        .unwrap_or_default();
        let image_bytes = collect_written_bytes(|io_context| {
            // SAFETY: a live image and context; libgd copies the name.
            unsafe {
                gd_sys::gdImageXbmCtx(
                    image_pointer,
                    name_text.as_ptr().cast_mut(),
                    foreground_color,
                    io_context,
                );
            }
        });
        report_gd_messages(native_context);
        finish_output_target(native_context, output_target, &image_bytes);
        Ok(PhpValue::Bool(true))
    })
}

/// php-src's `_php_image_output()` for `imagegd()` and `imagegd2()`: to
/// the file, or to the output when there is no file name.
fn run_gd_format_output(native_context: &mut dyn NativeContext, is_gd2: bool) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let file_path = native_context.read_optional_string_argument(1);
    if file_path
        .as_ref()
        .is_some_and(|file_path| file_path.get_byte_slice().contains(&0))
    {
        return Err(create_value_error(
            native_context,
            2,
            "file",
            "must not contain any null bytes",
        ));
    }
    let (mut chunk_size, gd2_mode) = if is_gd2 {
        (
            native_context.read_int_argument(2),
            native_context.read_int_argument(3),
        )
    } else {
        (128, 1)
    };
    run_gd_call(native_context, |native_context| {
        if chunk_size < i64::from(i32::MIN) || chunk_size > INT_MAX_VALUE {
            crate::report_gd_warning(
                native_context,
                &format!(
                    "Argument #3 ($chunk_size) must be between {} and {}",
                    i32::MIN,
                    i32::MAX
                ),
            );
            return Ok(PhpValue::Bool(false));
        }
        if chunk_size == -1 {
            chunk_size = 128;
        }
        let file_path = file_path.filter(|file_path| !file_path.get_byte_slice().is_empty());
        let output_target = match &file_path {
            Some(file_path) => {
                let silent_flag = StreamOpenFlag {
                    use_include_path: false,
                    report_errors: false,
                    is_for_include: false,
                    is_header_only: false,
                };
                let Some(stream_resource) = php_stream::open_stream(
                    native_context,
                    file_path.get_byte_slice(),
                    b"wb",
                    silent_flag,
                    None,
                )?
                else {
                    crate::report_gd_warning(
                        native_context,
                        &format!(
                            "Unable to open \"{}\" for writing",
                            String::from_utf8_lossy(file_path.get_byte_slice())
                        ),
                    );
                    return Ok(PhpValue::Bool(false));
                };
                OutputTarget::StreamTarget {
                    stream_resource,
                    should_close: true,
                }
            }
            None => OutputTarget::ScriptOutput,
        };
        let mut data_size: c_int = 0;
        // SAFETY: a live image; libgd returns its own memory, copied and
        // freed here.
        let image_bytes = unsafe {
            let data_pointer = if is_gd2 {
                gd_sys::gdImageGd2Ptr(
                    image_pointer,
                    chunk_size as c_int,
                    gd2_mode as c_int,
                    &mut data_size,
                )
            } else {
                gd_sys::gdImageGdPtr(image_pointer, &mut data_size)
            };
            let image_bytes = if data_pointer.is_null() || data_size <= 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(data_pointer.cast::<u8>(), data_size as usize).to_vec()
            };
            gd_sys::release_gd_memory(data_pointer);
            image_bytes
        };
        report_gd_messages(native_context);
        finish_output_target(native_context, output_target, &image_bytes);
        Ok(PhpValue::Bool(true))
    })
}

/// `imagegd()`.
pub(crate) fn run_imagegd(native_context: &mut dyn NativeContext) -> NativeResult {
    run_gd_format_output(native_context, false)
}

/// `imagegd2()`.
pub(crate) fn run_imagegd2(native_context: &mut dyn NativeContext) -> NativeResult {
    run_gd_format_output(native_context, true)
}

/// `imagedestroy()`: nothing since PHP 8.0 (the stub declares its
/// deprecation).
pub(crate) fn run_imagedestroy(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(true))
}
