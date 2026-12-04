//! Copying, resizing, rotating, cropping, filters and affine transforms
//! (php-src's `imagecopy*()`, `imagerotate()`, `imagefilter()` and its
//! `php_image_filter_*()` functions, `imageconvolution()`, `imagecrop()`,
//! `imagescale()`, `imageaffine*()` and the interpolation functions).

use std::ffi::{c_double, c_float, c_int, c_uint};

use nphp_ext_api::{
    ArrayKey, DiagnosticLevel, NativeContext, NativeContextShortcut, NativeError, NativeResult,
    PhpArray, PhpString, PhpValue,
};
use nphp_libgd_sys as gd_sys;

use crate::{
    create_image_value, create_type_error, create_value_error, read_image_argument, run_gd_call,
};

/// php-src's `ZEND_SIZE_T_INT_OVFL()` for a non-negative value.
fn is_above_int(long_value: i64) -> bool {
    long_value > i64::from(i32::MAX)
}

/// A new `GdImage` for an image libgd made, or false when it made none.
fn create_optional_image(
    native_context: &mut dyn NativeContext,
    image_pointer: gd_sys::gdImagePtr,
) -> NativeResult {
    if image_pointer.is_null() {
        return Ok(PhpValue::Bool(false));
    }
    create_image_value(native_context, image_pointer)
}

/// Reads the target and source images and the int arguments after them.
fn read_copy_arguments<const ARGUMENT_COUNT: usize>(
    native_context: &mut dyn NativeContext,
) -> Result<
    (
        gd_sys::gdImagePtr,
        gd_sys::gdImagePtr,
        [c_int; ARGUMENT_COUNT],
    ),
    NativeError,
> {
    let target_image = read_image_argument(native_context, 0)?;
    let source_image = read_image_argument(native_context, 1)?;
    let mut int_arguments = [0 as c_int; ARGUMENT_COUNT];
    for (argument_offset, int_argument) in int_arguments.iter_mut().enumerate() {
        *int_argument = native_context.read_int_argument(argument_offset + 2) as c_int;
    }
    Ok((target_image, source_image, int_arguments))
}

/// `imagecopyresampled()`.
pub(crate) fn run_imagecopyresampled(native_context: &mut dyn NativeContext) -> NativeResult {
    let (
        target_image,
        source_image,
        [
            target_x,
            target_y,
            source_x,
            source_y,
            target_width,
            target_height,
            source_width,
            source_height,
        ],
    ) = read_copy_arguments::<8>(native_context)?;
    run_gd_call(native_context, |_native_context| {
        // SAFETY: two live images; libgd clips the copy.
        unsafe {
            gd_sys::gdImageCopyResampled(
                target_image,
                source_image,
                target_x,
                target_y,
                source_x,
                source_y,
                target_width,
                target_height,
                source_width,
                source_height,
            );
        }
        Ok(PhpValue::Bool(true))
    })
}

/// `imagecopyresized()`.
pub(crate) fn run_imagecopyresized(native_context: &mut dyn NativeContext) -> NativeResult {
    let (
        target_image,
        source_image,
        [
            target_x,
            target_y,
            source_x,
            source_y,
            target_width,
            target_height,
            source_width,
            source_height,
        ],
    ) = read_copy_arguments::<8>(native_context)?;
    for (size_value, argument_number, parameter_name) in [
        (target_width, 7, "dst_width"),
        (target_height, 8, "dst_height"),
        (source_width, 9, "src_width"),
        (source_height, 10, "src_height"),
    ] {
        if size_value <= 0 {
            return Err(create_value_error(
                native_context,
                argument_number,
                parameter_name,
                "must be greater than 0",
            ));
        }
    }
    run_gd_call(native_context, |_native_context| {
        // SAFETY: two live images; libgd clips the copy.
        unsafe {
            gd_sys::gdImageCopyResized(
                target_image,
                source_image,
                target_x,
                target_y,
                source_x,
                source_y,
                target_width,
                target_height,
                source_width,
                source_height,
            );
        }
        Ok(PhpValue::Bool(true))
    })
}

/// `imagecopy()`.
pub(crate) fn run_imagecopy(native_context: &mut dyn NativeContext) -> NativeResult {
    let (
        target_image,
        source_image,
        [
            target_x,
            target_y,
            source_x,
            source_y,
            source_width,
            source_height,
        ],
    ) = read_copy_arguments::<6>(native_context)?;
    run_gd_call(native_context, |_native_context| {
        // SAFETY: two live images; libgd clips the copy.
        unsafe {
            gd_sys::gdImageCopy(
                target_image,
                source_image,
                target_x,
                target_y,
                source_x,
                source_y,
                source_width,
                source_height,
            );
        }
        Ok(PhpValue::Bool(true))
    })
}

