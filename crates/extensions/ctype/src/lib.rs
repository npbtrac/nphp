//! PHP's `ctype` (epic 34, story 3): whether every byte of a string is of
//! one kind, as in the C locale. An empty string is of none.

#![no_std]
#![forbid(unsafe_code)]

use nphp_extension::{
    ArgumentValue, DefaultValue, Extension, FunctionBody, FunctionCall, FunctionDescription,
    FunctionResult, MessageLevel, ParameterDescription, ValueType,
};

/// What nphp finds here: always this name.
pub struct ExtensionEntry;

impl Extension for ExtensionEntry {
    type RequestState = ();
    const EXTENSION_NAME: &'static str = "ctype";
    const FUNCTION_ITEMS: &'static [FunctionDescription<()>] = &[
        describe_function("ctype_alnum", check_alphanumeric),
        describe_function("ctype_alpha", check_letters),
        describe_function("ctype_cntrl", check_controls),
        describe_function("ctype_digit", check_digits),
        describe_function("ctype_lower", check_lowercase),
        describe_function("ctype_graph", check_visible),
        describe_function("ctype_print", check_printable),
        describe_function("ctype_punct", check_punctuation),
        describe_function("ctype_space", check_spaces),
        describe_function("ctype_upper", check_uppercase),
        describe_function("ctype_xdigit", check_hexadecimal),
    ];
}

const fn describe_function(
    function_name: &'static str,
    function_body: FunctionBody<()>,
) -> FunctionDescription<()> {
    FunctionDescription {
        function_name,
        parameter_items: &[ParameterDescription {
            parameter_name: "text",
            parameter_type: ValueType::MIXED_TYPE,
            default_value: DefaultValue::RequiredArgument,
        }],
        returned_type: ValueType::BOOLEAN_TYPE,
        calls_script: false,
        function_body,
    }
}

/// The longest string [`check_wide_kind`] looks at in fixed steps.
const SHORT_LENGTH: usize = 8;

type TypeCall<'call> = FunctionCall<'call, ()>;

/// What a function says of a whole number that isn't the code of a
/// character (-128 to 255): PHP takes it as its text, but doesn't look at
/// the text.
#[derive(Clone, Copy)]
struct OtherNumbers {
    /// Of one above 255: it has digits only.
    says_above: bool,
    /// Of one below -128: it has a minus and digits.
    says_below: bool,
}

/// For a kind without digits.
const NO_NUMBER: OtherNumbers = OtherNumbers {
    says_above: false,
    says_below: false,
};
/// For a kind with digits and no minus.
const NUMBER_ABOVE: OtherNumbers = OtherNumbers {
    says_above: true,
    says_below: false,
};
/// For a kind with both.
const ANY_NUMBER: OtherNumbers = OtherNumbers {
    says_above: true,
    says_below: true,
};

fn check_alphanumeric(function_call: TypeCall<'_>) -> FunctionResult {
    check_wide_kind(function_call, NUMBER_ABOVE, |text_byte| {
        text_byte.is_ascii_alphabetic() | text_byte.is_ascii_digit()
    })
}

fn check_letters(function_call: TypeCall<'_>) -> FunctionResult {
    check_wide_kind(function_call, NO_NUMBER, |text_byte| {
        text_byte.is_ascii_alphabetic()
    })
}

fn check_controls(function_call: TypeCall<'_>) -> FunctionResult {
    check_argument(function_call, NO_NUMBER, |text_byte| {
        text_byte.is_ascii_control()
    })
}

fn check_digits(function_call: TypeCall<'_>) -> FunctionResult {
    check_argument(function_call, NUMBER_ABOVE, |text_byte| {
        text_byte.is_ascii_digit()
    })
}

fn check_lowercase(function_call: TypeCall<'_>) -> FunctionResult {
    check_argument(function_call, NO_NUMBER, |text_byte| {
        text_byte.is_ascii_lowercase()
    })
}

fn check_visible(function_call: TypeCall<'_>) -> FunctionResult {
    check_wide_kind(function_call, ANY_NUMBER, |text_byte| {
        text_byte.is_ascii_graphic()
    })
}

