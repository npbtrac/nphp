//! PHP's `gd` extension, ported from php-src's `ext/gd/gd.c` (PHP 8.5.13)
//! on the copy of libgd php-src bundles (`nphp_libgd_sys`), built with
//! PNG, JPEG and WebP support and without FreeType, XPM and AVIF, as PHP is
//! when it is configured without them:
//!
//! - `GdImage` and `GdFont` objects (`image_object`);
//! - reading images from files and strings, and writing them to the
//!   output, a file or a stream (`image_file`);
//! - colours, pixels and drawing (`image_draw`);
//! - copying, scaling, rotating, cropping, filters and affine transforms
//!   (`image_transform`);
//! - the built-in and loaded bitmap fonts (`image_font`).
//!
//! As in php-src, libgd reports its problems through an error method
//! (php-src's `php_gd_error_method()`); nphp's C glue keeps them until the
//! function that called libgd reports them as warnings or notices
//! ([`report_gd_messages`]). Without FreeType, `imagettftext()`,
//! `imagettfbbox()`, `imagefttext()` and `imageftbbox()` don't exist, nor
//! `imagecreatefromxpm()` without libXpm or `imageavif()` and
//! `imagecreatefromavif()` without libavif; `gd_info()` and
//! `imagetypes()` say so.

mod image_draw;
mod image_file;
mod image_font;
mod image_object;
mod image_transform;

use nphp_ext_api::{
    ExtensionModule, IniEntry, NativeClass, NativeContext, NativeContextShortcut, NativeError,
    NativeHandler, NativeResult, PhpArray, PhpString, PhpValue,
};
use nphp_libgd_sys as gd_sys;

pub(crate) use image_object::{ImagePayload, create_image_value, read_image_argument};

/// The `gd` extension.
pub static GD_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "gd",
    extension_version: PHP_GD_VERSION,
    stub_source: include_str!("gd.stub.php"),
    function_items: GD_FUNCTION_ITEMS,
    method_items: &[],
    class_items: GD_CLASS_ITEMS,
    constant_items: Some(add_gd_constants),
    ini_items: GD_INI_ITEMS,
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

/// What `phpversion('gd')` reports: bundled extensions report the PHP
/// version.
const PHP_GD_VERSION: &str = "8.5.13";

/// `PHP_GD_VERSION_STRING` with the bundled libgd.
const GD_VERSION_TEXT: &str = "bundled (2.1.0 compatible)";

/// `PHP_IMG_*`: the bits of `imagetypes()`.
pub(crate) const PHP_IMG_GIF: i64 = 1;
pub(crate) const PHP_IMG_JPG: i64 = 2;
pub(crate) const PHP_IMG_PNG: i64 = 4;
pub(crate) const PHP_IMG_WBMP: i64 = 8;
pub(crate) const PHP_IMG_WEBP: i64 = 32;
pub(crate) const PHP_IMG_BMP: i64 = 64;
pub(crate) const PHP_IMG_TGA: i64 = 128;

const GD_INI_ITEMS: &[IniEntry] = &[IniEntry {
    setting_name: "gd.jpeg_ignore_warning",
    default_value: "1",
    check_value: None,
    setting_deprecation: None,
}];

const GD_CLASS_ITEMS: &[NativeClass] = &[
    NativeClass {
        class_name: "GdImage",
        create_payload: Some(image_object::create_unset_image_payload),
    },
    NativeClass {
        class_name: "GdFont",
        create_payload: Some(image_font::create_unset_font_payload),
    },
];

