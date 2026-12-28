//! An extension only nphp's tests have, never a released nphp
//! (`crates/nphp/extensions.txt`): twins of functions of PHP, which nphp
//! doesn't have yet, with the same parameters and enough of the same
//! work. A test runs a script with PHP's own function in PHP, and with its
//! twin in nphp: the two print the same but for the name. So the rules of
//! arguments, for each kind of type and default value, are PHP's own.

#![no_std]
#![forbid(unsafe_code)]

use nphp_extension::{
    ArgumentValue, ArrayKey, CallStop, DefaultValue, Extension, FunctionBody, FunctionCall,
    FunctionDescription, FunctionResult, GivenValue, OwnedText, OwnedValue, ParameterDescription,
    StopKind, ValueType,
};

/// What nphp finds here.
pub struct ExtensionEntry;

type TwinCall<'call> = FunctionCall<'call, ()>;

const NUMBER_TYPE: ValueType = ValueType::INTEGER_TYPE.join_type(ValueType::FLOAT_TYPE);

impl Extension for ExtensionEntry {
    type RequestState = ();
    const EXTENSION_NAME: &'static str = "Test twins";
    const FUNCTION_ITEMS: &'static [FunctionDescription<()>] = &[
        // str_pad(string $string, int $length, string $pad_string = " ",
        // int $pad_type = STR_PAD_RIGHT): string
        describe_function(
            "twin_pad",
            &[
                describe_parameter(
                    "string",
                    ValueType::TEXT_TYPE,
                    DefaultValue::RequiredArgument,
                ),
                describe_parameter(
                    "length",
                    ValueType::INTEGER_TYPE,
                    DefaultValue::RequiredArgument,
                ),
                describe_parameter(
                    "pad_string",
                    ValueType::TEXT_TYPE,
                    DefaultValue::TextBytes(b" "),
                ),
                describe_parameter(
                    "pad_type",
                    ValueType::INTEGER_TYPE,
                    DefaultValue::IntegerNumber(1),
                ),
            ],
            ValueType::TEXT_TYPE,
            pad_text,
        ),
        // array_filter(array $array, ?callable $callback = null,
        // int $mode = 0): array
        FunctionDescription {
            calls_script: true,
            ..describe_function(
                "twin_filter",
                &[
                    describe_parameter(
                        "array",
                        ValueType::ARRAY_TYPE,
                        DefaultValue::RequiredArgument,
                    ),
                    describe_parameter(
                        "callback",
                        ValueType::CALLABLE_TYPE.allow_null(),
                        DefaultValue::NullValue,
                    ),
                    describe_parameter(
                        "mode",
                        ValueType::INTEGER_TYPE,
                        DefaultValue::IntegerNumber(0),
                    ),
                ],
                ValueType::ARRAY_TYPE,
                filter_items,
            )
        },
        // array_merge(array ...$arrays): array
        describe_function(
            "twin_merge",
            &[describe_parameter(
                "arrays",
                ValueType::ARRAY_TYPE,
                DefaultValue::RestValues,
            )],
            ValueType::ARRAY_TYPE,
            merge_arrays,
        ),
        // abs(int|float $num): int|float
        describe_function(
            "twin_abs",
            &[describe_parameter(
                "num",
                NUMBER_TYPE,
                DefaultValue::RequiredArgument,
            )],
            NUMBER_TYPE,
            find_absolute,
        ),
        // fdiv(float $num1, float $num2): float
        describe_function(
            "twin_fdiv",
            &[
                describe_parameter(
                    "num1",
                    ValueType::FLOAT_TYPE,
                    DefaultValue::RequiredArgument,
                ),
                describe_parameter(
                    "num2",
                    ValueType::FLOAT_TYPE,
                    DefaultValue::RequiredArgument,
                ),
            ],
            ValueType::FLOAT_TYPE,
            divide_floats,
        ),
        // implode(array|string $separator, ?array $array = null): string
        describe_function(
            "twin_implode",
            &[
                describe_parameter(
                    "separator",
                    ValueType::ARRAY_TYPE.join_type(ValueType::TEXT_TYPE),
                    DefaultValue::RequiredArgument,
                ),
                describe_parameter(
                    "array",
                    ValueType::ARRAY_TYPE.allow_null(),
                    DefaultValue::NullValue,
                ),
            ],
            ValueType::TEXT_TYPE,
            join_items,
        ),
        // is_scalar(mixed $value): bool
        describe_function(
            "twin_is_scalar",
            &[describe_parameter(
                "value",
                ValueType::MIXED_TYPE,
                DefaultValue::RequiredArgument,
            )],
            ValueType::BOOLEAN_TYPE,
            is_scalar_value,
        ),
        // clearstatcache(bool $clear_realpath_cache = false,
        // string $filename = ""): void
        describe_function(
            "twin_clear",
            &[
                describe_parameter(
                    "clear_realpath_cache",
                    ValueType::BOOLEAN_TYPE,
                    DefaultValue::BooleanValue(false),
                ),
                describe_parameter(
                    "filename",
                    ValueType::TEXT_TYPE,
                    DefaultValue::TextBytes(b""),
                ),
            ],
            ValueType::VOID_TYPE,
            clear_nothing,
        ),
        // array_keys(array $array, mixed $filter_value = UNKNOWN,
        // bool $strict = false): array
        describe_function(
            "twin_keys",
            &[
                describe_parameter(
                    "array",
                    ValueType::ARRAY_TYPE,
                    DefaultValue::RequiredArgument,
                ),
                describe_parameter(
                    "filter_value",
                    ValueType::MIXED_TYPE,
                    DefaultValue::UnknownDefault,
                ),
                describe_parameter(
                    "strict",
                    ValueType::BOOLEAN_TYPE,
                    DefaultValue::BooleanValue(false),
                ),
            ],
            ValueType::ARRAY_TYPE,
            list_keys,
        ),
        // array_walk's kind of call: array_map(?callable $callback,
        // array $array, array ...$arrays): array, for four arrays at most.
        FunctionDescription {
            calls_script: true,
            ..describe_function(
                "twin_map",
                &[
                    describe_parameter(
                        "callback",
                        ValueType::CALLABLE_TYPE.allow_null(),
                        DefaultValue::RequiredArgument,
                    ),
                    describe_parameter(
                        "array",
                        ValueType::ARRAY_TYPE,
                        DefaultValue::RequiredArgument,
                    ),
                    describe_parameter("arrays", ValueType::ARRAY_TYPE, DefaultValue::RestValues),
                ],
                ValueType::ARRAY_TYPE,
                map_items,
            )
        },
    ];
}

