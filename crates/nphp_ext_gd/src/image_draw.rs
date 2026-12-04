//! Colours, pixels, drawing and the image's settings (php-src's
//! `imagecolor*()`, `imageline()`, `imagepolygon()`, `imagesetstyle()`,
//! ... in `gd.c`).

use std::ffi::c_int;

use nphp_ext_api::{
    ArrayKey, DiagnosticLevel, NativeContext, NativeContextShortcut, NativeError, NativeResult,
    PhpArray, PhpString, PhpValue,
};
use nphp_libgd_sys as gd_sys;

use crate::image_object::find_image_payload;
use crate::{ImagePayload, create_value_error, read_image_argument, run_gd_call};

/// php-src's `ZEND_LONG_INT_OVFL()`.
fn is_outside_int(long_value: i64) -> bool {
    long_value > i64::from(i32::MAX) || long_value < i64::from(i32::MIN)
}

/// The libgd image behind a pointer the payload keeps alive for the call.
fn borrow_image<'image_life>(
    image_pointer: gd_sys::gdImagePtr,
) -> &'image_life mut gd_sys::gdImage {
    // SAFETY: `read_image_argument()` gives the live image of a `GdImage`
    // argument, which the call's arguments keep alive.
    unsafe { &mut *image_pointer }
}

/// php-src's `CHECK_RGBA_RANGE()`.
fn check_color_part(
    native_context: &dyn NativeContext,
    part_value: i64,
    part_maximum: i64,
    argument_number: usize,
    parameter_name: &str,
) -> Result<(), NativeError> {
    if part_value < 0 || part_value > part_maximum {
        return Err(create_value_error(
            native_context,
            argument_number,
            parameter_name,
            &format!("must be between 0 and {part_maximum} (inclusive)"),
        ));
    }
    Ok(())
}

/// Reads the red, green and blue arguments (and alpha with `has_alpha`)
/// from parameter 1 on, checked as php-src checks them.
fn read_color_parts(
    native_context: &mut dyn NativeContext,
    has_alpha: bool,
) -> Result<[c_int; 4], NativeError> {
    let red_value = native_context.read_int_argument(1);
    let green_value = native_context.read_int_argument(2);
    let blue_value = native_context.read_int_argument(3);
    let alpha_value = if has_alpha {
        native_context.read_int_argument(4)
    } else {
        0
    };
    check_color_part(native_context, red_value, gd_sys::gdRedMax, 2, "red")?;
    check_color_part(native_context, green_value, gd_sys::gdGreenMax, 3, "green")?;
    check_color_part(native_context, blue_value, gd_sys::gdBlueMax, 4, "blue")?;
    if has_alpha {
        check_color_part(native_context, alpha_value, gd_sys::gdAlphaMax, 5, "alpha")?;
    }
    Ok([
        red_value as c_int,
        green_value as c_int,
        blue_value as c_int,
        alpha_value as c_int,
    ])
}

/// A function of an image and a colour, returning an int.
type ColorFunction = unsafe extern "C" fn(gd_sys::gdImagePtr, c_int, c_int, c_int) -> c_int;
type AlphaColorFunction =
    unsafe extern "C" fn(gd_sys::gdImagePtr, c_int, c_int, c_int, c_int) -> c_int;

fn run_color_function(
    native_context: &mut dyn NativeContext,
    color_function: ColorFunction,
    is_allocation: bool,
) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let [red_value, green_value, blue_value, _] = read_color_parts(native_context, false)?;
    run_gd_call(native_context, |_native_context| {
        // SAFETY: a live image; libgd checks the colour.
        let color_index =
            unsafe { color_function(image_pointer, red_value, green_value, blue_value) };
        if is_allocation && color_index < 0 {
            return Ok(PhpValue::Bool(false));
        }
        Ok(PhpValue::Int(i64::from(color_index)))
    })
}

fn run_alpha_color_function(
    native_context: &mut dyn NativeContext,
    color_function: AlphaColorFunction,
    is_allocation: bool,
) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let [red_value, green_value, blue_value, alpha_value] = read_color_parts(native_context, true)?;
    run_gd_call(native_context, |_native_context| {
        // SAFETY: a live image; libgd checks the colour.
        let color_index = unsafe {
            color_function(
                image_pointer,
                red_value,
                green_value,
                blue_value,
                alpha_value,
            )
        };
        if is_allocation && color_index < 0 {
            return Ok(PhpValue::Bool(false));
        }
        Ok(PhpValue::Int(i64::from(color_index)))
    })
}

/// `imagecolorallocate()`.
pub(crate) fn run_imagecolorallocate(native_context: &mut dyn NativeContext) -> NativeResult {
    run_color_function(native_context, gd_sys::gdImageColorAllocate, true)
}