fn run_copy_merge(native_context: &mut dyn NativeContext, is_gray: bool) -> NativeResult {
    let (
        target_image,
        source_image,
        [
            target_x,
            target_y,
            source_x,
            source_y,
            source_width,
            source_height,
            merge_percent,
        ],
    ) = read_copy_arguments::<7>(native_context)?;
    run_gd_call(native_context, |_native_context| {
        // SAFETY: two live images; libgd clips the copy.
        unsafe {
            let merge_function = if is_gray {
                gd_sys::gdImageCopyMergeGray
            } else {
                gd_sys::gdImageCopyMerge
            };
            merge_function(
                target_image,
                source_image,
                target_x,
                target_y,
                source_x,
                source_y,
                source_width,
                source_height,
                merge_percent,
            );
        }
        Ok(PhpValue::Bool(true))
    })
}

/// `imagecopymerge()`.
pub(crate) fn run_imagecopymerge(native_context: &mut dyn NativeContext) -> NativeResult {
    run_copy_merge(native_context, false)
}

/// `imagecopymergegray()`.
pub(crate) fn run_imagecopymergegray(native_context: &mut dyn NativeContext) -> NativeResult {
    run_copy_merge(native_context, true)
}

/// `imagerotate()`.
pub(crate) fn run_imagerotate(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_image = read_image_argument(native_context, 0)?;
    let rotate_degrees = native_context.read_float_argument(1);
    let background_color = native_context.read_int_argument(2) as c_int;
    let lowest_degrees = i32::MIN / 100;
    let highest_degrees = i32::MAX / 100;
    if rotate_degrees < f64::from(lowest_degrees) || rotate_degrees > f64::from(highest_degrees) {
        return Err(create_value_error(
            native_context,
            2,
            "angle",
            &format!("must be between {lowest_degrees} and {highest_degrees}"),
        ));
    }
    run_gd_call(native_context, |native_context| {
        // SAFETY: a live image.
        let rotated_image = unsafe {
            gd_sys::gdImageRotateInterpolated(
                source_image,
                rotate_degrees as c_float,
                background_color,
            )
        };
        create_optional_image(native_context, rotated_image)
    })
}

/// The extra arguments of `imagefilter()` (its variadic `$args`), as
/// argument numbers 3 and up.
struct FilterArguments {
    argument_items: Vec<PhpValue>,
}

impl FilterArguments {
    /// php-src's `zend_wrong_parameters_count_error()` when the call
    /// doesn't have `minimum_count` to `maximum_count` arguments in all.
    fn check_argument_count(
        &self,
        native_context: &dyn NativeContext,
        minimum_count: usize,
        maximum_count: usize,
    ) -> Result<(), NativeError> {
        let given_count = self.argument_items.len() + 2;
        if given_count >= minimum_count && given_count <= maximum_count {
            return Ok(());
        }
        let (count_word, expected_count) = if minimum_count == maximum_count {
            ("exactly", minimum_count)
        } else if given_count < minimum_count {
            ("at least", minimum_count)
        } else {
            ("at most", maximum_count)
        };
        Err(NativeError::create_throw(
            "ArgumentCountError",
            format!(
                "{}() expects {count_word} {expected_count} argument{}, {given_count} given",
                native_context.get_function_name(),
                if expected_count == 1 { "" } else { "s" }
            ),
        ))
    }

    /// The type name `zend_zval_value_name()` gives a value.
    fn describe_given_type(argument_value: &PhpValue) -> String {
        nphp_ext_api::php_stream::describe_value_name(argument_value)
    }

    /// Argument `argument_number` read as `Z_PARAM_LONG` reads it.
    fn read_int_item(
        &self,
        native_context: &mut dyn NativeContext,
        argument_number: usize,
    ) -> Result<i64, NativeError> {
        let argument_value = self.argument_items[argument_number - 3].resolve_reference();
        match &argument_value {
            PhpValue::Int(int_value) => Ok(*int_value),
            PhpValue::Bool(bool_value) => Ok(i64::from(*bool_value)),
            PhpValue::Float(float_value) if float_value.is_finite() => {
                if float_value.fract() != 0.0 {
                    native_context.report_diagnostic(
                        DiagnosticLevel::Deprecated,
                        format!(
                            "Implicit conversion from float {} to int loses precision",
                            float_value
                        ),
                    );
                }
                Ok(*float_value as i64)
            }
            PhpValue::Null => {
                native_context.report_diagnostic(
                    DiagnosticLevel::Deprecated,
                    format!(
                        "{}(): Passing null to parameter #{argument_number} of type int is deprecated",
                        native_context.get_function_name()
                    ),
                );
                Ok(0)
            }
            PhpValue::String(string_value)
                if nphp_ext_api::nphp_runtime::numeric_string::parse_numeric_string(
                    string_value.get_byte_slice(),
                    false,
                )
                .is_some() =>
            {
                Ok(native_context.convert_to_int(&argument_value))
            }
            other_value => Err(create_variadic_error(
                native_context,
                "TypeError",
                argument_number,
                &format!(
                    "must be of type int, {} given",
                    Self::describe_given_type(other_value)
                ),
            )),
        }
    }