const GD_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("gd_info", run_gd_info),
    ("imagetypes", run_imagetypes),
    ("imageloadfont", image_font::run_imageloadfont),
    ("imagefontwidth", image_font::run_imagefontwidth),
    ("imagefontheight", image_font::run_imagefontheight),
    ("imagechar", image_font::run_imagechar),
    ("imagecharup", image_font::run_imagecharup),
    ("imagestring", image_font::run_imagestring),
    ("imagestringup", image_font::run_imagestringup),
    ("imagecreatetruecolor", image_file::run_imagecreatetruecolor),
    ("imagecreate", image_file::run_imagecreate),
    (
        "imagecreatefromstring",
        image_file::run_imagecreatefromstring,
    ),
    ("imagecreatefromgif", image_file::run_imagecreatefromgif),
    ("imagecreatefromjpeg", image_file::run_imagecreatefromjpeg),
    ("imagecreatefrompng", image_file::run_imagecreatefrompng),
    ("imagecreatefromwebp", image_file::run_imagecreatefromwebp),
    ("imagecreatefromxbm", image_file::run_imagecreatefromxbm),
    ("imagecreatefromwbmp", image_file::run_imagecreatefromwbmp),
    ("imagecreatefromgd", image_file::run_imagecreatefromgd),
    ("imagecreatefromgd2", image_file::run_imagecreatefromgd2),
    (
        "imagecreatefromgd2part",
        image_file::run_imagecreatefromgd2part,
    ),
    ("imagecreatefrombmp", image_file::run_imagecreatefrombmp),
    ("imagecreatefromtga", image_file::run_imagecreatefromtga),
    ("imagexbm", image_file::run_imagexbm),
    ("imagegif", image_file::run_imagegif),
    ("imagepng", image_file::run_imagepng),
    ("imagewebp", image_file::run_imagewebp),
    ("imagejpeg", image_file::run_imagejpeg),
    ("imagewbmp", image_file::run_imagewbmp),
    ("imagegd", image_file::run_imagegd),
    ("imagegd2", image_file::run_imagegd2),
    ("imagebmp", image_file::run_imagebmp),
    ("imagedestroy", image_file::run_imagedestroy),
    ("imagesetstyle", image_draw::run_imagesetstyle),
    ("imageistruecolor", image_draw::run_imageistruecolor),
    (
        "imagetruecolortopalette",
        image_draw::run_imagetruecolortopalette,
    ),
    (
        "imagepalettetotruecolor",
        image_draw::run_imagepalettetotruecolor,
    ),
    ("imagecolormatch", image_draw::run_imagecolormatch),
    ("imagesetthickness", image_draw::run_imagesetthickness),
    ("imagefilledellipse", image_draw::run_imagefilledellipse),
    ("imagefilledarc", image_draw::run_imagefilledarc),
    ("imagealphablending", image_draw::run_imagealphablending),
    ("imagesavealpha", image_draw::run_imagesavealpha),
    ("imagelayereffect", image_draw::run_imagelayereffect),
    (
        "imagecolorallocatealpha",
        image_draw::run_imagecolorallocatealpha,
    ),
    (
        "imagecolorresolvealpha",
        image_draw::run_imagecolorresolvealpha,
    ),
    (
        "imagecolorclosestalpha",
        image_draw::run_imagecolorclosestalpha,
    ),
    ("imagecolorexactalpha", image_draw::run_imagecolorexactalpha),
    ("imagesettile", image_draw::run_imagesettile),
    ("imagesetbrush", image_draw::run_imagesetbrush),
    ("imagecolorallocate", image_draw::run_imagecolorallocate),
    ("imagepalettecopy", image_draw::run_imagepalettecopy),
    ("imagecolorat", image_draw::run_imagecolorat),
    ("imagecolorclosest", image_draw::run_imagecolorclosest),
    ("imagecolorclosesthwb", image_draw::run_imagecolorclosesthwb),
    ("imagecolordeallocate", image_draw::run_imagecolordeallocate),
    ("imagecolorresolve", image_draw::run_imagecolorresolve),
    ("imagecolorexact", image_draw::run_imagecolorexact),
    ("imagecolorset", image_draw::run_imagecolorset),
    ("imagecolorsforindex", image_draw::run_imagecolorsforindex),
    ("imagegammacorrect", image_draw::run_imagegammacorrect),
    ("imagesetpixel", image_draw::run_imagesetpixel),
    ("imageline", image_draw::run_imageline),
    ("imagedashedline", image_draw::run_imagedashedline),
    ("imagerectangle", image_draw::run_imagerectangle),
    ("imagefilledrectangle", image_draw::run_imagefilledrectangle),
    ("imagearc", image_draw::run_imagearc),
    ("imageellipse", image_draw::run_imageellipse),
    ("imagefilltoborder", image_draw::run_imagefilltoborder),
    ("imagefill", image_draw::run_imagefill),
    ("imagecolorstotal", image_draw::run_imagecolorstotal),
    (
        "imagecolortransparent",
        image_draw::run_imagecolortransparent,
    ),
    ("imageinterlace", image_draw::run_imageinterlace),
    ("imagepolygon", image_draw::run_imagepolygon),
    ("imageopenpolygon", image_draw::run_imageopenpolygon),
    ("imagefilledpolygon", image_draw::run_imagefilledpolygon),
    ("imagesx", image_draw::run_imagesx),
    ("imagesy", image_draw::run_imagesy),
    ("imagesetclip", image_draw::run_imagesetclip),
    ("imagegetclip", image_draw::run_imagegetclip),
    ("imageantialias", image_draw::run_imageantialias),
    ("imageresolution", image_draw::run_imageresolution),
    (
        "imagecopyresampled",
        image_transform::run_imagecopyresampled,
    ),
    ("imagerotate", image_transform::run_imagerotate),
    ("imagecopy", image_transform::run_imagecopy),
    ("imagecopymerge", image_transform::run_imagecopymerge),
    (
        "imagecopymergegray",
        image_transform::run_imagecopymergegray,
    ),
    ("imagecopyresized", image_transform::run_imagecopyresized),
    ("imagefilter", image_transform::run_imagefilter),
    ("imageconvolution", image_transform::run_imageconvolution),
    ("imageflip", image_transform::run_imageflip),
    ("imagecrop", image_transform::run_imagecrop),
    ("imagecropauto", image_transform::run_imagecropauto),
    ("imagescale", image_transform::run_imagescale),
    ("imageaffine", image_transform::run_imageaffine),
    (
        "imageaffinematrixget",
        image_transform::run_imageaffinematrixget,
    ),
    (
        "imageaffinematrixconcat",
        image_transform::run_imageaffinematrixconcat,
    ),
    (
        "imagegetinterpolation",
        image_transform::run_imagegetinterpolation,
    ),
    (
        "imagesetinterpolation",
        image_transform::run_imagesetinterpolation,
    ),
];