/// `imagecolorclosest()`.
pub(crate) fn run_imagecolorclosest(native_context: &mut dyn NativeContext) -> NativeResult {
    run_color_function(native_context, gd_sys::gdImageColorClosest, false)
}

/// `imagecolorclosesthwb()`.
pub(crate) fn run_imagecolorclosesthwb(native_context: &mut dyn NativeContext) -> NativeResult {
    run_color_function(native_context, gd_sys::gdImageColorClosestHWB, false)
}

/// `imagecolorresolve()`.
pub(crate) fn run_imagecolorresolve(native_context: &mut dyn NativeContext) -> NativeResult {
    run_color_function(native_context, gd_sys::gdImageColorResolve, false)
}

/// `imagecolorexact()`.
pub(crate) fn run_imagecolorexact(native_context: &mut dyn NativeContext) -> NativeResult {
    run_color_function(native_context, gd_sys::gdImageColorExact, false)
}

/// `imagecolorallocatealpha()`.
pub(crate) fn run_imagecolorallocatealpha(native_context: &mut dyn NativeContext) -> NativeResult {
    run_alpha_color_function(native_context, gd_sys::gdImageColorAllocateAlpha, true)
}

/// `imagecolorresolvealpha()`.
pub(crate) fn run_imagecolorresolvealpha(native_context: &mut dyn NativeContext) -> NativeResult {
    run_alpha_color_function(native_context, gd_sys::gdImageColorResolveAlpha, false)
}

/// `imagecolorclosestalpha()`.
pub(crate) fn run_imagecolorclosestalpha(native_context: &mut dyn NativeContext) -> NativeResult {
    run_alpha_color_function(native_context, gd_sys::gdImageColorClosestAlpha, false)
}

/// `imagecolorexactalpha()`.
pub(crate) fn run_imagecolorexactalpha(native_context: &mut dyn NativeContext) -> NativeResult {
    run_alpha_color_function(native_context, gd_sys::gdImageColorExactAlpha, false)
}

/// Runs `image_change` on the image of argument 0 with the int arguments
/// after it, and returns true (the many `imageline()`-like functions).
fn run_int_drawing<const ARGUMENT_COUNT: usize>(
    native_context: &mut dyn NativeContext,
    image_change: impl FnOnce(gd_sys::gdImagePtr, [c_int; ARGUMENT_COUNT]),
) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let mut int_arguments = [0 as c_int; ARGUMENT_COUNT];
    for (argument_offset, int_argument) in int_arguments.iter_mut().enumerate() {
        *int_argument = native_context.read_int_argument(argument_offset + 1) as c_int;
    }
    run_gd_call(native_context, |_native_context| {
        image_change(image_pointer, int_arguments);
        Ok(PhpValue::Bool(true))
    })
}

/// `imagesetthickness()`.
pub(crate) fn run_imagesetthickness(native_context: &mut dyn NativeContext) -> NativeResult {
    // SAFETY: a live image.
    run_int_drawing::<1>(native_context, |image_pointer, [line_thickness]| unsafe {
        gd_sys::gdImageSetThickness(image_pointer, line_thickness);
    })
}

/// `imagefilledellipse()`.
pub(crate) fn run_imagefilledellipse(native_context: &mut dyn NativeContext) -> NativeResult {
    let ellipse_width = native_context.read_int_argument(3);
    if ellipse_width < 0 || is_outside_int(ellipse_width) {
        return Err(create_value_error(
            native_context,
            4,
            "width",
            &format!("must be between 0 and {}", i32::MAX),
        ));
    }
    run_int_drawing::<5>(
        native_context,
        // SAFETY: a live image; libgd clips the drawing.
        |image_pointer,
         [
            center_x,
            center_y,
            ellipse_width,
            ellipse_height,
            draw_color,
        ]| unsafe {
            gd_sys::gdImageFilledEllipse(
                image_pointer,
                center_x,
                center_y,
                ellipse_width,
                ellipse_height,
                draw_color,
            );
        },
    )
}

/// php-src keeps a negative angle above -360.
fn reduce_negative_angle(angle_value: c_int) -> c_int {
    if angle_value < 0 {
        angle_value % 360
    } else {
        angle_value
    }
}

/// `imagefilledarc()`.
pub(crate) fn run_imagefilledarc(native_context: &mut dyn NativeContext) -> NativeResult {
    run_int_drawing::<8>(
        native_context,
        |image_pointer,
         [
            center_x,
            center_y,
            arc_width,
            arc_height,
            start_angle,
            end_angle,
            draw_color,
            arc_style,
        ]| {
            // SAFETY: a live image; libgd clips the drawing.
            unsafe {
                gd_sys::gdImageFilledArc(
                    image_pointer,
                    center_x,
                    center_y,
                    arc_width,
                    arc_height,
                    reduce_negative_angle(start_angle),
                    reduce_negative_angle(end_angle),
                    draw_color,
                    arc_style,
                );
            }
        },
    )
}