    /// Argument `argument_number` read as `Z_PARAM_DOUBLE` reads it.
    fn read_float_item(
        &self,
        native_context: &mut dyn NativeContext,
        argument_number: usize,
    ) -> Result<f64, NativeError> {
        let argument_value = self.argument_items[argument_number - 3].resolve_reference();
        match &argument_value {
            PhpValue::Float(float_value) => Ok(*float_value),
            PhpValue::Int(int_value) => Ok(*int_value as f64),
            PhpValue::Bool(bool_value) => Ok(f64::from(u8::from(*bool_value))),
            PhpValue::Null => {
                native_context.report_diagnostic(
                    DiagnosticLevel::Deprecated,
                    format!(
                        "{}(): Passing null to parameter #{argument_number} of type float is deprecated",
                        native_context.get_function_name()
                    ),
                );
                Ok(0.0)
            }
            PhpValue::String(string_value)
                if nphp_ext_api::nphp_runtime::numeric_string::parse_numeric_string(
                    string_value.get_byte_slice(),
                    false,
                )
                .is_some() =>
            {
                Ok(native_context.convert_to_float(&argument_value))
            }
            other_value => Err(create_variadic_error(
                native_context,
                "TypeError",
                argument_number,
                &format!(
                    "must be of type float, {} given",
                    Self::describe_given_type(other_value)
                ),
            )),
        }
    }

    /// Argument `argument_number` read as `Z_PARAM_BOOL` reads it.
    fn read_bool_item(
        &self,
        native_context: &mut dyn NativeContext,
        argument_number: usize,
    ) -> Result<bool, NativeError> {
        let argument_value = self.argument_items[argument_number - 3].resolve_reference();
        match &argument_value {
            PhpValue::Bool(bool_value) => Ok(*bool_value),
            PhpValue::Int(_) | PhpValue::Float(_) | PhpValue::String(_) => {
                Ok(native_context.convert_to_bool(&argument_value))
            }
            PhpValue::Null => {
                native_context.report_diagnostic(
                    DiagnosticLevel::Deprecated,
                    format!(
                        "{}(): Passing null to parameter #{argument_number} of type bool is deprecated",
                        native_context.get_function_name()
                    ),
                );
                Ok(false)
            }
            other_value => Err(create_variadic_error(
                native_context,
                "TypeError",
                argument_number,
                &format!(
                    "must be of type bool, {} given",
                    Self::describe_given_type(other_value)
                ),
            )),
        }
    }

    /// Whether argument `argument_number` was passed.
    fn has_item(&self, argument_number: usize) -> bool {
        self.argument_items.len() > argument_number - 3
    }
}

/// An error about one of `imagefilter()`'s extra arguments: php-src
/// names a variadic argument by number only ("Argument #3 must ...").
fn create_variadic_error(
    native_context: &dyn NativeContext,
    class_name: &str,
    argument_number: usize,
    error_text: &str,
) -> NativeError {
    NativeError::create_throw(
        class_name,
        format!(
            "{}(): Argument #{argument_number} {error_text}",
            native_context.get_function_name()
        ),
    )
}

/// php-src's `IMAGE_FILTER_MAX_ARGS`.
const IMAGE_FILTER_MAX_ARGS: usize = 6;

