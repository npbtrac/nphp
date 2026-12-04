//! The copy of libgd that PHP 8.5.13 bundles (`ext/gd/libgd` of
//! `php-8.5.13.tar.xz`, checked against the SHA-256 php.net publishes),
//! built by `build.rs` and linked statically on the bundled zlib, libpng,
//! libjpeg-turbo and libwebp, so nphp needs no system library for gd and
//! works the same on musl. See `README.md` for why this copy and not an
//! upstream libgd release.
//!
//! The copy includes PHP's `php.h` for its allocator: nphp's `shim/php.h`
//! sends `emalloc()` and friends to the functions below, which allocate
//! with Rust's global allocator, so gd's images count towards
//! `memory_limit` as they do in PHP. libgd's messages (php-src's
//! `php_gd_error_method()`) are kept here by the C glue until the gd
//! function that caused them reports them ([`take_message_items`]).
//!
//! Only the functions, types and constants nphp's gd extension uses are
//! declared, with the C names and types of `gd.h`.

#![allow(non_camel_case_types, non_snake_case, non_upper_case_globals)]

use std::alloc::{Layout, alloc, alloc_zeroed, dealloc, realloc};
use std::cell::RefCell;
use std::ffi::{CStr, c_char, c_double, c_float, c_int, c_long, c_uint, c_void};

use nphp_runtime::allocation_counter;

// libgd calls libpng, libjpeg, libwebp and zlib: link the bundled ones.
use nphp_libjpeg_sys as _;
use nphp_libpng_sys as _;
use nphp_libwebp_sys as _;
use nphp_zlib_sys as _;

/// `GD_VERSION_STRING` of the bundled copy.
pub const GD_VERSION_STRING: &str = "2.0.35";
pub const GD_MAJOR_VERSION: i64 = 2;
pub const GD_MINOR_VERSION: i64 = 0;
pub const GD_RELEASE_VERSION: i64 = 35;
pub const GD_EXTRA_VERSION: &str = "";

pub const gdMaxColors: usize = 256;
pub const gdAlphaMax: i64 = 127;
pub const gdRedMax: i64 = 255;
pub const gdGreenMax: i64 = 255;
pub const gdBlueMax: i64 = 255;
pub const gdAntiAliased: c_int = -7;

/// syslog's priorities, which libgd's messages use (`gd_errors.h`).
pub const GD_ERROR: c_int = 3;
pub const GD_WARNING: c_int = 4;
pub const GD_NOTICE: c_int = 5;
pub const GD_INFO: c_int = 6;
pub const GD_DEBUG: c_int = 7;

pub const GD_DEFAULT: c_int = 0;
pub const GD_BILINEAR_FIXED: c_int = 3;
pub const GD_METHOD_COUNT: c_int = 22;

pub const GD_CROP_DEFAULT: i64 = 0;
pub const GD_CROP_TRANSPARENT: i64 = 1;
pub const GD_CROP_BLACK: i64 = 2;
pub const GD_CROP_WHITE: i64 = 3;
pub const GD_CROP_SIDES: i64 = 4;
pub const GD_CROP_THRESHOLD: i64 = 5;

pub const GD_AFFINE_TRANSLATE: i64 = 0;
pub const GD_AFFINE_SCALE: i64 = 1;
pub const GD_AFFINE_ROTATE: i64 = 2;
pub const GD_AFFINE_SHEAR_HORIZONTAL: i64 = 3;
pub const GD_AFFINE_SHEAR_VERTICAL: i64 = 4;

pub const GD_TRUE: c_int = 1;