/// `imagearc()`.
pub(crate) fn run_imagearc(native_context: &mut dyn NativeContext) -> NativeResult {
    run_int_drawing::<7>(
        native_context,
        |image_pointer,
         [
            center_x,
            center_y,
            arc_width,
            arc_height,
            start_angle,
            end_angle,
            draw_color,
        ]| {
            // SAFETY: a live image; libgd clips the drawing.
            unsafe {
                gd_sys::gdImageArc(
                    image_pointer,
                    center_x,
                    center_y,
                    arc_width,
                    arc_height,
                    reduce_negative_angle(start_angle),
                    reduce_negative_angle(end_angle),
                    draw_color,
                );
            }
        },
    )
}

/// `imageellipse()`.
pub(crate) fn run_imageellipse(native_context: &mut dyn NativeContext) -> NativeResult {
    run_int_drawing::<5>(
        native_context,
        // SAFETY: a live image; libgd clips the drawing.
        |image_pointer,
         [
            center_x,
            center_y,
            ellipse_width,
            ellipse_height,
            draw_color,
        ]| unsafe {
            gd_sys::gdImageEllipse(
                image_pointer,
                center_x,
                center_y,
                ellipse_width,
                ellipse_height,
                draw_color,
            );
        },
    )
}

/// `imagealphablending()`.
pub(crate) fn run_imagealphablending(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let is_blending = native_context.read_bool_argument(1);
    // SAFETY: a live image.
    unsafe { gd_sys::gdImageAlphaBlending(image_pointer, c_int::from(is_blending)) };
    Ok(PhpValue::Bool(true))
}

/// `imagesavealpha()`.
pub(crate) fn run_imagesavealpha(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let is_saving = native_context.read_bool_argument(1);
    // SAFETY: a live image.
    unsafe { gd_sys::gdImageSaveAlpha(image_pointer, c_int::from(is_saving)) };
    Ok(PhpValue::Bool(true))
}

/// `imagelayereffect()`.
pub(crate) fn run_imagelayereffect(native_context: &mut dyn NativeContext) -> NativeResult {
    // SAFETY: a live image.
    run_int_drawing::<1>(native_context, |image_pointer, [layer_effect]| unsafe {
        gd_sys::gdImageAlphaBlending(image_pointer, layer_effect);
    })
}

/// `imagesetstyle()`.
pub(crate) fn run_imagesetstyle(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let style_array = native_context.read_array_argument(1);
    if style_array.is_empty() {
        return Err(create_value_error(
            native_context,
            2,
            "style",
            "must not be empty",
        ));
    }
    let style_values: Vec<PhpValue> = style_array
        .iterate_entry_items()
        .map(|(_, style_value)| style_value.clone())
        .collect();
    let mut style_items: Vec<c_int> = style_values
        .iter()
        .map(|style_value| native_context.convert_to_int(style_value) as c_int)
        .collect();
    run_gd_call(native_context, |_native_context| {
        // SAFETY: a live image; libgd copies the style.
        unsafe {
            gd_sys::gdImageSetStyle(
                image_pointer,
                style_items.as_mut_ptr(),
                style_items.len() as c_int,
            );
        }
        Ok(PhpValue::Bool(true))
    })
}

/// `imageistruecolor()`.
pub(crate) fn run_imageistruecolor(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    Ok(PhpValue::Bool(borrow_image(image_pointer).trueColor != 0))
}

/// `imagetruecolortopalette()`.
pub(crate) fn run_imagetruecolortopalette(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let is_dithered = native_context.read_bool_argument(1);
    let color_count = native_context.read_int_argument(2);
    if color_count <= 0 || is_outside_int(color_count) {
        return Err(create_value_error(
            native_context,
            3,
            "num_colors",
            &format!("must be between 1 and {}", i32::MAX),
        ));
    }
    run_gd_call(native_context, |native_context| {
        // SAFETY: a live image.
        let is_converted = unsafe {
            gd_sys::gdImageTrueColorToPalette(
                image_pointer,
                c_int::from(is_dithered),
                color_count as c_int,
            )
        } != 0;
        if is_converted {
            return Ok(PhpValue::Bool(true));
        }
        crate::report_gd_messages(native_context);
        crate::report_gd_warning(native_context, "Couldn't convert to palette");
        Ok(PhpValue::Bool(false))
    })
}