const fn describe_parameter(
    parameter_name: &'static str,
    parameter_type: ValueType,
    default_value: DefaultValue,
) -> ParameterDescription {
    ParameterDescription {
        parameter_name,
        parameter_type,
        default_value,
    }
}

const fn describe_function(
    function_name: &'static str,
    parameter_items: &'static [ParameterDescription],
    returned_type: ValueType,
    function_body: FunctionBody<()>,
) -> FunctionDescription<()> {
    FunctionDescription {
        function_name,
        parameter_items,
        returned_type,
        calls_script: false,
        function_body,
    }
}

fn pad_text(mut function_call: TwinCall<'_>) -> FunctionResult {
    let text_bytes = function_call.read_text(0);
    let whole_length = function_call.read_integer(1);
    let pad_bytes = function_call.read_text(2);
    let pad_type = function_call.read_integer(3);
    if whole_length <= text_bytes.len() as i64 {
        return Ok(function_call.share_argument(0));
    }
    if pad_bytes.is_empty() {
        return Err(function_call.refuse_argument(
            StopKind::ValueError,
            2,
            format_args!("must not be empty"),
        ));
    }
    let whole_length = whole_length as usize;
    let pad_count = whole_length - text_bytes.len();
    let left_count = match pad_type {
        0 => pad_count,
        1 => 0,
        2 => pad_count / 2,
        _ => {
            return Err(function_call.refuse_argument(
                StopKind::ValueError,
                3,
                format_args!("must be STR_PAD_LEFT, STR_PAD_RIGHT, or STR_PAD_BOTH"),
            ));
        }
    };
    let padded_text = function_call.create_filled_text(whole_length, |new_bytes| {
        let (left_bytes, rest_bytes) = new_bytes.split_at_mut(left_count);
        let (middle_bytes, right_bytes) = rest_bytes.split_at_mut(text_bytes.len());
        middle_bytes.copy_from_slice(text_bytes);
        for side_bytes in [left_bytes, right_bytes] {
            for (side_byte, pad_byte) in side_bytes.iter_mut().zip(pad_bytes.iter().cycle()) {
                *side_byte = *pad_byte;
            }
        }
        whole_length
    })?;
    Ok(padded_text.into())
}