/// `imagefilter()`.
pub(crate) fn run_imagefilter(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let filter_type = native_context.read_int_argument(1);
    let filter_arguments = FilterArguments {
        argument_items: native_context
            .read_array_argument(2)
            .iterate_entry_items()
            .map(|(_, argument_value)| argument_value.clone())
            .collect(),
    };
    if filter_arguments.argument_items.len() + 2 > IMAGE_FILTER_MAX_ARGS {
        return Err(NativeError::create_throw(
            "ArgumentCountError",
            format!(
                "Wrong parameter count for {}()",
                native_context.get_function_name()
            ),
        ));
    }
    if !(0..=12).contains(&filter_type) {
        return Err(create_value_error(
            native_context,
            2,
            "filter",
            "must be one of the IMG_FILTER_* filter constants",
        ));
    }
    // SAFETY (every filter below): a live image; libgd checks the values.
    let filter_result: c_int = match filter_type {
        0 => run_gd_filter(native_context, || unsafe {
            gd_sys::gdImageNegate(image_pointer)
        })?,
        1 => run_gd_filter(native_context, || unsafe {
            gd_sys::gdImageGrayScale(image_pointer)
        })?,
        2 => {
            filter_arguments.check_argument_count(native_context, 3, 3)?;
            let brightness_level = filter_arguments.read_int_item(native_context, 3)? as c_int;
            run_gd_filter(native_context, || unsafe {
                gd_sys::gdImageBrightness(image_pointer, brightness_level)
            })?
        }
        3 => {
            filter_arguments.check_argument_count(native_context, 3, 3)?;
            let contrast_level = filter_arguments.read_int_item(native_context, 3)? as c_int;
            run_gd_filter(native_context, || unsafe {
                gd_sys::gdImageContrast(image_pointer, c_double::from(contrast_level))
            })?
        }
        4 => {
            filter_arguments.check_argument_count(native_context, 5, 6)?;
            let red_value = filter_arguments.read_int_item(native_context, 3)? as c_int;
            let green_value = filter_arguments.read_int_item(native_context, 4)? as c_int;
            let blue_value = filter_arguments.read_int_item(native_context, 5)? as c_int;
            let alpha_value = if filter_arguments.has_item(6) {
                filter_arguments.read_int_item(native_context, 6)? as c_int
            } else {
                0
            };
            run_gd_filter(native_context, || unsafe {
                gd_sys::gdImageColor(
                    image_pointer,
                    red_value,
                    green_value,
                    blue_value,
                    alpha_value,
                )
            })?
        }
        5 => run_gd_filter(native_context, || unsafe {
            gd_sys::gdImageEdgeDetectQuick(image_pointer)
        })?,
        6 => run_gd_filter(native_context, || unsafe {
            gd_sys::gdImageEmboss(image_pointer)
        })?,
        7 => run_gd_filter(native_context, || unsafe {
            gd_sys::gdImageGaussianBlur(image_pointer)
        })?,
        8 => run_gd_filter(native_context, || unsafe {
            gd_sys::gdImageSelectiveBlur(image_pointer)
        })?,
        9 => run_gd_filter(native_context, || unsafe {
            gd_sys::gdImageMeanRemoval(image_pointer)
        })?,
        10 => {
            filter_arguments.check_argument_count(native_context, 3, 3)?;
            let smooth_weight = filter_arguments.read_float_item(native_context, 3)?;
            run_gd_filter(native_context, || unsafe {
                gd_sys::gdImageSmooth(image_pointer, smooth_weight as c_float)
            })?
        }
        11 => {
            filter_arguments.check_argument_count(native_context, 3, 4)?;
            let block_size = filter_arguments.read_int_item(native_context, 3)? as c_int;
            let is_advanced = if filter_arguments.has_item(4) {
                filter_arguments.read_bool_item(native_context, 4)?
            } else {
                false
            };
            let pixelate_result = run_gd_filter(native_context, || unsafe {
                gd_sys::gdImagePixelate(image_pointer, block_size, c_uint::from(is_advanced))
            })?;
            return Ok(PhpValue::Bool(pixelate_result != 0));
        }
        _ => return run_scatter_filter(native_context, image_pointer, &filter_arguments),
    };
    Ok(PhpValue::Bool(filter_result == 1))
}

fn run_gd_filter(
    native_context: &mut dyn NativeContext,
    gd_filter: impl FnOnce() -> c_int,
) -> Result<c_int, NativeError> {
    let filter_result = gd_filter();
    crate::report_gd_messages(native_context);
    Ok(filter_result)
}

/// php-src's `php_image_filter_scatter()`.
fn run_scatter_filter(
    native_context: &mut dyn NativeContext,
    image_pointer: gd_sys::gdImagePtr,
    filter_arguments: &FilterArguments,
) -> NativeResult {
    filter_arguments.check_argument_count(native_context, 4, 5)?;
    let scatter_sub = filter_arguments.read_int_item(native_context, 3)?;
    let scatter_plus = filter_arguments.read_int_item(native_context, 4)?;
    let mut color_items: Option<Vec<c_int>> = None;
    if filter_arguments.has_item(5) {
        match filter_arguments.argument_items[2].resolve_reference() {
            PhpValue::Array(color_array) => {
                let color_values: Vec<PhpValue> = color_array
                    .iterate_entry_items()
                    .map(|(_, color_value)| color_value.clone())
                    .collect();
                color_items = Some(
                    color_values
                        .iter()
                        .map(|color_value| native_context.convert_to_int(color_value) as c_int)
                        .collect(),
                );
            }
            other_value => {
                return Err(create_variadic_error(
                    native_context,
                    "TypeError",
                    5,
                    &format!(
                        "must be of type array, {} given",
                        FilterArguments::describe_given_type(&other_value)
                    ),
                ));
            }
        }
    }
    if scatter_sub < 0 || is_above_int(scatter_sub) {
        return Err(create_variadic_error(
            native_context,
            "ValueError",
            3,
            &format!("must be between 0 and {}", i32::MAX),
        ));
    }
    if scatter_plus < 0 || is_above_int(scatter_plus) {
        return Err(create_variadic_error(
            native_context,
            "ValueError",
            4,
            &format!("must be between 0 and {}", i32::MAX),
        ));
    }
    let scatter_result = match color_items {
        Some(mut color_items) if !color_items.is_empty() => run_gd_filter(native_context, || {
            // SAFETY: a live image and the colours.
            unsafe {
                gd_sys::gdImageScatterColor(
                    image_pointer,
                    scatter_sub as c_int,
                    scatter_plus as c_int,
                    color_items.as_mut_ptr(),
                    color_items.len() as c_uint,
                )
            }
        })?,
        _ => run_gd_filter(native_context, || {
            // SAFETY: a live image.
            unsafe {
                gd_sys::gdImageScatter(image_pointer, scatter_sub as c_int, scatter_plus as c_int)
            }
        })?,
    };
    Ok(PhpValue::Bool(scatter_result != 0))
}