/// `imagepalettetotruecolor()`.
pub(crate) fn run_imagepalettetotruecolor(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    run_gd_call(native_context, |_native_context| {
        // SAFETY: a live image.
        let is_converted = unsafe { gd_sys::gdImagePaletteToTrueColor(image_pointer) } != 0;
        Ok(PhpValue::Bool(is_converted))
    })
}

/// `imagecolormatch()`.
pub(crate) fn run_imagecolormatch(native_context: &mut dyn NativeContext) -> NativeResult {
    let true_color_image = read_image_argument(native_context, 0)?;
    let palette_image = read_image_argument(native_context, 1)?;
    run_gd_call(native_context, |native_context| {
        // SAFETY: two live images.
        let match_result = unsafe { gd_sys::gdImageColorMatch(true_color_image, palette_image) };
        match match_result {
            -1 => Err(create_value_error(
                native_context,
                1,
                "image1",
                "must be TrueColor",
            )),
            -2 => Err(create_value_error(
                native_context,
                2,
                "image2",
                "must be Palette",
            )),
            -3 => Err(create_value_error(
                native_context,
                2,
                "image2",
                "must be the same size as argument #1 ($im1)",
            )),
            -4 => Err(create_value_error(
                native_context,
                2,
                "image2",
                "must have at least one color",
            )),
            _ => Ok(PhpValue::Bool(true)),
        }
    })
}

/// Keeps `linked_value` alive with the image of argument 0.
fn keep_linked_argument(native_context: &dyn NativeContext, linked_value: PhpValue) {
    if let Some(object_payload) = find_image_payload(&native_context.read_argument(0))
        && let Some(image_payload) = object_payload.as_any().downcast_ref::<ImagePayload>()
    {
        image_payload.keep_linked_image(linked_value);
    }
}

/// `imagesettile()`.
pub(crate) fn run_imagesettile(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let tile_pointer = read_image_argument(native_context, 1)?;
    keep_linked_argument(native_context, native_context.read_argument(1));
    run_gd_call(native_context, |_native_context| {
        // SAFETY: two live images; the tile is kept alive with the image.
        unsafe { gd_sys::gdImageSetTile(image_pointer, tile_pointer) };
        Ok(PhpValue::Bool(true))
    })
}

/// `imagesetbrush()`.
pub(crate) fn run_imagesetbrush(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let brush_pointer = read_image_argument(native_context, 1)?;
    keep_linked_argument(native_context, native_context.read_argument(1));
    run_gd_call(native_context, |_native_context| {
        // SAFETY: two live images; the brush is kept alive with the image.
        unsafe { gd_sys::gdImageSetBrush(image_pointer, brush_pointer) };
        Ok(PhpValue::Bool(true))
    })
}

/// `imagepalettecopy()`.
pub(crate) fn run_imagepalettecopy(native_context: &mut dyn NativeContext) -> NativeResult {
    let target_image = read_image_argument(native_context, 0)?;
    let source_image = read_image_argument(native_context, 1)?;
    run_gd_call(native_context, |_native_context| {
        // SAFETY: two live images.
        unsafe { gd_sys::gdImagePaletteCopy(target_image, source_image) };
        Ok(PhpValue::Null)
    })
}

/// php-src's `gdImageBoundsSafe()`: inside the clipping rectangle.
fn is_inside_clip(gd_image: &gd_sys::gdImage, pixel_x: i64, pixel_y: i64) -> bool {
    !(pixel_y < i64::from(gd_image.cy1)
        || pixel_y > i64::from(gd_image.cy2)
        || pixel_x < i64::from(gd_image.cx1)
        || pixel_x > i64::from(gd_image.cx2))
}

/// `imagecolorat()`.
pub(crate) fn run_imagecolorat(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let pixel_x = native_context.read_int_argument(1);
    let pixel_y = native_context.read_int_argument(2);
    let gd_image = borrow_image(image_pointer);
    let is_inside = is_inside_clip(gd_image, pixel_x, pixel_y)
        // The clipping rectangle is always inside the image; check anyway.
        && pixel_x >= 0
        && pixel_y >= 0
        && pixel_x < i64::from(gd_image.sx)
        && pixel_y < i64::from(gd_image.sy);
    if gd_image.trueColor != 0 {
        if !gd_image.tpixels.is_null() && is_inside {
            // SAFETY: the pixel is inside the image.
            let pixel_color =
                unsafe { *(*gd_image.tpixels.add(pixel_y as usize)).add(pixel_x as usize) };
            return Ok(PhpValue::Int(i64::from(pixel_color)));
        }
    } else if !gd_image.pixels.is_null() && is_inside {
        // SAFETY: the pixel is inside the image.
        let pixel_color =
            unsafe { *(*gd_image.pixels.add(pixel_y as usize)).add(pixel_x as usize) };
        return Ok(PhpValue::Int(i64::from(pixel_color)));
    }
    native_context.report_notice(&format!("{pixel_x},{pixel_y} is out of bounds"));
    Ok(PhpValue::Bool(false))
}