/// `gdImage` (`gd.h`).
#[repr(C)]
pub struct gdImage {
    pub pixels: *mut *mut u8,
    pub sx: c_int,
    pub sy: c_int,
    pub colorsTotal: c_int,
    pub red: [c_int; gdMaxColors],
    pub green: [c_int; gdMaxColors],
    pub blue: [c_int; gdMaxColors],
    pub open: [c_int; gdMaxColors],
    pub transparent: c_int,
    pub polyInts: *mut c_int,
    pub polyAllocated: c_int,
    pub brush: *mut gdImage,
    pub tile: *mut gdImage,
    pub brushColorMap: [c_int; gdMaxColors],
    pub tileColorMap: [c_int; gdMaxColors],
    pub styleLength: c_int,
    pub stylePos: c_int,
    pub style: *mut c_int,
    pub interlace: c_int,
    pub thick: c_int,
    pub alpha: [c_int; gdMaxColors],
    pub trueColor: c_int,
    pub tpixels: *mut *mut c_int,
    pub alphaBlendingFlag: c_int,
    pub saveAlphaFlag: c_int,
    pub AA: c_int,
    pub AA_color: c_int,
    pub AA_dont_blend: c_int,
    pub cx1: c_int,
    pub cy1: c_int,
    pub cx2: c_int,
    pub cy2: c_int,
    pub res_x: c_uint,
    pub res_y: c_uint,
    pub interpolation_id: c_int,
    pub interpolation: Option<unsafe extern "C" fn(c_double) -> c_double>,
}

pub type gdImagePtr = *mut gdImage;

/// `gdFont`.
#[repr(C)]
pub struct gdFont {
    pub nchars: c_int,
    pub offset: c_int,
    pub w: c_int,
    pub h: c_int,
    pub data: *mut c_char,
}

pub type gdFontPtr = *mut gdFont;

/// `gdPoint`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct gdPoint {
    pub x: c_int,
    pub y: c_int,
}

/// `gdRect`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct gdRect {
    pub x: c_int,
    pub y: c_int,
    pub width: c_int,
    pub height: c_int,
}

/// `gdIOCtx` (`gd_io.h`).
#[repr(C)]
pub struct gdIOCtx {
    pub getC: Option<unsafe extern "C" fn(*mut gdIOCtx) -> c_int>,
    pub getBuf: Option<unsafe extern "C" fn(*mut gdIOCtx, *mut c_void, c_int) -> c_int>,
    pub putC: Option<unsafe extern "C" fn(*mut gdIOCtx, c_int)>,
    pub putBuf: Option<unsafe extern "C" fn(*mut gdIOCtx, *const c_void, c_int) -> c_int>,
    pub seek: Option<unsafe extern "C" fn(*mut gdIOCtx, c_int) -> c_int>,
    pub tell: Option<unsafe extern "C" fn(*mut gdIOCtx) -> c_long>,
    pub gd_free: Option<unsafe extern "C" fn(*mut gdIOCtx)>,
    pub data: *mut c_void,
}

pub type gdIOCtxPtr = *mut gdIOCtx;

/// A `gdImageCreateFrom*Ctx()` function.
pub type CtxReader = unsafe extern "C" fn(gdIOCtxPtr) -> gdImagePtr;