/// Whether PHP takes a value for `true`.
fn is_true_value(argument_value: ArgumentValue<'_>) -> bool {
    match argument_value {
        ArgumentValue::NullValue => false,
        ArgumentValue::BooleanValue(boolean_value) => boolean_value,
        ArgumentValue::IntegerNumber(integer_value) => integer_value != 0,
        ArgumentValue::FloatNumber(float_value) => float_value != 0.0,
        ArgumentValue::TextBytes(text_bytes) => !matches!(text_bytes, b"" | b"0"),
        ArgumentValue::ArrayItems(array_reader) => array_reader.count_items() > 0,
        ArgumentValue::ClosureItem => true,
    }
}

/// A key as a value of the script.
fn create_key(
    function_call: &mut TwinCall<'_>,
    array_key: ArrayKey<'_>,
) -> Result<GivenValue, CallStop> {
    Ok(match array_key {
        ArrayKey::WholeNumber(whole_number) => whole_number.into(),
        ArrayKey::TextBytes(key_bytes) => function_call.create_text(key_bytes)?.into(),
    })
}

/// An element's value, for an array or a function of the script.
fn copy_value(
    function_call: &mut TwinCall<'_>,
    item_value: ArgumentValue<'_>,
) -> Result<GivenValue, CallStop> {
    Ok(match item_value {
        ArgumentValue::NullValue => GivenValue::NullValue,
        ArgumentValue::BooleanValue(boolean_value) => boolean_value.into(),
        ArgumentValue::IntegerNumber(integer_value) => integer_value.into(),
        ArgumentValue::FloatNumber(float_value) => float_value.into(),
        ArgumentValue::TextBytes(text_bytes) => function_call.create_text(text_bytes)?.into(),
        ArgumentValue::ArrayItems(array_reader) => {
            let mut new_array = function_call.create_array(array_reader.count_items())?;
            for (array_key, inner_value) in array_reader.walk_items() {
                let inner_value = copy_value(function_call, inner_value)?;
                function_call.set_item(&mut new_array, array_key, inner_value)?;
            }
            new_array.into()
        }
        // Only the engine can count a closure's uses.
        ArgumentValue::ClosureItem => GivenValue::NullValue,
    })
}

fn filter_items(mut function_call: TwinCall<'_>) -> FunctionResult {
    let array_reader = function_call.read_array(0);
    let has_callback = !matches!(function_call.read_argument(1), ArgumentValue::NullValue);
    let filter_mode = function_call.read_integer(2);
    let mut kept_items = function_call.create_array(0)?;
    for (array_key, item_value) in array_reader.walk_items() {
        let is_kept = if has_callback {
            let given_answer = match filter_mode {
                // ARRAY_FILTER_USE_KEY
                2 => {
                    let key_value = create_key(&mut function_call, array_key)?;
                    function_call.call_function(1, [key_value])?
                }
                // ARRAY_FILTER_USE_BOTH
                1 => {
                    let call_values = [
                        copy_value(&mut function_call, item_value)?,
                        create_key(&mut function_call, array_key)?,
                    ];
                    function_call.call_function(1, call_values)?
                }
                _ => {
                    let call_value = copy_value(&mut function_call, item_value)?;
                    function_call.call_function(1, [call_value])?
                }
            };
            is_true_value(given_answer.view_value())
        } else {
            is_true_value(item_value)
        };
        if is_kept {
            let kept_value = copy_value(&mut function_call, item_value)?;
            function_call.set_item(&mut kept_items, array_key, kept_value)?;
        }
    }
    Ok(kept_items.into())
}