/// The constants whose values depend on the libgd nphp is built with
/// (the stub has the others): those of the bundled libgd.
fn add_gd_constants(constant_items: &mut Vec<(String, PhpValue)>) {
    constant_items.push(("GD_BUNDLED".to_string(), PhpValue::Int(1)));
    constant_items.push((
        "GD_VERSION".to_string(),
        PhpValue::String(PhpString::from(gd_sys::GD_VERSION_STRING)),
    ));
    constant_items.push((
        "GD_MAJOR_VERSION".to_string(),
        PhpValue::Int(gd_sys::GD_MAJOR_VERSION),
    ));
    constant_items.push((
        "GD_MINOR_VERSION".to_string(),
        PhpValue::Int(gd_sys::GD_MINOR_VERSION),
    ));
    constant_items.push((
        "GD_RELEASE_VERSION".to_string(),
        PhpValue::Int(gd_sys::GD_RELEASE_VERSION),
    ));
    constant_items.push((
        "GD_EXTRA_VERSION".to_string(),
        PhpValue::String(PhpString::from(gd_sys::GD_EXTRA_VERSION)),
    ));
}

/// `gd_info()`.
fn run_gd_info(_native_context: &mut dyn NativeContext) -> NativeResult {
    let mut info_array = PhpArray::create_empty();
    let mut set_info = |info_name: &str, info_value: PhpValue| {
        info_array.set_value(
            nphp_ext_api::ArrayKey::String(PhpString::from(info_name)),
            info_value,
        );
    };
    set_info(
        "GD Version",
        PhpValue::String(PhpString::from(GD_VERSION_TEXT)),
    );
    set_info("FreeType Support", PhpValue::Bool(false));
    set_info("GIF Read Support", PhpValue::Bool(true));
    set_info("GIF Create Support", PhpValue::Bool(true));
    set_info("JPEG Support", PhpValue::Bool(true));
    set_info("PNG Support", PhpValue::Bool(true));
    set_info("WBMP Support", PhpValue::Bool(true));
    set_info("XPM Support", PhpValue::Bool(false));
    set_info("XBM Support", PhpValue::Bool(true));
    set_info("WebP Support", PhpValue::Bool(true));
    set_info("BMP Support", PhpValue::Bool(true));
    set_info("AVIF Support", PhpValue::Bool(false));
    set_info("TGA Read Support", PhpValue::Bool(true));
    set_info("JIS-mapped Japanese Font Support", PhpValue::Bool(false));
    Ok(PhpValue::Array(info_array))
}