unsafe extern "C" {
    pub static mut gdFontTiny: gdFontPtr;
    pub static mut gdFontSmall: gdFontPtr;
    pub static mut gdFontMediumBold: gdFontPtr;
    pub static mut gdFontLarge: gdFontPtr;
    pub static mut gdFontGiant: gdFontPtr;

    pub fn nphp_gd_install_error_method();
    pub fn nphp_gd_create_from_xbm_bytes(
        file_bytes: *const c_void,
        byte_count: usize,
    ) -> gdImagePtr;

    /// libgd's check of a multiplication (`gd_security.c`), which warns
    /// about what it refuses.
    pub fn overflow2(first_factor: c_int, second_factor: c_int) -> c_int;

    pub fn gdImageCreate(sx: c_int, sy: c_int) -> gdImagePtr;
    pub fn gdImageCreateTrueColor(sx: c_int, sy: c_int) -> gdImagePtr;
    pub fn gdImageDestroy(im: gdImagePtr);

    pub fn gdNewDynamicCtx(initial_size: c_int, data: *mut c_void) -> gdIOCtxPtr;
    pub fn gdNewDynamicCtxEx(size: c_int, data: *mut c_void, free_flag: c_int) -> gdIOCtxPtr;
    pub fn gdDPExtractData(ctx: gdIOCtxPtr, size: *mut c_int) -> *mut c_void;

    pub fn gdImageCreateFromPngCtx(ctx: gdIOCtxPtr) -> gdImagePtr;
    pub fn gdImageCreateFromGifCtx(ctx: gdIOCtxPtr) -> gdImagePtr;
    pub fn gdImageCreateFromWBMPCtx(ctx: gdIOCtxPtr) -> gdImagePtr;
    pub fn gdImageCreateFromJpegCtx(ctx: gdIOCtxPtr) -> gdImagePtr;
    pub fn gdImageCreateFromJpegCtxEx(ctx: gdIOCtxPtr, ignore_warning: c_int) -> gdImagePtr;
    pub fn gdImageCreateFromWebpCtx(ctx: gdIOCtxPtr) -> gdImagePtr;
    pub fn gdImageCreateFromTgaCtx(ctx: gdIOCtxPtr) -> gdImagePtr;
    pub fn gdImageCreateFromBmpCtx(ctx: gdIOCtxPtr) -> gdImagePtr;
    pub fn gdImageCreateFromGdCtx(ctx: gdIOCtxPtr) -> gdImagePtr;
    pub fn gdImageCreateFromGd2Ctx(ctx: gdIOCtxPtr) -> gdImagePtr;
    pub fn gdImageCreateFromGd2PartCtx(
        ctx: gdIOCtxPtr,
        srcx: c_int,
        srcy: c_int,
        w: c_int,
        h: c_int,
    ) -> gdImagePtr;

    pub fn gdImageXbmCtx(im: gdImagePtr, file_name: *mut c_char, fg: c_int, out: gdIOCtxPtr);
    pub fn gdImageGifCtx(im: gdImagePtr, out: gdIOCtxPtr);
    pub fn gdImagePngCtxEx(im: gdImagePtr, out: gdIOCtxPtr, level: c_int, basefilter: c_int);
    pub fn gdImageWebpCtx(im: gdImagePtr, out: gdIOCtxPtr, quality: c_int);
    pub fn gdImageJpegCtx(im: gdImagePtr, out: gdIOCtxPtr, quality: c_int);
    pub fn gdImageWBMPCtx(im: gdImagePtr, fg: c_int, out: gdIOCtxPtr);
    pub fn gdImageBmpCtx(im: gdImagePtr, out: gdIOCtxPtr, compression: c_int);
    pub fn gdImageGdPtr(im: gdImagePtr, size: *mut c_int) -> *mut c_void;
    pub fn gdImageGd2Ptr(im: gdImagePtr, cs: c_int, fmt: c_int, size: *mut c_int) -> *mut c_void;

    pub fn gdImageSetStyle(im: gdImagePtr, style: *mut c_int, length: c_int);
    pub fn gdImageTrueColorToPalette(im: gdImagePtr, dither: c_int, colors: c_int) -> c_int;
    pub fn gdImagePaletteToTrueColor(im: gdImagePtr) -> c_int;
    pub fn gdImageColorMatch(im1: gdImagePtr, im2: gdImagePtr) -> c_int;
    pub fn gdImageSetThickness(im: gdImagePtr, thickness: c_int);
    pub fn gdImageFilledEllipse(im: gdImagePtr, cx: c_int, cy: c_int, w: c_int, h: c_int, c: c_int);
    pub fn gdImageFilledArc(
        im: gdImagePtr,
        cx: c_int,
        cy: c_int,
        w: c_int,
        h: c_int,
        s: c_int,
        e: c_int,
        color: c_int,
        style: c_int,
    );
    pub fn gdImageAlphaBlending(im: gdImagePtr, blending: c_int);
    pub fn gdImageSaveAlpha(im: gdImagePtr, save: c_int);
    pub fn gdImageColorAllocate(im: gdImagePtr, r: c_int, g: c_int, b: c_int) -> c_int;
    pub fn gdImageColorAllocateAlpha(
        im: gdImagePtr,
        r: c_int,
        g: c_int,
        b: c_int,
        a: c_int,
    ) -> c_int;
    pub fn gdImageColorResolve(im: gdImagePtr, r: c_int, g: c_int, b: c_int) -> c_int;
    pub fn gdImageColorResolveAlpha(
        im: gdImagePtr,
        r: c_int,
        g: c_int,
        b: c_int,
        a: c_int,
    ) -> c_int;
    pub fn gdImageColorClosest(im: gdImagePtr, r: c_int, g: c_int, b: c_int) -> c_int;
    pub fn gdImageColorClosestAlpha(
        im: gdImagePtr,
        r: c_int,
        g: c_int,
        b: c_int,
        a: c_int,
    ) -> c_int;
    pub fn gdImageColorClosestHWB(im: gdImagePtr, r: c_int, g: c_int, b: c_int) -> c_int;
    pub fn gdImageColorExact(im: gdImagePtr, r: c_int, g: c_int, b: c_int) -> c_int;
    pub fn gdImageColorExactAlpha(im: gdImagePtr, r: c_int, g: c_int, b: c_int, a: c_int) -> c_int;
    pub fn gdImageColorDeallocate(im: gdImagePtr, color: c_int);
    pub fn gdImageColorTransparent(im: gdImagePtr, color: c_int);
    pub fn gdImagePaletteCopy(dst: gdImagePtr, src: gdImagePtr);
    pub fn gdImageCopyResampled(
        dst: gdImagePtr,
        src: gdImagePtr,
        dst_x: c_int,
        dst_y: c_int,
        src_x: c_int,
        src_y: c_int,
        dst_w: c_int,
        dst_h: c_int,
        src_w: c_int,
        src_h: c_int,
    );
    pub fn gdImageCopyResized(
        dst: gdImagePtr,
        src: gdImagePtr,
        dst_x: c_int,
        dst_y: c_int,
        src_x: c_int,
        src_y: c_int,
        dst_w: c_int,
        dst_h: c_int,
        src_w: c_int,
        src_h: c_int,
    );
    pub fn gdImageCopy(
        dst: gdImagePtr,
        src: gdImagePtr,
        dst_x: c_int,
        dst_y: c_int,
        src_x: c_int,
        src_y: c_int,
        w: c_int,
        h: c_int,
    );
    pub fn gdImageCopyMerge(
        dst: gdImagePtr,
        src: gdImagePtr,
        dst_x: c_int,
        dst_y: c_int,
        src_x: c_int,
        src_y: c_int,
        w: c_int,
        h: c_int,
        pct: c_int,
    );
    pub fn gdImageCopyMergeGray(
        dst: gdImagePtr,
        src: gdImagePtr,
        dst_x: c_int,
        dst_y: c_int,
        src_x: c_int,
        src_y: c_int,
        w: c_int,
        h: c_int,
        pct: c_int,
    );
    pub fn gdImageRotateInterpolated(src: gdImagePtr, angle: c_float, bgcolor: c_int)
    -> gdImagePtr;
    pub fn gdImageSetTile(im: gdImagePtr, tile: gdImagePtr);
    pub fn gdImageSetBrush(im: gdImagePtr, brush: gdImagePtr);
    pub fn gdImageGetPixel(im: gdImagePtr, x: c_int, y: c_int) -> c_int;
    pub fn gdImageSetPixel(im: gdImagePtr, x: c_int, y: c_int, color: c_int);
    pub fn gdImageSetAntiAliased(im: gdImagePtr, color: c_int);
    pub fn gdImageLine(im: gdImagePtr, x1: c_int, y1: c_int, x2: c_int, y2: c_int, c: c_int);
    pub fn gdImageDashedLine(im: gdImagePtr, x1: c_int, y1: c_int, x2: c_int, y2: c_int, c: c_int);
    pub fn gdImageRectangle(im: gdImagePtr, x1: c_int, y1: c_int, x2: c_int, y2: c_int, c: c_int);
    pub fn gdImageFilledRectangle(
        im: gdImagePtr,
        x1: c_int,
        y1: c_int,
        x2: c_int,
        y2: c_int,
        c: c_int,
    );
    pub fn gdImageArc(
        im: gdImagePtr,
        cx: c_int,
        cy: c_int,
        w: c_int,
        h: c_int,
        s: c_int,
        e: c_int,
        color: c_int,
    );
    pub fn gdImageEllipse(im: gdImagePtr, cx: c_int, cy: c_int, w: c_int, h: c_int, c: c_int);
    pub fn gdImageFillToBorder(im: gdImagePtr, x: c_int, y: c_int, border: c_int, color: c_int);
    pub fn gdImageFill(im: gdImagePtr, x: c_int, y: c_int, color: c_int);
    pub fn gdImageInterlace(im: gdImagePtr, interlace: c_int);
    pub fn gdImagePolygon(im: gdImagePtr, points: *mut gdPoint, count: c_int, color: c_int);
    pub fn gdImageOpenPolygon(im: gdImagePtr, points: *mut gdPoint, count: c_int, color: c_int);
    pub fn gdImageFilledPolygon(im: gdImagePtr, points: *mut gdPoint, count: c_int, color: c_int);
    pub fn gdImageChar(im: gdImagePtr, f: gdFontPtr, x: c_int, y: c_int, c: c_int, color: c_int);
    pub fn gdImageCharUp(im: gdImagePtr, f: gdFontPtr, x: c_int, y: c_int, c: c_int, color: c_int);
    pub fn gdImageSetClip(im: gdImagePtr, x1: c_int, y1: c_int, x2: c_int, y2: c_int);
    pub fn gdImageGetClip(
        im: gdImagePtr,
        x1: *mut c_int,
        y1: *mut c_int,
        x2: *mut c_int,
        y2: *mut c_int,
    );
    pub fn gdImageSetResolution(im: gdImagePtr, res_x: c_uint, res_y: c_uint);

    pub fn gdImageNegate(im: gdImagePtr) -> c_int;
    pub fn gdImageGrayScale(im: gdImagePtr) -> c_int;
    pub fn gdImageBrightness(im: gdImagePtr, brightness: c_int) -> c_int;
    pub fn gdImageContrast(im: gdImagePtr, contrast: c_double) -> c_int;
    pub fn gdImageColor(im: gdImagePtr, r: c_int, g: c_int, b: c_int, a: c_int) -> c_int;
    pub fn gdImageEdgeDetectQuick(im: gdImagePtr) -> c_int;
    pub fn gdImageEmboss(im: gdImagePtr) -> c_int;
    pub fn gdImageGaussianBlur(im: gdImagePtr) -> c_int;
    pub fn gdImageSelectiveBlur(im: gdImagePtr) -> c_int;
    pub fn gdImageMeanRemoval(im: gdImagePtr) -> c_int;
    pub fn gdImageSmooth(im: gdImagePtr, weight: c_float) -> c_int;
    pub fn gdImagePixelate(im: gdImagePtr, block_size: c_int, mode: c_uint) -> c_int;
    pub fn gdImageScatter(im: gdImagePtr, sub: c_int, plus: c_int) -> c_int;
    pub fn gdImageScatterColor(
        im: gdImagePtr,
        sub: c_int,
        plus: c_int,
        colors: *mut c_int,
        num_colors: c_uint,
    ) -> c_int;
    pub fn gdImageConvolution(
        im: gdImagePtr,
        filter: *mut [c_float; 3],
        filter_div: c_float,
        offset: c_float,
    ) -> c_int;
    pub fn gdImageFlipHorizontal(im: gdImagePtr);
    pub fn gdImageFlipVertical(im: gdImagePtr);
    pub fn gdImageFlipBoth(im: gdImagePtr);
    pub fn gdImageCrop(im: gdImagePtr, crop: *mut gdRect) -> gdImagePtr;
    pub fn gdImageCropAuto(im: gdImagePtr, mode: c_uint) -> gdImagePtr;
    pub fn gdImageCropThreshold(im: gdImagePtr, color: c_uint, threshold: c_float) -> gdImagePtr;
    pub fn gdImageSetInterpolationMethod(im: gdImagePtr, method: c_int) -> c_int;
    pub fn gdImageGetInterpolationMethod(im: gdImagePtr) -> c_int;
    pub fn gdImageScale(im: gdImagePtr, width: c_uint, height: c_uint) -> gdImagePtr;
    pub fn gdTransformAffineGetImage(
        dst: *mut gdImagePtr,
        src: gdImagePtr,
        src_area: *mut gdRect,
        affine: *const c_double,
    ) -> c_int;
    pub fn gdAffineTranslate(dst: *mut c_double, x: c_double, y: c_double) -> c_int;
    pub fn gdAffineScale(dst: *mut c_double, x: c_double, y: c_double) -> c_int;
    pub fn gdAffineRotate(dst: *mut c_double, angle: c_double) -> c_int;
    pub fn gdAffineShearHorizontal(dst: *mut c_double, angle: c_double) -> c_int;
    pub fn gdAffineShearVertical(dst: *mut c_double, angle: c_double) -> c_int;
    pub fn gdAffineConcat(dst: *mut c_double, m1: *const c_double, m2: *const c_double) -> c_int;
}

