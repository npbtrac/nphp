//! Bitmap fonts: the five built into libgd, `GdFont` objects that
//! `imageloadfont()` reads, and the functions that draw with them
//! (php-src's `imageloadfont()`, `php_find_gd_font()`, `php_imagechar()`
//! and `php_gdimagecharup()`).

use std::cell::RefCell;
use std::ffi::c_char;
use std::rc::Rc;

use nphp_ext_api::php_stream::{self, PhpStream, StreamOpenFlag};
use nphp_ext_api::{NativeContext, NativeContextShortcut, NativeResult, ObjectPayload, PhpValue};
use nphp_libgd_sys as gd_sys;

use crate::{read_image_argument, run_gd_call};

/// A font `imageloadfont()` read: the libgd font and the pixel bytes its
/// `data` points into.
struct LoadedFont {
    font_header: Box<gd_sys::gdFont>,
    _pixel_bytes: Vec<u8>,
}

/// The data of a `GdFont`.
pub(crate) struct FontPayload {
    loaded_font: RefCell<Option<LoadedFont>>,
}

impl FontPayload {
    fn get_font_pointer(&self) -> gd_sys::gdFontPtr {
        match &mut *self.loaded_font.borrow_mut() {
            Some(loaded_font) => &mut *loaded_font.font_header,
            None => std::ptr::null_mut(),
        }
    }
}

impl ObjectPayload for FontPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        Vec::new()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn describe_construct_error(&self) -> Option<String> {
        Some("You cannot initialize a GdFont object except through helper functions".to_string())
    }

    fn is_uncloneable(&self) -> bool {
        true
    }
}

pub(crate) fn create_unset_font_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(FontPayload {
        loaded_font: RefCell::new(None),
    })
}

/// The header of a font file: `nchars`, `offset`, `w`, `h` as native
/// `int`s (php-src's `sizeof(gdFont) - sizeof(char *)`).
const FONT_HEADER_SIZE: usize = 16;

/// php-src's `FLIPWORD()`.
fn flip_word_bytes(word_value: i32) -> i32 {
    word_value.swap_bytes()
}

/// libgd's `overflow2()`, which warns about what it refuses.
fn check_overflow(first_factor: i32, second_factor: i32) -> bool {
    // SAFETY: plain arithmetic in C.
    unsafe { gd_sys::overflow2(first_factor, second_factor) != 0 }
}

/// `imageloadfont()`.
pub(crate) fn run_imageloadfont(native_context: &mut dyn NativeContext) -> NativeResult {
    let file_path = native_context.read_string_argument(0);
    if file_path.get_byte_slice().contains(&0) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "filename",
            "must not contain any null bytes",
        ));
    }
    run_gd_call(native_context, |native_context| {
        let open_flag = StreamOpenFlag {
            use_include_path: false,
            report_errors: true,
            is_for_include: false,
            is_header_only: false,
        };
        let Some(stream_resource) = php_stream::open_stream(
            native_context,
            file_path.get_byte_slice(),
            b"rb",
            open_flag,
            None,
        )?
        else {
            return Ok(PhpValue::Bool(false));
        };
        let Some(php_stream) = PhpStream::find_resource_stream(&stream_resource) else {
            return Ok(PhpValue::Bool(false));
        };
        let load_result = load_font_file(native_context, &php_stream);
        php_stream::close_stream_resource(native_context, &stream_resource);
        let Some(loaded_font) = load_result else {
            return Ok(PhpValue::Bool(false));
        };
        let font_object = native_context.create_bare_object("GdFont")?;
        font_object.set_native_payload(Rc::new(FontPayload {
            loaded_font: RefCell::new(Some(loaded_font)),
        }));
        Ok(PhpValue::Object(font_object))
    })
}