fn merge_arrays(mut function_call: TwinCall<'_>) -> FunctionResult {
    let mut merged_items = function_call.create_array(0)?;
    for rest_index in 0..function_call.count_rest() {
        let ArgumentValue::ArrayItems(array_reader) = function_call.read_rest(rest_index) else {
            continue;
        };
        for (array_key, item_value) in array_reader.walk_items() {
            let item_value = copy_value(&mut function_call, item_value)?;
            match array_key {
                ArrayKey::WholeNumber(_) => {
                    function_call.append_item(&mut merged_items, item_value)?;
                }
                ArrayKey::TextBytes(_) => {
                    function_call.set_item(&mut merged_items, array_key, item_value)?;
                }
            }
        }
    }
    Ok(merged_items.into())
}

fn find_absolute(function_call: TwinCall<'_>) -> FunctionResult {
    Ok(match function_call.read_argument(0) {
        ArgumentValue::IntegerNumber(i64::MIN) => (-(i64::MIN as f64)).into(),
        ArgumentValue::IntegerNumber(integer_value) => integer_value.abs().into(),
        ArgumentValue::FloatNumber(float_value) => {
            f64::from_bits(float_value.to_bits() & !(1 << 63)).into()
        }
        _ => GivenValue::NullValue,
    })
}

fn divide_floats(function_call: TwinCall<'_>) -> FunctionResult {
    Ok((function_call.read_float(0) / function_call.read_float(1)).into())
}

fn join_items(mut function_call: TwinCall<'_>) -> FunctionResult {
    let (separator_bytes, array_reader) = match (
        function_call.read_argument(0),
        function_call.read_argument(1),
    ) {
        (ArgumentValue::TextBytes(separator_bytes), ArgumentValue::ArrayItems(array_reader)) => {
            (separator_bytes, array_reader)
        }
        (ArgumentValue::ArrayItems(array_reader), ArgumentValue::NullValue) => {
            (&b""[..], array_reader)
        }
        (ArgumentValue::TextBytes(_), _) => {
            return Err(function_call.throw_error(
                StopKind::TypeError,
                format_args!(
                    "twin_implode(): If argument #1 ($separator) is of type string, \
                         argument #2 ($array) must be of type array, null given"
                ),
            ));
        }
        _ => {
            return Err(function_call.throw_error(
                StopKind::TypeError,
                format_args!(
                    "twin_implode(): Argument #1 ($separator) must be of type string, array given"
                ),
            ));
        }
    };
    let mut joined_text: OwnedText = function_call.create_text(b"")?;
    let mut is_first = true;
    for (_, item_value) in array_reader.walk_items() {
        if !is_first {
            function_call.append_text(&mut joined_text, separator_bytes)?;
        }
        is_first = false;
        match item_value {
            ArgumentValue::TextBytes(text_bytes) => {
                function_call.append_text(&mut joined_text, text_bytes)?;
            }
            ArgumentValue::BooleanValue(true) => {
                function_call.append_text(&mut joined_text, b"1")?;
            }
            ArgumentValue::IntegerNumber(integer_value) => {
                append_integer(&mut function_call, &mut joined_text, integer_value)?;
            }
            _ => {}
        }
    }
    Ok(joined_text.into())
}

fn append_integer(
    function_call: &mut TwinCall<'_>,
    joined_text: &mut OwnedText,
    integer_value: i64,
) -> Result<(), CallStop> {
    let mut digit_bytes = [0; 20];
    let mut first_digit = digit_bytes.len();
    let mut left_number = integer_value.unsigned_abs();
    loop {
        first_digit -= 1;
        digit_bytes[first_digit] = b'0' + (left_number % 10) as u8;
        left_number /= 10;
        if left_number == 0 {
            break;
        }
    }
    if integer_value < 0 {
        first_digit -= 1;
        digit_bytes[first_digit] = b'-';
    }
    function_call.append_text(joined_text, &digit_bytes[first_digit..])
}