/// A message libgd reported (php-src's `php_gd_error_method()`):
/// syslog priority and text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GdMessage {
    pub message_priority: i32,
    pub message_text: Vec<u8>,
}

thread_local! {
    static PENDING_MESSAGE_ITEMS: RefCell<Vec<GdMessage>> = const { RefCell::new(Vec::new()) };
}

/// The messages libgd reported since the last call, oldest first.
pub fn take_message_items() -> Vec<GdMessage> {
    PENDING_MESSAGE_ITEMS.with(|message_cell| std::mem::take(&mut *message_cell.borrow_mut()))
}

/// Makes libgd report its messages to [`take_message_items`] (php-src's
/// `gdSetErrorMethod(php_gd_error_method)` in `PHP_MINIT`); calling it
/// again does nothing more.
pub fn install_error_method() {
    // SAFETY: sets a global function pointer to the glue's method.
    unsafe { nphp_gd_install_error_method() };
}

/// Called by the C glue with each formatted libgd message.
///
/// # Safety
///
/// `message_text` is null or a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_gd_report_message(
    message_priority: c_int,
    message_text: *const c_char,
) {
    if message_text.is_null() {
        return;
    }
    // SAFETY: the glue passes a NUL-terminated string it owns for the call.
    let text_bytes = unsafe { CStr::from_ptr(message_text) }.to_bytes().to_vec();
    PENDING_MESSAGE_ITEMS.with(|message_cell| {
        message_cell.borrow_mut().push(GdMessage {
            message_priority,
            message_text: text_bytes,
        });
    });
}