/// `imageconvolution()`.
pub(crate) fn run_imageconvolution(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let matrix_array = native_context.read_array_argument(1);
    let matrix_divisor = native_context.read_float_argument(2);
    let matrix_offset = native_context.read_float_argument(3);
    if matrix_array.get_length() != 3 {
        return Err(create_value_error(
            native_context,
            2,
            "matrix",
            "must be a 3x3 array",
        ));
    }
    let mut filter_matrix: [[c_float; 3]; 3] = [[0.0; 3]; 3];
    for (row_index, matrix_row) in filter_matrix.iter_mut().enumerate() {
        let Some(PhpValue::Array(row_array)) = matrix_array
            .get_value(&ArrayKey::Int(row_index as i64))
            .map(PhpValue::resolve_reference)
        else {
            continue;
        };
        if row_array.get_length() != 3 {
            return Err(create_value_error(
                native_context,
                2,
                "matrix",
                &format!(
                    "must be a 3x3 array, matrix[{row_index}] only has {} elements",
                    row_array.get_length()
                ),
            ));
        }
        for (column_index, matrix_cell) in matrix_row.iter_mut().enumerate() {
            let Some(cell_value) = row_array.get_value(&ArrayKey::Int(column_index as i64)) else {
                return Err(create_value_error(
                    native_context,
                    2,
                    "matrix",
                    &format!(
                        "must be a 3x3 array, matrix[{row_index}][{column_index}] cannot be found (missing integer key)"
                    ),
                ));
            };
            let cell_value = cell_value.clone();
            *matrix_cell = native_context.convert_to_float(&cell_value) as c_float;
        }
    }
    if !matrix_divisor.is_finite() {
        return Err(create_value_error(
            native_context,
            3,
            "divisor",
            "must be finite",
        ));
    }
    let float_divisor = matrix_divisor as c_float;
    if float_divisor == 0.0 {
        return Err(create_value_error(
            native_context,
            3,
            "divisor",
            "must not be 0",
        ));
    }
    if !matrix_offset.is_finite() {
        return Err(create_value_error(
            native_context,
            4,
            "offset",
            "must be finite",
        ));
    }
    run_gd_call(native_context, |_native_context| {
        // SAFETY: a live image and a 3x3 matrix.
        let is_done = unsafe {
            gd_sys::gdImageConvolution(
                image_pointer,
                filter_matrix.as_mut_ptr(),
                float_divisor,
                matrix_offset as c_float,
            )
        } != 0;
        Ok(PhpValue::Bool(is_done))
    })
}

/// `imageflip()`.
pub(crate) fn run_imageflip(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let flip_mode = native_context.read_int_argument(1);
    // SAFETY (each arm): a live image.
    match flip_mode {
        2 => unsafe { gd_sys::gdImageFlipVertical(image_pointer) },
        1 => unsafe { gd_sys::gdImageFlipHorizontal(image_pointer) },
        3 => unsafe { gd_sys::gdImageFlipBoth(image_pointer) },
        _ => {
            return Err(create_value_error(
                native_context,
                2,
                "mode",
                "must be one of IMG_FLIP_VERTICAL, IMG_FLIP_HORIZONTAL, or IMG_FLIP_BOTH",
            ));
        }
    }
    Ok(PhpValue::Bool(true))
}

/// The `x`, `y`, `width` and `height` of a rectangle array (php-src's
/// `zend_hash_str_find()` and `zval_get_long()` of each).
fn read_rectangle_array(
    native_context: &mut dyn NativeContext,
    rectangle_array: &PhpArray,
    argument_number: usize,
    parameter_name: &str,
) -> Result<gd_sys::gdRect, NativeError> {
    let mut rectangle_items = [0 as c_int; 4];
    for (rectangle_item, (key_name, key_article)) in
        rectangle_items
            .iter_mut()
            .zip([("x", "an"), ("y", "a"), ("width", "a"), ("height", "a")])
    {
        let Some(item_value) = rectangle_array
            .get_value(&ArrayKey::String(PhpString::from(key_name)))
            .cloned()
        else {
            return Err(create_value_error(
                native_context,
                argument_number,
                parameter_name,
                &format!("must have {key_article} \"{key_name}\" key"),
            ));
        };
        *rectangle_item = native_context.convert_to_int(&item_value) as c_int;
    }
    Ok(gd_sys::gdRect {
        x: rectangle_items[0],
        y: rectangle_items[1],
        width: rectangle_items[2],
        height: rectangle_items[3],
    })
}