/// `imagecolordeallocate()`.
pub(crate) fn run_imagecolordeallocate(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let color_index = native_context.read_int_argument(1) as c_int;
    let gd_image = borrow_image(image_pointer);
    if gd_image.trueColor != 0 {
        return Ok(PhpValue::Bool(true));
    }
    if color_index >= 0 && color_index < gd_image.colorsTotal {
        // SAFETY: a live image and an allocated colour.
        unsafe { gd_sys::gdImageColorDeallocate(image_pointer, color_index) };
        return Ok(PhpValue::Bool(true));
    }
    Err(create_value_error(
        native_context,
        2,
        "color",
        &format!("must be between 0 and {}", gd_image.colorsTotal),
    ))
}

/// `imagecolorset()`.
pub(crate) fn run_imagecolorset(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let color_index = native_context.read_int_argument(1) as c_int;
    let red_value = native_context.read_int_argument(2);
    let green_value = native_context.read_int_argument(3);
    let blue_value = native_context.read_int_argument(4);
    let alpha_value = native_context.read_int_argument(5);
    check_color_part(native_context, red_value, gd_sys::gdRedMax, 3, "red")?;
    check_color_part(native_context, green_value, gd_sys::gdGreenMax, 4, "green")?;
    check_color_part(native_context, blue_value, gd_sys::gdBlueMax, 5, "blue")?;
    check_color_part(native_context, alpha_value, gd_sys::gdAlphaMax, 6, "alpha")?;
    let gd_image = borrow_image(image_pointer);
    if color_index >= 0 && color_index < gd_image.colorsTotal {
        let palette_index = color_index as usize;
        gd_image.red[palette_index] = red_value as c_int;
        gd_image.green[palette_index] = green_value as c_int;
        gd_image.blue[palette_index] = blue_value as c_int;
        gd_image.alpha[palette_index] = alpha_value as c_int;
        return Ok(PhpValue::Null);
    }
    Ok(PhpValue::Bool(false))
}

/// `gdImageRed()` and its siblings: the parts of a colour (a true colour
/// value, or a palette index).
fn split_color_parts(gd_image: &gd_sys::gdImage, color_index: c_int) -> [c_int; 4] {
    if gd_image.trueColor != 0 {
        return [
            (color_index & 0xFF0000) >> 16,
            (color_index & 0x00FF00) >> 8,
            color_index & 0x0000FF,
            (color_index & 0x7F000000) >> 24,
        ];
    }
    let palette_index = color_index as usize;
    [
        gd_image.red[palette_index],
        gd_image.green[palette_index],
        gd_image.blue[palette_index],
        gd_image.alpha[palette_index],
    ]
}

/// `imagecolorsforindex()`.
pub(crate) fn run_imagecolorsforindex(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let color_index = native_context.read_int_argument(1) as c_int;
    let gd_image = borrow_image(image_pointer);
    let is_valid = (color_index >= 0 && gd_image.trueColor != 0)
        || (gd_image.trueColor == 0 && color_index >= 0 && color_index < gd_image.colorsTotal);
    if !is_valid {
        return Err(create_value_error(
            native_context,
            2,
            "color",
            "is out of range",
        ));
    }
    let mut color_array = PhpArray::create_empty();
    for (part_name, part_value) in ["red", "green", "blue", "alpha"]
        .into_iter()
        .zip(split_color_parts(gd_image, color_index))
    {
        color_array.set_value(
            ArrayKey::String(PhpString::from(part_name)),
            PhpValue::Int(i64::from(part_value)),
        );
    }
    Ok(PhpValue::Array(color_array))
}

/// php-src's gamma formula for one colour part.
fn correct_gamma_part(part_value: c_int, gamma_power: f64) -> c_int {
    ((f64::from(part_value) / 255.0).powf(gamma_power) * 255.0 + 0.5) as c_int
}