fn is_scalar_value(function_call: TwinCall<'_>) -> FunctionResult {
    Ok((!matches!(
        function_call.read_argument(0),
        ArgumentValue::NullValue | ArgumentValue::ArrayItems(_)
    ))
    .into())
}

fn clear_nothing(_function_call: TwinCall<'_>) -> FunctionResult {
    Ok(GivenValue::NullValue)
}

fn list_keys(mut function_call: TwinCall<'_>) -> FunctionResult {
    let array_reader = function_call.read_array(0);
    let mut key_list = function_call.create_array(array_reader.count_items())?;
    for (array_key, _) in array_reader.walk_items() {
        let key_value = create_key(&mut function_call, array_key)?;
        function_call.append_item(&mut key_list, key_value)?;
    }
    Ok(key_list.into())
}

/// The most arrays `twin_map` takes.
const MOST_ARRAYS: usize = 4;

fn map_items(mut function_call: TwinCall<'_>) -> FunctionResult {
    let has_callback = !matches!(function_call.read_argument(0), ArgumentValue::NullValue);
    let rest_count = function_call.count_rest();
    if rest_count > 0 {
        return join_arrays(
            &mut function_call,
            has_callback,
            rest_count.min(MOST_ARRAYS - 1),
        );
    }
    if !has_callback {
        return Ok(function_call.share_argument(1));
    }
    let array_reader = function_call.read_array(1);
    let mut mapped_items = function_call.create_array(array_reader.count_items())?;
    for (array_key, item_value) in array_reader.walk_items() {
        let call_value = copy_value(&mut function_call, item_value)?;
        let given_value = function_call.call_function(0, [call_value])?;
        function_call.set_item(&mut mapped_items, array_key, given_value)?;
    }
    Ok(mapped_items.into())
}

/// The function's answers for the first elements of all the arrays, then
/// for the second ones ...: `null` for the elements an array hasn't.
fn join_arrays(
    function_call: &mut TwinCall<'_>,
    has_callback: bool,
    rest_count: usize,
) -> FunctionResult {
    let first_array = function_call.read_array(1);
    let mut item_walks: [_; MOST_ARRAYS] = core::array::from_fn(|array_index| {
        if array_index == 0 {
            return Some(first_array.walk_items());
        }
        if array_index > rest_count {
            return None;
        }
        match function_call.read_rest(array_index - 1) {
            ArgumentValue::ArrayItems(array_reader) => Some(array_reader.walk_items()),
            _ => None,
        }
    });
    let mut joined_items = function_call.create_array(0)?;
    loop {
        let next_items: [_; MOST_ARRAYS] = core::array::from_fn(|array_index| {
            item_walks[array_index]
                .as_mut()
                .and_then(|item_walk| item_walk.next())
        });
        if next_items.iter().all(|next_item| next_item.is_none()) {
            return Ok(joined_items.into());
        }
        let mut joined_values = [const { GivenValue::NullValue }; MOST_ARRAYS];
        for (joined_value, next_item) in joined_values.iter_mut().zip(next_items) {
            if let Some((_, item_value)) = next_item {
                *joined_value = copy_value(function_call, item_value)?;
            }
        }
        let given_value: GivenValue = if has_callback {
            call_with_some(function_call, joined_values, rest_count + 1)?.into()
        } else {
            let mut value_list = function_call.create_array(rest_count + 1)?;
            for joined_value in joined_values.into_iter().take(rest_count + 1) {
                function_call.append_item(&mut value_list, joined_value)?;
            }
            value_list.into()
        };
        function_call.append_item(&mut joined_items, given_value)?;
    }
}

/// Calls the function with the first `value_count` of these values.
fn call_with_some(
    function_call: &mut TwinCall<'_>,
    [first_value, second_value, third_value, fourth_value]: [GivenValue; MOST_ARRAYS],
    value_count: usize,
) -> Result<OwnedValue, CallStop> {
    match value_count {
        2 => function_call.call_function(0, [first_value, second_value]),
        3 => function_call.call_function(0, [first_value, second_value, third_value]),
        _ => function_call.call_function(0, [first_value, second_value, third_value, fourth_value]),
    }
}