/// `imagecrop()`.
pub(crate) fn run_imagecrop(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let rectangle_array = native_context.read_array_argument(1);
    let mut crop_rectangle =
        read_rectangle_array(native_context, &rectangle_array, 2, "rectangle")?;
    let overflow_text =
        if crop_rectangle.width > 0 && crop_rectangle.x > i32::MAX - crop_rectangle.width {
            Some("overflow with \"x\" and \"width\" keys")
        } else if crop_rectangle.width < 0 && crop_rectangle.x < i32::MIN - crop_rectangle.width {
            Some("underflow with \"x\" and \"width\" keys")
        } else if crop_rectangle.height > 0 && crop_rectangle.y > i32::MAX - crop_rectangle.height {
            Some("overflow with \"y\" and \"height\" keys")
        } else if crop_rectangle.height < 0 && crop_rectangle.y < i32::MIN - crop_rectangle.height {
            Some("underflow with \"y\" and \"height\" keys")
        } else {
            None
        };
    if let Some(overflow_text) = overflow_text {
        return Err(create_value_error(
            native_context,
            2,
            "rectangle",
            overflow_text,
        ));
    }
    run_gd_call(native_context, |native_context| {
        // SAFETY: a live image; libgd checks the rectangle.
        let cropped_image = unsafe { gd_sys::gdImageCrop(image_pointer, &mut crop_rectangle) };
        create_optional_image(native_context, cropped_image)
    })
}

/// `imagecropauto()`.
pub(crate) fn run_imagecropauto(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let crop_mode = native_context.read_int_argument(1);
    let crop_threshold = native_context.read_float_argument(2);
    let crop_color = native_context.read_int_argument(3);
    let cropped_image = match crop_mode {
        gd_sys::GD_CROP_DEFAULT
        | gd_sys::GD_CROP_TRANSPARENT
        | gd_sys::GD_CROP_BLACK
        | gd_sys::GD_CROP_WHITE
        | gd_sys::GD_CROP_SIDES => {
            // SAFETY: a live image.
            unsafe { gd_sys::gdImageCropAuto(image_pointer, crop_mode as c_uint) }
        }
        gd_sys::GD_CROP_THRESHOLD => {
            // SAFETY: a live image.
            let gd_image = unsafe { &*image_pointer };
            if crop_color < 0
                || (gd_image.trueColor == 0 && crop_color >= i64::from(gd_image.colorsTotal))
            {
                return Err(create_value_error(
                    native_context,
                    4,
                    "color",
                    "must be greater than or equal to 0 when using the threshold mode",
                ));
            }
            // SAFETY: a live image.
            unsafe {
                gd_sys::gdImageCropThreshold(
                    image_pointer,
                    crop_color as c_uint,
                    crop_threshold as c_float,
                )
            }
        }
        _ => {
            return Err(create_value_error(
                native_context,
                2,
                "mode",
                "must be a valid mode",
            ));
        }
    };
    run_gd_call(native_context, |native_context| {
        create_optional_image(native_context, cropped_image)
    })
}

/// `imagescale()`.
pub(crate) fn run_imagescale(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let mut new_width = native_context.read_int_argument(1);
    let mut new_height = native_context.read_int_argument(2);
    let scale_method = native_context.read_int_argument(3);
    if scale_method < i64::from(gd_sys::GD_DEFAULT)
        || scale_method >= i64::from(gd_sys::GD_METHOD_COUNT)
    {
        return Err(create_value_error(
            native_context,
            4,
            "mode",
            "must be one of the GD_* constants",
        ));
    }
    if new_height < 0 && new_width < 0 {
        return Err(NativeError::create_value_error(
            "Argument #2 ($width) and argument #3 ($height) cannot be both negative",
        ));
    }
    // SAFETY: a live image.
    let (source_width, source_height) = unsafe {
        (
            i64::from((*image_pointer).sx),
            i64::from((*image_pointer).sy),
        )
    };
    if new_height < 0 || new_width < 0 {
        if source_width != 0 && new_height < 0 {
            if new_width > i64::MAX / source_height {
                return Err(create_value_error(
                    native_context,
                    2,
                    "width",
                    &format!("must be less than or equal to {}", i64::MAX / source_height),
                ));
            }
            new_height = new_width * source_height / source_width;
        }
        if source_height != 0 && new_width < 0 {
            if new_height > i64::MAX / source_width {
                return Err(create_value_error(
                    native_context,
                    3,
                    "height",
                    &format!("must be less than or equal to {}", i64::MAX / source_width),
                ));
            }
            new_width = new_height * source_width / source_height;
        }
    }
    if new_width <= 0 || is_above_int(new_width) {
        return Err(create_value_error(
            native_context,
            2,
            "width",
            &format!("must be between 1 and {}", i32::MAX),
        ));
    }
    if new_height <= 0 || is_above_int(new_height) {
        return Err(create_value_error(
            native_context,
            3,
            "height",
            &format!("must be between 1 and {}", i32::MAX),
        ));
    }
    run_gd_call(native_context, |native_context| {
        // SAFETY: a live image; the old method is set back.
        let scaled_image = unsafe {
            let old_method = (*image_pointer).interpolation_id;
            let mut scaled_image = std::ptr::null_mut();
            if gd_sys::gdImageSetInterpolationMethod(image_pointer, scale_method as c_int) != 0 {
                scaled_image =
                    gd_sys::gdImageScale(image_pointer, new_width as c_uint, new_height as c_uint);
            }
            gd_sys::gdImageSetInterpolationMethod(image_pointer, old_method);
            scaled_image
        };
        create_optional_image(native_context, scaled_image)
    })
}