/// `imagegammacorrect()`.
pub(crate) fn run_imagegammacorrect(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let input_gamma = native_context.read_float_argument(1);
    let output_gamma = native_context.read_float_argument(2);
    if input_gamma <= 0.0 {
        return Err(create_value_error(
            native_context,
            2,
            "input_gamma",
            "must be greater than 0",
        ));
    }
    if !input_gamma.is_finite() {
        return Err(create_value_error(
            native_context,
            2,
            "input_gamma",
            "must be finite",
        ));
    }
    if output_gamma <= 0.0 {
        return Err(create_value_error(
            native_context,
            3,
            "output_gamma",
            "must be greater than 0",
        ));
    }
    if !output_gamma.is_finite() {
        return Err(create_value_error(
            native_context,
            3,
            "output_gamma",
            "must be finite",
        ));
    }
    let gamma_power = input_gamma / output_gamma;
    run_gd_call(native_context, |_native_context| {
        let gd_image = borrow_image(image_pointer);
        if gd_image.trueColor != 0 {
            let (image_width, image_height) = (gd_image.sx, gd_image.sy);
            for pixel_y in 0..image_height {
                for pixel_x in 0..image_width {
                    // SAFETY: a live image; the pixel is inside it.
                    unsafe {
                        let pixel_color = gd_sys::gdImageGetPixel(image_pointer, pixel_x, pixel_y);
                        let new_color = (((pixel_color & 0x7F000000) >> 24) << 24)
                            + (correct_gamma_part((pixel_color & 0xFF0000) >> 16, gamma_power)
                                << 16)
                            + (correct_gamma_part((pixel_color & 0x00FF00) >> 8, gamma_power) << 8)
                            + correct_gamma_part(pixel_color & 0x0000FF, gamma_power);
                        gd_sys::gdImageSetPixel(image_pointer, pixel_x, pixel_y, new_color);
                    }
                }
            }
            return Ok(PhpValue::Bool(true));
        }
        for palette_index in 0..gd_image.colorsTotal.clamp(0, 256) as usize {
            gd_image.red[palette_index] =
                correct_gamma_part(gd_image.red[palette_index], gamma_power);
            gd_image.green[palette_index] =
                correct_gamma_part(gd_image.green[palette_index], gamma_power);
            gd_image.blue[palette_index] =
                correct_gamma_part(gd_image.blue[palette_index], gamma_power);
        }
        Ok(PhpValue::Bool(true))
    })
}

/// `imagesetpixel()`.
pub(crate) fn run_imagesetpixel(native_context: &mut dyn NativeContext) -> NativeResult {
    // SAFETY: a live image; libgd checks the coordinates.
    run_int_drawing::<3>(
        native_context,
        |image_pointer, [pixel_x, pixel_y, draw_color]| unsafe {
            gd_sys::gdImageSetPixel(image_pointer, pixel_x, pixel_y, draw_color);
        },
    )
}

/// `imageline()`: anti-aliased when `imageantialias()` is on.
pub(crate) fn run_imageline(native_context: &mut dyn NativeContext) -> NativeResult {
    run_int_drawing::<5>(
        native_context,
        |image_pointer, [first_x, first_y, second_x, second_y, mut draw_color]| {
            // SAFETY: a live image; libgd clips the drawing.
            unsafe {
                if (*image_pointer).AA != 0 {
                    gd_sys::gdImageSetAntiAliased(image_pointer, draw_color);
                    draw_color = gd_sys::gdAntiAliased;
                }
                gd_sys::gdImageLine(
                    image_pointer,
                    first_x,
                    first_y,
                    second_x,
                    second_y,
                    draw_color,
                );
            }
        },
    )
}

/// `imagedashedline()`.
pub(crate) fn run_imagedashedline(native_context: &mut dyn NativeContext) -> NativeResult {
    run_int_drawing::<5>(
        native_context,
        // SAFETY: a live image; libgd clips the drawing.
        |image_pointer, [first_x, first_y, second_x, second_y, draw_color]| unsafe {
            gd_sys::gdImageDashedLine(
                image_pointer,
                first_x,
                first_y,
                second_x,
                second_y,
                draw_color,
            );
        },
    )
}

/// `imagerectangle()`.
pub(crate) fn run_imagerectangle(native_context: &mut dyn NativeContext) -> NativeResult {
    run_int_drawing::<5>(
        native_context,
        // SAFETY: a live image; libgd clips the drawing.
        |image_pointer, [first_x, first_y, second_x, second_y, draw_color]| unsafe {
            gd_sys::gdImageRectangle(
                image_pointer,
                first_x,
                first_y,
                second_x,
                second_y,
                draw_color,
            );
        },
    )
}

/// `imagefilledrectangle()`.
pub(crate) fn run_imagefilledrectangle(native_context: &mut dyn NativeContext) -> NativeResult {
    run_int_drawing::<5>(
        native_context,
        // SAFETY: a live image; libgd clips the drawing.
        |image_pointer, [first_x, first_y, second_x, second_y, draw_color]| unsafe {
            gd_sys::gdImageFilledRectangle(
                image_pointer,
                first_x,
                first_y,
                second_x,
                second_y,
                draw_color,
            );
        },
    )
}