/// Reads a font file as php-src's `imageloadfont()` does, with its
/// warnings; `None` when it isn't a font.
fn load_font_file(
    native_context: &mut dyn NativeContext,
    php_stream: &PhpStream,
) -> Option<LoadedFont> {
    let mut header_bytes: Vec<u8> = Vec::new();
    let mut last_read_count: i64 = 0;
    while header_bytes.len() < FONT_HEADER_SIZE {
        match php_stream.read_bytes(native_context, FONT_HEADER_SIZE - header_bytes.len()) {
            Some(chunk_bytes) if !chunk_bytes.is_empty() => {
                last_read_count = chunk_bytes.len() as i64;
                header_bytes.extend_from_slice(&chunk_bytes);
            }
            Some(_) => {
                last_read_count = 0;
                break;
            }
            None => {
                last_read_count = -1;
                break;
            }
        }
    }
    if last_read_count <= 0 {
        if php_stream.is_at_end(native_context) {
            crate::report_gd_warning(native_context, "End of file while reading header");
        } else {
            crate::report_gd_warning(native_context, "Error while reading header");
        }
        return None;
    }
    let read_header_int = |field_index: usize| {
        let field_start = field_index * 4;
        i32::from_ne_bytes(
            header_bytes[field_start..field_start + 4]
                .try_into()
                .expect("the header has 16 bytes"),
        )
    };
    let mut char_count = read_header_int(0);
    let char_offset = read_header_int(1);
    let mut char_width = read_header_int(2);
    let mut char_height = read_header_int(3);
    let body_start = php_stream.get_position();
    php_stream.seek_position(native_context, 0, 2);
    let body_size_check = (php_stream.get_position() - FONT_HEADER_SIZE as i64) as i32;
    php_stream.seek_position(native_context, body_start, 0);
    let is_invalid_header = |native_context: &mut dyn NativeContext,
                             char_count: i32,
                             char_height: i32,
                             char_width: i32| {
        let is_overflow = check_overflow(char_count, char_height)
            || check_overflow(char_count.wrapping_mul(char_height), char_width);
        crate::report_gd_messages(native_context);
        is_overflow
    };
    if is_invalid_header(native_context, char_count, char_height, char_width) {
        crate::report_gd_warning(native_context, "Error reading font, invalid font header");
        return None;
    }
    let mut body_size = char_width
        .wrapping_mul(char_height)
        .wrapping_mul(char_count);
    if body_size != body_size_check {
        char_width = flip_word_bytes(char_width);
        char_height = flip_word_bytes(char_height);
        char_count = flip_word_bytes(char_count);
        if is_invalid_header(native_context, char_count, char_height, char_width) {
            crate::report_gd_warning(native_context, "Error reading font, invalid font header");
            return None;
        }
        body_size = char_width
            .wrapping_mul(char_height)
            .wrapping_mul(char_count);
    }
    if body_size != body_size_check {
        crate::report_gd_warning(native_context, "Error reading font");
        return None;
    }
    let body_length = usize::try_from(body_size).unwrap_or(0);
    let mut pixel_bytes: Vec<u8> = Vec::with_capacity(body_length);
    last_read_count = 0;
    while pixel_bytes.len() < body_length {
        match php_stream.read_bytes(native_context, body_length - pixel_bytes.len()) {
            Some(chunk_bytes) if !chunk_bytes.is_empty() => {
                last_read_count = chunk_bytes.len() as i64;
                pixel_bytes.extend_from_slice(&chunk_bytes);
            }
            Some(_) => {
                last_read_count = 0;
                break;
            }
            None => {
                last_read_count = -1;
                break;
            }
        }
    }
    if last_read_count <= 0 {
        if php_stream.is_at_end(native_context) {
            crate::report_gd_warning(native_context, "End of file while reading body");
        } else {
            crate::report_gd_warning(native_context, "Error while reading body");
        }
        return None;
    }
    let mut font_header = Box::new(gd_sys::gdFont {
        nchars: char_count,
        offset: char_offset,
        w: char_width,
        h: char_height,
        data: std::ptr::null_mut(),
    });
    font_header.data = pixel_bytes.as_mut_ptr().cast::<c_char>();
    Some(LoadedFont {
        font_header,
        _pixel_bytes: pixel_bytes,
    })
}

/// The font of a `GdFont|int` parameter (php-src's `php_find_gd_font()`):
/// a loaded font, or one of the five built-in fonts (1 to 5; below 1 is
/// the smallest, above 5 the largest).
fn find_font_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> (gd_sys::gdFontPtr, Option<Rc<dyn ObjectPayload>>) {
    let font_value = native_context
        .read_argument(parameter_index)
        .resolve_reference();
    if let PhpValue::Object(font_object) = &font_value
        && let Some(object_payload) = font_object.get_native_payload()
    {
        let font_pointer = object_payload
            .as_any()
            .downcast_ref::<FontPayload>()
            .map_or(std::ptr::null_mut(), FontPayload::get_font_pointer);
        if !font_pointer.is_null() {
            return (font_pointer, Some(object_payload));
        }
    }
    let font_number = match font_value {
        PhpValue::Int(font_number) => font_number,
        _ => 0,
    };
    // SAFETY: the built-in fonts are static data of libgd.
    let font_pointer = unsafe {
        match font_number {
            1 => gd_sys::gdFontTiny,
            2 => gd_sys::gdFontSmall,
            3 => gd_sys::gdFontMediumBold,
            4 => gd_sys::gdFontLarge,
            5 => gd_sys::gdFontGiant,
            _ if font_number < 1 => gd_sys::gdFontTiny,
            _ => gd_sys::gdFontGiant,
        }
    };
    (font_pointer, None)
}

fn run_font_size(native_context: &mut dyn NativeContext, is_height: bool) -> NativeResult {
    let (font_pointer, _font_payload) = find_font_argument(native_context, 0);
    // SAFETY: a built-in font, or a loaded one its payload keeps alive.
    let font_header = unsafe { &*font_pointer };
    Ok(PhpValue::Int(i64::from(if is_height {
        font_header.h
    } else {
        font_header.w
    })))
}

/// `imagefontwidth()`.
pub(crate) fn run_imagefontwidth(native_context: &mut dyn NativeContext) -> NativeResult {
    run_font_size(native_context, false)
}

/// `imagefontheight()`.
pub(crate) fn run_imagefontheight(native_context: &mut dyn NativeContext) -> NativeResult {
    run_font_size(native_context, true)
}