/// Reads six matrix numbers from an array as php-src's affine functions
/// do: ints, floats and strings only.
fn read_matrix_array(
    native_context: &mut dyn NativeContext,
    matrix_array: &PhpArray,
    argument_number: usize,
    parameter_name: &str,
    type_argument_number: usize,
    type_parameter_name: &str,
    has_range_check: bool,
) -> Result<[c_double; 6], NativeError> {
    let mut matrix_items = [0.0 as c_double; 6];
    let element_count = matrix_array.get_length().min(6);
    for (element_index, matrix_item) in matrix_items.iter_mut().enumerate().take(element_count) {
        let Some(element_value) = matrix_array
            .get_value(&ArrayKey::Int(element_index as i64))
            .map(PhpValue::resolve_reference)
        else {
            continue;
        };
        match element_value {
            PhpValue::Int(_) | PhpValue::Float(_) | PhpValue::String(_) => {
                *matrix_item = native_context.convert_to_float(&element_value);
                if has_range_check
                    && (*matrix_item < f64::from(i32::MIN) || *matrix_item > f64::from(i32::MAX))
                {
                    return Err(create_value_error(
                        native_context,
                        argument_number,
                        parameter_name,
                        &format!(
                            "element {element_index} must be between {} and {}",
                            i32::MIN,
                            i32::MAX
                        ),
                    ));
                }
            }
            _ => {
                return Err(create_type_error(
                    native_context,
                    type_argument_number,
                    type_parameter_name,
                    &format!("contains invalid type for element {element_index}"),
                ));
            }
        }
    }
    Ok(matrix_items)
}

/// `imageaffine()`.
pub(crate) fn run_imageaffine(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let affine_array = native_context.read_array_argument(1);
    if affine_array.get_length() != 6 {
        return Err(create_value_error(
            native_context,
            2,
            "affine",
            "must have 6 elements",
        ));
    }
    // php-src names argument 3 for a wrong element type.
    let affine_matrix =
        read_matrix_array(native_context, &affine_array, 2, "affine", 3, "clip", true)?;
    let mut clip_rectangle = match native_context.read_argument(2).resolve_reference() {
        PhpValue::Array(clip_array) => Some(read_rectangle_array(
            native_context,
            &clip_array,
            3,
            "clip",
        )?),
        _ => None,
    };
    run_gd_call(native_context, |native_context| {
        let mut transformed_image: gd_sys::gdImagePtr = std::ptr::null_mut();
        let clip_pointer = clip_rectangle
            .as_mut()
            .map_or(std::ptr::null_mut(), |clip_rectangle| {
                clip_rectangle as *mut gd_sys::gdRect
            });
        // SAFETY: a live image, an optional rectangle and six numbers.
        let transform_result = unsafe {
            gd_sys::gdTransformAffineGetImage(
                &mut transformed_image,
                image_pointer,
                clip_pointer,
                affine_matrix.as_ptr(),
            )
        };
        // On failure libgd has already destroyed the image it made (and
        // may leave `transformed_image` pointing to it), as php-src
        // expects: nothing is freed here.
        if transform_result != gd_sys::GD_TRUE {
            return Ok(PhpValue::Bool(false));
        }
        create_optional_image(native_context, transformed_image)
    })
}

/// Six numbers as a PHP list of floats.
fn create_matrix_value(matrix_items: &[c_double; 6]) -> PhpValue {
    PhpValue::Array(PhpArray::create_list(
        matrix_items
            .iter()
            .map(|matrix_item| PhpValue::Float(*matrix_item))
            .collect(),
    ))
}