/// `imagefilltoborder()`.
pub(crate) fn run_imagefilltoborder(native_context: &mut dyn NativeContext) -> NativeResult {
    run_int_drawing::<4>(
        native_context,
        // SAFETY: a live image; libgd checks the coordinates.
        |image_pointer, [start_x, start_y, border_color, fill_color]| unsafe {
            gd_sys::gdImageFillToBorder(image_pointer, start_x, start_y, border_color, fill_color);
        },
    )
}

/// `imagefill()`.
pub(crate) fn run_imagefill(native_context: &mut dyn NativeContext) -> NativeResult {
    run_int_drawing::<3>(
        native_context,
        // SAFETY: a live image; libgd checks the coordinates.
        |image_pointer, [start_x, start_y, fill_color]| unsafe {
            gd_sys::gdImageFill(image_pointer, start_x, start_y, fill_color);
        },
    )
}

/// `imagecolorstotal()`.
pub(crate) fn run_imagecolorstotal(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    Ok(PhpValue::Int(i64::from(
        borrow_image(image_pointer).colorsTotal,
    )))
}

/// `imagecolortransparent()`.
pub(crate) fn run_imagecolortransparent(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    if let Some(transparent_color) = native_context.read_optional_int_argument(1) {
        // SAFETY: a live image; libgd checks the colour.
        unsafe { gd_sys::gdImageColorTransparent(image_pointer, transparent_color as c_int) };
    }
    Ok(PhpValue::Int(i64::from(
        borrow_image(image_pointer).transparent,
    )))
}

/// `imageinterlace()`.
pub(crate) fn run_imageinterlace(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    if let PhpValue::Bool(is_interlaced) = native_context.read_argument(1).resolve_reference() {
        // SAFETY: a live image.
        unsafe { gd_sys::gdImageInterlace(image_pointer, c_int::from(is_interlaced)) };
    }
    Ok(PhpValue::Bool(borrow_image(image_pointer).interlace != 0))
}

/// How `php_imagepolygon()` draws.
#[derive(Clone, Copy)]
enum PolygonKind {
    OpenOutline,
    ClosedOutline,
    FilledPolygon,
}

fn run_polygon(native_context: &mut dyn NativeContext, polygon_kind: PolygonKind) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let point_array = native_context.read_array_argument(1);
    let mut point_count_value = native_context.read_int_argument(2);
    let draw_color_value = match native_context.read_optional_int_argument(3) {
        Some(draw_color_value) => {
            native_context.report_diagnostic(
                DiagnosticLevel::Deprecated,
                format!(
                    "{}(): Using the $num_points parameter is deprecated",
                    native_context.get_function_name()
                ),
            );
            draw_color_value
        }
        None => {
            let draw_color_value = point_count_value;
            let element_count = point_array.get_length() as i64;
            if element_count % 2 != 0 {
                return Err(create_value_error(
                    native_context,
                    2,
                    "points",
                    "must have an even number of elements",
                ));
            }
            point_count_value = element_count / 2;
            draw_color_value
        }
    };
    let point_count = point_count_value as c_int;
    let mut draw_color = draw_color_value as c_int;
    let element_count = point_array.get_length() as c_int;
    if point_count < 3 {
        return Err(create_value_error(
            native_context,
            3,
            "num_points_or_color",
            "must be greater than or equal to 3",
        ));
    }
    if i64::from(element_count) < i64::from(point_count) * 2 {
        return Err(NativeError::create_value_error(format!(
            "Trying to use {point_count} points in array with only {} points",
            element_count / 2
        )));
    }
    let mut point_items = vec![gd_sys::gdPoint::default(); point_count as usize];
    for (point_index, gd_point) in point_items.iter_mut().enumerate() {
        let x_key = ArrayKey::Int(point_index as i64 * 2);
        let y_key = ArrayKey::Int(point_index as i64 * 2 + 1);
        if let Some(x_value) = point_array.get_value(&x_key) {
            gd_point.x = native_context.convert_to_int(x_value) as c_int;
        }
        if let Some(y_value) = point_array.get_value(&y_key) {
            gd_point.y = native_context.convert_to_int(y_value) as c_int;
        }
    }
    run_gd_call(native_context, |_native_context| {
        // SAFETY: a live image and `point_count` points.
        unsafe {
            if (*image_pointer).AA != 0 {
                gd_sys::gdImageSetAntiAliased(image_pointer, draw_color);
                draw_color = gd_sys::gdAntiAliased;
            }
            let point_pointer = point_items.as_mut_ptr();
            match polygon_kind {
                PolygonKind::OpenOutline => {
                    gd_sys::gdImageOpenPolygon(
                        image_pointer,
                        point_pointer,
                        point_count,
                        draw_color,
                    );
                }
                PolygonKind::ClosedOutline => {
                    gd_sys::gdImagePolygon(image_pointer, point_pointer, point_count, draw_color);
                }
                PolygonKind::FilledPolygon => {
                    gd_sys::gdImageFilledPolygon(
                        image_pointer,
                        point_pointer,
                        point_count,
                        draw_color,
                    );
                }
            }
        }
        Ok(PhpValue::Bool(true))
    })
}