fn check_printable(function_call: TypeCall<'_>) -> FunctionResult {
    check_wide_kind(function_call, ANY_NUMBER, |text_byte| {
        matches!(text_byte, b' '..=b'~')
    })
}

fn check_punctuation(function_call: TypeCall<'_>) -> FunctionResult {
    check_argument(function_call, NO_NUMBER, |text_byte| {
        text_byte.is_ascii_punctuation()
    })
}

/// Rust's own has no vertical tab (11).
fn check_spaces(function_call: TypeCall<'_>) -> FunctionResult {
    check_argument(function_call, NO_NUMBER, |text_byte| {
        matches!(text_byte, b'\t'..=b'\r' | b' ')
    })
}

fn check_uppercase(function_call: TypeCall<'_>) -> FunctionResult {
    check_argument(function_call, NO_NUMBER, |text_byte| {
        text_byte.is_ascii_uppercase()
    })
}

fn check_hexadecimal(function_call: TypeCall<'_>) -> FunctionResult {
    check_argument(function_call, NUMBER_ABOVE, |text_byte| {
        // Lower case only once the bit of the case is set.
        text_byte.is_ascii_digit() | matches!(text_byte | 0x20, b'a'..=b'f')
    })
}

/// [`check_argument`] for a kind most text is of: where such a string
/// fails or ends is the hardest to foresee. A short one is looked at in a
/// fixed number of steps, its last byte over again at the end, with no
/// jump that depends on it.
#[inline(always)]
fn check_wide_kind(
    function_call: TypeCall<'_>,
    other_numbers: OtherNumbers,
    is_kind: impl Fn(u8) -> bool,
) -> FunctionResult {
    if let ArgumentValue::TextBytes(text_bytes) = function_call.read_argument(0)
        && let Some(last_index) = text_bytes.len().checked_sub(1)
        && last_index < SHORT_LENGTH
    {
        let is_right = (0..SHORT_LENGTH).fold(true, |is_right, byte_index| {
            is_right & is_kind(text_bytes[byte_index.min(last_index)])
        });
        return Ok(is_right.into());
    }
    check_argument(function_call, other_numbers, is_kind)
}

/// Whether the value has bytes, all of the kind. `is_kind` joins what it
/// asks with `|` and `&`: a byte of a string is hard to foresee, so that
/// one jump for each is better than one for each question.
#[inline(always)]
fn check_argument(
    function_call: TypeCall<'_>,
    other_numbers: OtherNumbers,
    is_kind: impl Fn(u8) -> bool,
) -> FunctionResult {
    let ArgumentValue::TextBytes(text_bytes) = function_call.read_argument(0) else {
        return check_other(function_call, other_numbers, &is_kind);
    };
    for &text_byte in text_bytes {
        if !is_kind(text_byte) {
            return Ok(false.into());
        }
    }
    Ok((!text_bytes.is_empty()).into())
}

/// A value that isn't a string: PHP warns, and takes a whole number from
/// -128 to 255 as the code of a character. The others are of no kind.
#[cold]
#[inline(never)]
fn check_other(
    mut function_call: TypeCall<'_>,
    other_numbers: OtherNumbers,
    is_kind: &dyn Fn(u8) -> bool,
) -> FunctionResult {
    let (type_name, is_right) = match function_call.read_argument(0) {
        ArgumentValue::NullValue => ("null", false),
        ArgumentValue::BooleanValue(_) => ("bool", false),
        ArgumentValue::FloatNumber(_) => ("float", false),
        ArgumentValue::TextBytes(_) => ("string", false),
        ArgumentValue::ArrayItems(_) => ("array", false),
        ArgumentValue::ClosureItem => ("Closure", false),
        ArgumentValue::IntegerNumber(character_code) => (
            "int",
            match character_code {
                // The byte of a negative one is that of 256 more.
                -128..=255 => is_kind(character_code as u8),
                256.. => other_numbers.says_above,
                _ => other_numbers.says_below,
            },
        ),
    };
    function_call.give_message(
        MessageLevel::DeprecatedMessage,
        format_args!("Argument of type {type_name} will be interpreted as string in the future"),
    );
    Ok(is_right.into())
}