/// `imagetypes()`.
fn run_imagetypes(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(
        PHP_IMG_GIF
            | PHP_IMG_JPG
            | PHP_IMG_PNG
            | PHP_IMG_WBMP
            | PHP_IMG_WEBP
            | PHP_IMG_BMP
            | PHP_IMG_TGA,
    ))
}

/// Reports the messages libgd gave since the last report, as php-src's
/// `php_gd_error_method()` does: a notice for libgd's notices and lower, a
/// warning for its warnings, and (where php-src raises a fatal error,
/// which libgd only does for states it can't reach) a warning too.
pub(crate) fn report_gd_messages(native_context: &mut dyn NativeContext) {
    let message_items = gd_sys::take_message_items();
    if is_memory_exhausted() {
        return;
    }
    for gd_message in message_items {
        let message_text = String::from_utf8_lossy(&gd_message.message_text).into_owned();
        if gd_message.message_priority >= gd_sys::GD_NOTICE {
            native_context.report_notice(&message_text);
        } else {
            native_context.report_warning(&message_text);
        }
    }
}

/// Runs a gd function's body, then reports what libgd said while it ran.
pub(crate) fn run_gd_call(
    native_context: &mut dyn NativeContext,
    gd_call: impl FnOnce(&mut dyn NativeContext) -> NativeResult,
) -> NativeResult {
    gd_sys::install_error_method();
    let call_result = gd_call(native_context);
    report_gd_messages(native_context);
    if is_memory_exhausted() {
        // A "fallible" allocation passed memory_limit: PHP's fatal error
        // ends the script once the function returns.
        return Err(NativeError::create_limit_error());
    }
    call_result
}

/// A warning of the gd extension, as php-src's `php_error_docref()`
/// gives it: nothing once `memory_limit` is passed and its fatal error is
/// pending (php-src's `php_verror()` drops every message then).
pub(crate) fn report_gd_warning(native_context: &mut dyn NativeContext, warning_message: &str) {
    if is_memory_exhausted() {
        return;
    }
    native_context.report_warning(warning_message);
}

/// Whether the request passed `memory_limit` and the error is pending.
fn is_memory_exhausted() -> bool {
    nphp_ext_api::nphp_runtime::allocation_counter::has_pending_limit_error()
}

/// php-src's `zend_argument_value_error()`.
pub(crate) fn create_value_error(
    native_context: &dyn NativeContext,
    argument_number: usize,
    parameter_name: &str,
    error_text: &str,
) -> NativeError {
    native_context.create_argument_error("ValueError", argument_number, parameter_name, error_text)
}

/// php-src's `zend_argument_type_error()`.
pub(crate) fn create_type_error(
    native_context: &dyn NativeContext,
    argument_number: usize,
    parameter_name: &str,
    error_text: &str,
) -> NativeError {
    native_context.create_argument_error("TypeError", argument_number, parameter_name, error_text)
}