/// `php_error_docref()` of the shim (only code nphp doesn't build calls it).
///
/// # Safety
///
/// `message_text` is null or a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_gd_report_warning(message_text: *const c_char) {
    // SAFETY: the shim passes a NUL-terminated string.
    unsafe { nphp_gd_report_message(GD_WARNING, message_text) };
}

/// Every block starts with this many bytes holding its size, so a block
/// can be freed and grown with only its pointer, as C code does.
const BLOCK_HEADER_SIZE: usize = 16;
const BLOCK_ALIGNMENT: usize = 16;

fn make_block_layout(byte_count: usize) -> Option<Layout> {
    let total_size = byte_count.checked_add(BLOCK_HEADER_SIZE)?;
    Layout::from_size_align(total_size, BLOCK_ALIGNMENT).ok()
}

/// Allocates a block of `byte_count` bytes (zeroed when asked) after its
/// size header; null when the system has no memory left.
fn allocate_block(byte_count: usize, is_zeroed: bool) -> *mut c_void {
    let Some(block_layout) = make_block_layout(byte_count) else {
        return std::ptr::null_mut();
    };
    // SAFETY: the layout has a non-zero size (the header).
    let block_start = unsafe {
        if is_zeroed {
            alloc_zeroed(block_layout)
        } else {
            alloc(block_layout)
        }
    };
    if block_start.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: the block starts with room for the header, aligned to 16.
    unsafe {
        block_start.cast::<usize>().write(byte_count);
        block_start.add(BLOCK_HEADER_SIZE).cast()
    }
}