/// `imageaffinematrixget()`.
pub(crate) fn run_imageaffinematrixget(native_context: &mut dyn NativeContext) -> NativeResult {
    let matrix_type = native_context.read_int_argument(0);
    let matrix_options = native_context.read_argument(1).resolve_reference();
    let mut affine_matrix = [0.0 as c_double; 6];
    let matrix_result = match matrix_type {
        gd_sys::GD_AFFINE_TRANSLATE | gd_sys::GD_AFFINE_SCALE => {
            let PhpValue::Array(option_array) = &matrix_options else {
                return Err(create_type_error(
                    native_context,
                    2,
                    "options",
                    "must be of type array when using translate or scale",
                ));
            };
            let mut point_items = [0.0 as c_double; 2];
            for (point_item, (key_name, key_article)) in
                point_items.iter_mut().zip([("x", "an"), ("y", "a")])
            {
                let Some(item_value) = option_array
                    .get_value(&ArrayKey::String(PhpString::from(key_name)))
                    .cloned()
                else {
                    return Err(create_value_error(
                        native_context,
                        2,
                        "options",
                        &format!("must have {key_article} \"{key_name}\" key"),
                    ));
                };
                *point_item = native_context.convert_to_float(&item_value);
            }
            // SAFETY: six numbers to fill.
            unsafe {
                if matrix_type == gd_sys::GD_AFFINE_TRANSLATE {
                    gd_sys::gdAffineTranslate(
                        affine_matrix.as_mut_ptr(),
                        point_items[0],
                        point_items[1],
                    )
                } else {
                    gd_sys::gdAffineScale(
                        affine_matrix.as_mut_ptr(),
                        point_items[0],
                        point_items[1],
                    )
                }
            }
        }
        gd_sys::GD_AFFINE_ROTATE
        | gd_sys::GD_AFFINE_SHEAR_HORIZONTAL
        | gd_sys::GD_AFFINE_SHEAR_VERTICAL => {
            let matrix_angle = native_context.convert_to_float(&matrix_options);
            // SAFETY: six numbers to fill.
            unsafe {
                match matrix_type {
                    gd_sys::GD_AFFINE_SHEAR_HORIZONTAL => {
                        gd_sys::gdAffineShearHorizontal(affine_matrix.as_mut_ptr(), matrix_angle)
                    }
                    gd_sys::GD_AFFINE_SHEAR_VERTICAL => {
                        gd_sys::gdAffineShearVertical(affine_matrix.as_mut_ptr(), matrix_angle)
                    }
                    _ => gd_sys::gdAffineRotate(affine_matrix.as_mut_ptr(), matrix_angle),
                }
            }
        }
        _ => {
            return Err(create_value_error(
                native_context,
                1,
                "type",
                "must be a valid element type",
            ));
        }
    };
    if matrix_result == 0 {
        return Ok(PhpValue::Bool(false));
    }
    Ok(create_matrix_value(&affine_matrix))
}

/// `imageaffinematrixconcat()`.
pub(crate) fn run_imageaffinematrixconcat(native_context: &mut dyn NativeContext) -> NativeResult {
    let first_array = native_context.read_array_argument(0);
    let second_array = native_context.read_array_argument(1);
    if first_array.get_length() != 6 {
        return Err(create_value_error(
            native_context,
            1,
            "matrix1",
            "must have 6 elements",
        ));
    }
    if second_array.get_length() != 6 {
        return Err(create_value_error(
            native_context,
            2,
            "matrix2",
            "must have 6 elements",
        ));
    }
    let first_matrix = read_matrix_array(
        native_context,
        &first_array,
        1,
        "matrix1",
        1,
        "matrix1",
        false,
    )?;
    let second_matrix = read_matrix_array(
        native_context,
        &second_array,
        2,
        "matrix2",
        2,
        "matrix2",
        false,
    )?;
    let mut result_matrix = [0.0 as c_double; 6];
    // SAFETY: three arrays of six numbers.
    let concat_result = unsafe {
        gd_sys::gdAffineConcat(
            result_matrix.as_mut_ptr(),
            first_matrix.as_ptr(),
            second_matrix.as_ptr(),
        )
    };
    if concat_result != gd_sys::GD_TRUE {
        return Ok(PhpValue::Bool(false));
    }
    Ok(create_matrix_value(&result_matrix))
}

/// `imagegetinterpolation()`.
pub(crate) fn run_imagegetinterpolation(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    // SAFETY: a live image.
    let interpolation_method = unsafe { gd_sys::gdImageGetInterpolationMethod(image_pointer) };
    Ok(PhpValue::Int(i64::from(interpolation_method)))
}

/// `imagesetinterpolation()`: -1 is the default method (bilinear).
pub(crate) fn run_imagesetinterpolation(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_pointer = read_image_argument(native_context, 0)?;
    let mut interpolation_method = native_context.read_int_argument(1);
    if interpolation_method == -1 {
        interpolation_method = i64::from(gd_sys::GD_BILINEAR_FIXED);
    }
    run_gd_call(native_context, |_native_context| {
        // SAFETY: a live image; libgd checks the method.
        let is_set = unsafe {
            gd_sys::gdImageSetInterpolationMethod(image_pointer, interpolation_method as c_int)
        } != 0;
        Ok(PhpValue::Bool(is_set))
    })
}