/// How `php_imagechar()` draws.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CharMode {
    SingleChar,
    SingleCharUp,
    WholeString,
    WholeStringUp,
}

/// php-src's `php_gdimagecharup()`: a character turned 90 degrees
/// counter-clockwise, drawn pixel by pixel.
fn draw_char_up(
    image_pointer: gd_sys::gdImagePtr,
    font_pointer: gd_sys::gdFontPtr,
    start_x: i32,
    start_y: i32,
    char_code: i32,
    draw_color: i32,
) {
    // SAFETY: a font libgd or a `GdFont` keeps alive for the call.
    let font_header = unsafe { &*font_pointer };
    if char_code < font_header.offset
        || char_code >= font_header.offset.wrapping_add(font_header.nchars)
    {
        return;
    }
    let first_pixel = i64::from(char_code - font_header.offset)
        * i64::from(font_header.h)
        * i64::from(font_header.w);
    let mut column_index: i64 = 0;
    let mut pixel_y = start_y;
    while pixel_y > start_y.wrapping_sub(font_header.w) {
        let mut row_index: i64 = 0;
        let mut pixel_x = start_x;
        while pixel_x < start_x.wrapping_add(font_header.h) {
            let pixel_index = first_pixel + row_index * i64::from(font_header.w) + column_index;
            // SAFETY: the index stays inside the character's pixels
            // (`w * h` bytes from `first_pixel`).
            let pixel_byte = unsafe { *font_header.data.offset(pixel_index as isize) };
            if pixel_byte != 0 {
                // SAFETY: libgd checks the coordinates.
                unsafe { gd_sys::gdImageSetPixel(image_pointer, pixel_x, pixel_y, draw_color) };
            }
            row_index += 1;
            pixel_x += 1;
        }
        column_index += 1;
        pixel_y -= 1;
    }
}

fn run_image_char(native_context: &mut dyn NativeContext, char_mode: CharMode) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let (font_pointer, _font_payload) = find_font_argument(native_context, 1);
    let mut draw_x = native_context.read_int_argument(2) as u32;
    let mut draw_y = native_context.read_int_argument(3) as u32;
    let text_bytes = native_context.read_string_argument(4);
    let draw_color = native_context.read_int_argument(5) as i32;
    run_gd_call(native_context, |_native_context| {
        let text_slice = text_bytes.get_byte_slice();
        // SAFETY: a font libgd or the `GdFont` argument keeps alive.
        let font_width = unsafe { (*font_pointer).w };
        match char_mode {
            CharMode::SingleChar | CharMode::SingleCharUp => {
                let char_code = i32::from(text_slice.first().copied().unwrap_or(0));
                if char_mode == CharMode::SingleChar {
                    // SAFETY: libgd checks the character and coordinates.
                    unsafe {
                        gd_sys::gdImageChar(
                            image_pointer,
                            font_pointer,
                            draw_x as i32,
                            draw_y as i32,
                            char_code,
                            draw_color,
                        );
                    }
                } else {
                    draw_char_up(
                        image_pointer,
                        font_pointer,
                        draw_x as i32,
                        draw_y as i32,
                        char_code,
                        draw_color,
                    );
                }
            }
            CharMode::WholeString | CharMode::WholeStringUp => {
                // php-src copies the string and stops at its first NUL.
                let text_end = text_slice
                    .iter()
                    .position(|text_byte| *text_byte == 0)
                    .unwrap_or(text_slice.len());
                for text_byte in &text_slice[..text_end] {
                    if char_mode == CharMode::WholeString {
                        // SAFETY: as above.
                        unsafe {
                            gd_sys::gdImageChar(
                                image_pointer,
                                font_pointer,
                                draw_x as i32,
                                draw_y as i32,
                                i32::from(*text_byte),
                                draw_color,
                            );
                        }
                        draw_x = draw_x.wrapping_add(font_width as u32);
                    } else {
                        // php-src passes the byte as a (signed) char here.
                        // SAFETY: as above.
                        unsafe {
                            gd_sys::gdImageCharUp(
                                image_pointer,
                                font_pointer,
                                draw_x as i32,
                                draw_y as i32,
                                i32::from(*text_byte as i8),
                                draw_color,
                            );
                        }
                        draw_y = draw_y.wrapping_sub(font_width as u32);
                    }
                }
            }
        }
        Ok(PhpValue::Bool(true))
    })
}

/// `imagechar()`.
pub(crate) fn run_imagechar(native_context: &mut dyn NativeContext) -> NativeResult {
    run_image_char(native_context, CharMode::SingleChar)
}

/// `imagecharup()`.
pub(crate) fn run_imagecharup(native_context: &mut dyn NativeContext) -> NativeResult {
    run_image_char(native_context, CharMode::SingleCharUp)
}

/// `imagestring()`.
pub(crate) fn run_imagestring(native_context: &mut dyn NativeContext) -> NativeResult {
    run_image_char(native_context, CharMode::WholeString)
}

/// `imagestringup()`.
pub(crate) fn run_imagestringup(native_context: &mut dyn NativeContext) -> NativeResult {
    run_image_char(native_context, CharMode::WholeStringUp)
}