/// php-src's `emalloc()` past the hard limit or with no memory: PHP's
/// fatal error ends the process.
fn allocate_required_block(byte_count: usize, is_zeroed: bool) -> *mut c_void {
    allocation_counter::reserve_required_room(byte_count);
    let block_pointer = allocate_block(byte_count, is_zeroed);
    if block_pointer.is_null() {
        allocation_counter::exit_out_of_memory();
    }
    block_pointer
}

#[unsafe(no_mangle)]
pub extern "C" fn nphp_gd_allocate(byte_count: usize) -> *mut c_void {
    allocate_required_block(byte_count, false)
}

#[unsafe(no_mangle)]
pub extern "C" fn nphp_gd_allocate_fallible(byte_count: usize) -> *mut c_void {
    if !allocation_counter::reserve_memory_room(byte_count) {
        return std::ptr::null_mut();
    }
    allocate_block(byte_count, false)
}

#[unsafe(no_mangle)]
pub extern "C" fn nphp_gd_allocate_zeroed(
    item_count: usize,
    item_size: usize,
    is_fallible: c_int,
) -> *mut c_void {
    let Some(byte_count) = item_count.checked_mul(item_size) else {
        if is_fallible != 0 {
            return std::ptr::null_mut();
        }
        allocation_counter::exit_out_of_memory();
    };
    if is_fallible != 0 {
        if !allocation_counter::reserve_memory_room(byte_count) {
            return std::ptr::null_mut();
        }
        return allocate_block(byte_count, true);
    }
    allocate_required_block(byte_count, true)
}