/// `imagepolygon()`.
pub(crate) fn run_imagepolygon(native_context: &mut dyn NativeContext) -> NativeResult {
    run_polygon(native_context, PolygonKind::ClosedOutline)
}

/// `imageopenpolygon()`.
pub(crate) fn run_imageopenpolygon(native_context: &mut dyn NativeContext) -> NativeResult {
    run_polygon(native_context, PolygonKind::OpenOutline)
}

/// `imagefilledpolygon()`.
pub(crate) fn run_imagefilledpolygon(native_context: &mut dyn NativeContext) -> NativeResult {
    run_polygon(native_context, PolygonKind::FilledPolygon)
}

/// `imagesx()`.
pub(crate) fn run_imagesx(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    Ok(PhpValue::Int(i64::from(borrow_image(image_pointer).sx)))
}

/// `imagesy()`.
pub(crate) fn run_imagesy(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    Ok(PhpValue::Int(i64::from(borrow_image(image_pointer).sy)))
}

/// `imagesetclip()`.
pub(crate) fn run_imagesetclip(native_context: &mut dyn NativeContext) -> NativeResult {
    run_int_drawing::<4>(
        native_context,
        // SAFETY: a live image; libgd keeps the rectangle inside it.
        |image_pointer, [first_x, first_y, second_x, second_y]| unsafe {
            gd_sys::gdImageSetClip(image_pointer, first_x, first_y, second_x, second_y);
        },
    )
}

/// `imagegetclip()`.
pub(crate) fn run_imagegetclip(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let mut clip_items: [c_int; 4] = [0; 4];
    // SAFETY: a live image and four ints to fill.
    unsafe {
        let [first_x, first_y, second_x, second_y] = &mut clip_items;
        gd_sys::gdImageGetClip(image_pointer, first_x, first_y, second_x, second_y);
    }
    Ok(PhpValue::Array(PhpArray::create_list(
        clip_items
            .iter()
            .map(|clip_value| PhpValue::Int(i64::from(*clip_value)))
            .collect(),
    )))
}

/// `imageantialias()`: only true colour images draw anti-aliased.
pub(crate) fn run_imageantialias(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let is_antialiased = native_context.read_bool_argument(1);
    let gd_image = borrow_image(image_pointer);
    if gd_image.trueColor != 0 {
        gd_image.AA = c_int::from(is_antialiased);
    }
    Ok(PhpValue::Bool(true))
}

/// `imageresolution()`.
pub(crate) fn run_imageresolution(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let resolution_x = native_context.read_optional_int_argument(1);
    let resolution_y = native_context.read_optional_int_argument(2);
    let check_resolution = |native_context: &dyn NativeContext,
                            resolution_value: i64,
                            argument_number: usize,
                            parameter_name: &str| {
        if resolution_value < 0 || resolution_value > i64::from(u32::MAX) {
            return Err(create_value_error(
                native_context,
                argument_number,
                parameter_name,
                &format!("must be between 0 and {}", u32::MAX),
            ));
        }
        Ok(resolution_value as u32)
    };
    let new_resolution = match (resolution_x, resolution_y) {
        (Some(resolution_x), Some(resolution_y)) => Some((
            check_resolution(native_context, resolution_x, 2, "resolution_x")?,
            check_resolution(native_context, resolution_y, 3, "resolution_y")?,
        )),
        (Some(resolution_x), None) => {
            let resolution_x = check_resolution(native_context, resolution_x, 2, "resolution_x")?;
            Some((resolution_x, resolution_x))
        }
        (None, Some(resolution_y)) => {
            let resolution_y = check_resolution(native_context, resolution_y, 3, "resolution_y")?;
            Some((resolution_y, resolution_y))
        }
        (None, None) => None,
    };
    if let Some((resolution_x, resolution_y)) = new_resolution {
        // SAFETY: a live image.
        unsafe { gd_sys::gdImageSetResolution(image_pointer, resolution_x, resolution_y) };
        return Ok(PhpValue::Bool(true));
    }
    let gd_image = borrow_image(image_pointer);
    Ok(PhpValue::Array(PhpArray::create_list(vec![
        PhpValue::Int(i64::from(gd_image.res_x)),
        PhpValue::Int(i64::from(gd_image.res_y)),
    ])))
}