#[unsafe(no_mangle)]
pub extern "C" fn nphp_gd_allocate_safely(
    item_count: usize,
    item_size: usize,
    extra_size: usize,
) -> *mut c_void {
    let Some(byte_count) = item_count
        .checked_mul(item_size)
        .and_then(|product_size| product_size.checked_add(extra_size))
    else {
        allocation_counter::exit_out_of_memory();
    };
    allocate_required_block(byte_count, false)
}

/// php-src's `_safe_femalloc()`: null past `memory_limit` (an overflow
/// still ends the process, as php-src's `zend_safe_address_guarded()`).
#[unsafe(no_mangle)]
pub extern "C" fn nphp_gd_allocate_safely_fallible(
    item_count: usize,
    item_size: usize,
    extra_size: usize,
) -> *mut c_void {
    let Some(byte_count) = item_count
        .checked_mul(item_size)
        .and_then(|product_size| product_size.checked_add(extra_size))
    else {
        allocation_counter::exit_out_of_memory();
    };
    nphp_gd_allocate_fallible(byte_count)
}

#[unsafe(no_mangle)]
pub extern "C" fn nphp_gd_reallocate(old_pointer: *mut c_void, byte_count: usize) -> *mut c_void {
    if old_pointer.is_null() {
        return nphp_gd_allocate(byte_count);
    }
    // SAFETY: every block of these functions starts with its size header.
    let block_start = unsafe { old_pointer.cast::<u8>().sub(BLOCK_HEADER_SIZE) };
    // SAFETY: the header holds the size the block was made with.
    let old_size = unsafe { block_start.cast::<usize>().read() };
    let (Some(old_layout), Some(_)) = (make_block_layout(old_size), make_block_layout(byte_count))
    else {
        allocation_counter::exit_out_of_memory();
    };
    if byte_count > old_size {
        allocation_counter::reserve_required_room(byte_count - old_size);
    }
    // SAFETY: the block was made with `old_layout`; the new size fits a
    // layout of the same alignment.
    let new_start = unsafe { realloc(block_start, old_layout, byte_count + BLOCK_HEADER_SIZE) };
    if new_start.is_null() {
        allocation_counter::exit_out_of_memory();
    }
    // SAFETY: as in `allocate_block`.
    unsafe {
        new_start.cast::<usize>().write(byte_count);
        new_start.add(BLOCK_HEADER_SIZE).cast()
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn nphp_gd_release(old_pointer: *mut c_void) {
    if old_pointer.is_null() {
        return;
    }
    // SAFETY: every block of these functions starts with its size header.
    unsafe {
        let block_start = old_pointer.cast::<u8>().sub(BLOCK_HEADER_SIZE);
        let old_size = block_start.cast::<usize>().read();
        if let Some(old_layout) = make_block_layout(old_size) {
            dealloc(block_start, old_layout);
        }
    }
}

/// php-src's `estrndup()`.
///
/// # Safety
///
/// `source_bytes` points to at least `byte_count` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_gd_duplicate_bytes(
    source_bytes: *const c_char,
    byte_count: usize,
) -> *mut c_char {
    let copy_pointer = nphp_gd_allocate(byte_count + 1).cast::<c_char>();
    // SAFETY: the source has `byte_count` bytes; the copy has one more.
    unsafe {
        std::ptr::copy_nonoverlapping(source_bytes, copy_pointer, byte_count);
        copy_pointer.add(byte_count).write(0);
    }
    copy_pointer
}

/// php-src's `estrdup()`.
///
/// # Safety
///
/// `source_text` is a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_gd_duplicate_text(source_text: *const c_char) -> *mut c_char {
    // SAFETY: C passes a NUL-terminated string.
    let text_length = unsafe { CStr::from_ptr(source_text) }.to_bytes().len();
    // SAFETY: the string has `text_length` bytes.
    unsafe { nphp_gd_duplicate_bytes(source_text, text_length) }
}

/// Frees memory libgd returned (`gdFree()`; the bundled copy's `gdFree` is
/// `efree`).
pub fn release_gd_memory(old_pointer: *mut c_void) {
    nphp_gd_release(old_pointer);
}
