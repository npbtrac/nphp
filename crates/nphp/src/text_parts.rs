//! PHP's functions that measure, compare, search and cut a string (epic
//! 20, story 3), written once for both modes: interpreter mode calls them
//! from `script_interpreter.rs`, compiled programs carry them in the
//! runtime's piece for functions on strings (`runtime/texts_runtime.rs`).
//!
//! [`PART_FUNCTION_ITEMS`] says what each takes. [`convert_arguments`]
//! makes a call's values those, with PHP's warnings and errors, and
//! [`run_part`] does the call; `quick_texts.rs` gives it the values
//! themselves when they are right already. Only `strtok` keeps something
//! between calls ([`TokenState`]).

use crate::array_blocks::{ArrayKey, ArrayValue, ArrayView};
use crate::array_items::{
    ItemValue, KeyBlock, TokenState, create_text_key, put_token_state, take_token_state,
};
use crate::own_arguments::{ArgumentReader, OwnFunction};
use crate::php_messages::{NoticeList, TextNotice, ValueNotice};
use crate::text_changes::{run_change, run_short_change};
use crate::text_maker::{TextMaker, TextPlace, fail_text};
use crate::text_searches::*;
use crate::value_rules::*;
use core::mem::MaybeUninit;

/// How many values one of these functions takes at most.
pub(crate) const MOST_PARTS: usize = 5;

/// What a parameter takes.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum PartKind {
    PlainText,
    /// `null` is as if it weren't given.
    MaybeText,
    WholeNumber,
    MaybeNumber,
    TrueFalse,
    TextList,
    NumberList,
    MaybeNumberList,
    PlainList,
    MaybeList,
    MaybeTextList,
    /// A string where PHP says that `null` for `array|string` is deprecated,
    /// or for `?string`.
    TextOfList,
    TextOfMaybe,
    /// The only value of `implode`.
    JoinedList,
}

/// One of the functions.
pub(crate) struct PartFunction {
    pub(crate) own_function: OwnFunction,
    pub(crate) part_kinds: &'static [PartKind],
}

const fn create_part(
    function_name: &'static str,
    needed_count: u8,
    parameter_names: &'static [&'static str],
    part_kinds: &'static [PartKind],
) -> PartFunction {
    PartFunction {
        own_function: OwnFunction::create_item(
            function_name,
            needed_count,
            parameter_names.len() as u8,
            parameter_names,
        ),
        part_kinds,
    }
}

const TEXT_PAIR: &[PartKind] = &[PartKind::PlainText, PartKind::PlainText];
const SEARCH_NAMES: &[&str] = &["haystack", "needle", "offset"];
const SEARCH_KINDS: &[PartKind] = &[
    PartKind::PlainText,
    PartKind::PlainText,
    PartKind::WholeNumber,
];
const CUT_NAMES: &[&str] = &["haystack", "needle", "before_needle"];
const CUT_KINDS: &[PartKind] = &[
    PartKind::PlainText,
    PartKind::PlainText,
    PartKind::TrueFalse,
];
const PAIR_NAMES: &[&str] = &["string1", "string2"];
const HOLD_NAMES: &[&str] = &["haystack", "needle"];
const SPAN_NAMES: &[&str] = &["string", "characters", "offset", "length"];
const SPAN_KINDS: &[PartKind] = &[
    PartKind::PlainText,
    PartKind::PlainText,
    PartKind::WholeNumber,
    PartKind::MaybeNumber,
];

/// The functions, in the order of their numbers down from
/// [`FIRST_PART_FUNCTION`].
static PART_FUNCTION_ITEMS: [PartFunction; 68] = [
    create_part("strlen", 1, &["string"], &[PartKind::PlainText]),
    create_part(
        "substr",
        2,
        &["string", "offset", "length"],
        &[
            PartKind::PlainText,
            PartKind::WholeNumber,
            PartKind::MaybeNumber,
        ],
    ),
    create_part("strpos", 2, SEARCH_NAMES, SEARCH_KINDS),
    create_part("str_contains", 2, HOLD_NAMES, TEXT_PAIR),
    create_part("str_starts_with", 2, HOLD_NAMES, TEXT_PAIR),
    create_part("strstr", 2, CUT_NAMES, CUT_KINDS),
    create_part("str_ends_with", 2, HOLD_NAMES, TEXT_PAIR),
    create_part("stripos", 2, SEARCH_NAMES, SEARCH_KINDS),
    create_part("strrpos", 2, SEARCH_NAMES, SEARCH_KINDS),
    create_part("strripos", 2, SEARCH_NAMES, SEARCH_KINDS),
    create_part("strchr", 2, CUT_NAMES, CUT_KINDS),
    create_part("stristr", 2, CUT_NAMES, CUT_KINDS),
    create_part("strrchr", 2, CUT_NAMES, CUT_KINDS),
    create_part("strcmp", 2, PAIR_NAMES, TEXT_PAIR),
    create_part(
        "strncmp",
        3,
        &["string1", "string2", "length"],
        SEARCH_KINDS,
    ),
    create_part("strcasecmp", 2, PAIR_NAMES, TEXT_PAIR),
    create_part(
        "strncasecmp",
        3,
        &["string1", "string2", "length"],
        SEARCH_KINDS,
    ),
    create_part("strcoll", 2, PAIR_NAMES, TEXT_PAIR),
    create_part("strnatcmp", 2, PAIR_NAMES, TEXT_PAIR),
    create_part("strnatcasecmp", 2, PAIR_NAMES, TEXT_PAIR),
    create_part(
        "substr_compare",
        3,
        &["haystack", "needle", "offset", "length", "case_insensitive"],
        &[
            PartKind::PlainText,
            PartKind::PlainText,
            PartKind::WholeNumber,
            PartKind::MaybeNumber,
            PartKind::TrueFalse,
        ],
    ),
    create_part(
        "substr_count",
        2,
        &["haystack", "needle", "offset", "length"],
        SPAN_KINDS,
    ),
    create_part(
        "substr_replace",
        3,
        &["string", "replace", "offset", "length"],
        &[
            PartKind::TextList,
            PartKind::TextList,
            PartKind::NumberList,
            PartKind::MaybeNumberList,
        ],
    ),
    create_part("strspn", 2, SPAN_NAMES, SPAN_KINDS),
    create_part("strcspn", 2, SPAN_NAMES, SPAN_KINDS),
    create_part("strpbrk", 2, &["string", "characters"], TEXT_PAIR),
    create_part(
        "strtok",
        1,
        &["string", "token"],
        &[PartKind::PlainText, PartKind::MaybeText],
    ),
    create_part(
        "str_word_count",
        1,
        &["string", "format", "characters"],
        &[
            PartKind::PlainText,
            PartKind::WholeNumber,
            PartKind::MaybeText,
        ],
    ),
    create_part(
        "count_chars",
        1,
        &["string", "mode"],
        &[PartKind::PlainText, PartKind::WholeNumber],
    ),
    create_part("ord", 1, &["character"], &[PartKind::PlainText]),
    create_part("chr", 1, &["codepoint"], &[PartKind::WholeNumber]),
    create_part(
        "version_compare",
        2,
        &["version1", "version2", "operator"],
        &[
            PartKind::PlainText,
            PartKind::PlainText,
            PartKind::MaybeText,
        ],
    ),
    create_part(
        "trim",
        1,
        &["string", "characters"],
        &[PartKind::PlainText, PartKind::PlainText],
    ),
    create_part(
        "implode",
        1,
        &["separator", "array"],
        &[PartKind::TextList, PartKind::MaybeList],
    ),
    create_part(
        "strtr",
        2,
        &["string", "from", "to"],
        &[PartKind::PlainText, PartKind::TextList, PartKind::MaybeText],
    ),
    create_part(
        "str_replace",
        3,
        &["search", "replace", "subject", "count"],
        &[PartKind::TextList, PartKind::TextList, PartKind::TextList],
    ),
    create_part(
        "ltrim",
        1,
        &["string", "characters"],
        &[PartKind::PlainText, PartKind::PlainText],
    ),
    create_part(
        "rtrim",
        1,
        &["string", "characters"],
        &[PartKind::PlainText, PartKind::PlainText],
    ),
    create_part(
        "chop",
        1,
        &["string", "characters"],
        &[PartKind::PlainText, PartKind::PlainText],
    ),
    create_part(
        "str_ireplace",
        3,
        &["search", "replace", "subject", "count"],
        &[PartKind::TextList, PartKind::TextList, PartKind::TextList],
    ),
    create_part(
        "str_pad",
        2,
        &["string", "length", "pad_string", "pad_type"],
        &[
            PartKind::PlainText,
            PartKind::WholeNumber,
            PartKind::PlainText,
            PartKind::WholeNumber,
        ],
    ),
    create_part(
        "str_repeat",
        2,
        &["string", "times"],
        &[PartKind::PlainText, PartKind::WholeNumber],
    ),
    create_part("strrev", 1, &["string"], &[PartKind::PlainText]),
    create_part("strtolower", 1, &["string"], &[PartKind::PlainText]),
    create_part("strtoupper", 1, &["string"], &[PartKind::PlainText]),
    create_part("ucfirst", 1, &["string"], &[PartKind::PlainText]),
    create_part("lcfirst", 1, &["string"], &[PartKind::PlainText]),
    create_part(
        "ucwords",
        1,
        &["string", "separators"],
        &[PartKind::PlainText, PartKind::PlainText],
    ),
    create_part(
        "wordwrap",
        1,
        &["string", "width", "break", "cut_long_words"],
        &[
            PartKind::PlainText,
            PartKind::WholeNumber,
            PartKind::PlainText,
            PartKind::TrueFalse,
        ],
    ),
    create_part(
        "nl2br",
        1,
        &["string", "use_xhtml"],
        &[PartKind::PlainText, PartKind::TrueFalse],
    ),
    create_part(
        "chunk_split",
        1,
        &["string", "length", "separator"],
        &[
            PartKind::PlainText,
            PartKind::WholeNumber,
            PartKind::PlainText,
        ],
    ),
    create_part(
        "join",
        1,
        &["separator", "array"],
        &[PartKind::TextList, PartKind::MaybeList],
    ),
    create_part(
        "explode",
        2,
        &["separator", "string", "limit"],
        &[
            PartKind::PlainText,
            PartKind::PlainText,
            PartKind::WholeNumber,
        ],
    ),
    create_part(
        "str_split",
        1,
        &["string", "length"],
        &[PartKind::PlainText, PartKind::WholeNumber],
    ),
    create_part("str_shuffle", 1, &["string"], &[PartKind::PlainText]),
    create_part("str_increment", 1, &["string"], &[PartKind::PlainText]),
    create_part("str_decrement", 1, &["string"], &[PartKind::PlainText]),
    create_part(
        "similar_text",
        2,
        &["string1", "string2", "percent"],
        &[PartKind::PlainText, PartKind::PlainText],
    ),
    create_part(
        "levenshtein",
        2,
        &[
            "string1",
            "string2",
            "insertion_cost",
            "replacement_cost",
            "deletion_cost",
        ],
        &[
            PartKind::PlainText,
            PartKind::PlainText,
            PartKind::WholeNumber,
            PartKind::WholeNumber,
            PartKind::WholeNumber,
        ],
    ),
    create_part("soundex", 1, &["string"], &[PartKind::PlainText]),
    create_part(
        "metaphone",
        1,
        &["string", "max_phonemes"],
        &[PartKind::PlainText, PartKind::WholeNumber],
    ),
    create_part("str_rot13", 1, &["string"], &[PartKind::PlainText]),
    create_part(
        "hebrev",
        1,
        &["string", "max_chars_per_line"],
        &[PartKind::PlainText, PartKind::WholeNumber],
    ),
    create_part(
        "strip_tags",
        1,
        &["string", "allowed_tags"],
        &[PartKind::PlainText, PartKind::MaybeTextList],
    ),
    create_part(
        "str_getcsv",
        1,
        &["string", "separator", "enclosure", "escape"],
        &[
            PartKind::PlainText,
            PartKind::PlainText,
            PartKind::PlainText,
            PartKind::PlainText,
        ],
    ),
    // With a variable: its value is only shown.
    create_part(
        "str_replace",
        3,
        &["search", "replace", "subject", "count"],
        &[PartKind::TextList, PartKind::TextList, PartKind::TextList],
    ),
    create_part(
        "str_ireplace",
        3,
        &["search", "replace", "subject", "count"],
        &[PartKind::TextList, PartKind::TextList, PartKind::TextList],
    ),
    create_part(
        "similar_text",
        2,
        &["string1", "string2", "percent"],
        &[PartKind::PlainText, PartKind::PlainText],
    ),
];

const OUTSIDE_RULE: &str = "be contained in argument #1 ($haystack)";
const BELOW_ZERO_RULE: &str = "be greater than or equal to 0";

pub(crate) type GivenItem = Result<ItemValue, FunctionFailure<'static>>;
/// What makes the string a function gives.
pub(crate) type MakeText<'make> = &'make mut dyn FnMut(&[u8]) -> Option<ItemValue>;

/// The values of a call, each of what its parameter takes; `null` for those
/// that weren't given.
pub(crate) type PartViews<'value> = [ValueView<'value>; MOST_PARTS];

/// One of the functions by its number, or by the number the script's own
/// call of it has.
#[inline(always)]
pub(crate) fn find_part_function(function_number: i64) -> &'static PartFunction {
    &PART_FUNCTION_ITEMS[(FIRST_PART_FUNCTION - find_part_number(function_number)) as usize]
}

/// What the parameters of a call with that many values take: PHP's
/// functions with two forms, and its instructions for a call, take less
/// than the parameters say.
#[inline(always)]
pub(crate) fn find_part_kinds(function_number: i64, argument_count: u32) -> &'static [PartKind] {
    const JOINED_KINDS: &[PartKind] = &[PartKind::JoinedList];
    const GLUED_KINDS: &[PartKind] = &[PartKind::TextOfList, PartKind::MaybeList];
    const PAIR_KINDS: &[PartKind] = &[PartKind::PlainText, PartKind::PlainList];
    const BYTE_KINDS: &[PartKind] = &[
        PartKind::PlainText,
        PartKind::TextOfList,
        PartKind::TextOfMaybe,
    ];
    match (find_part_number(function_number), argument_count) {
        (JOIN_ITEMS_FUNCTION, 1) if is_named_part(function_number) => JOINED_KINDS,
        (JOIN_ITEMS_FUNCTION, 2) if is_named_part(function_number) => GLUED_KINDS,
        (TRANSLATE_TEXT_FUNCTION, 2) => PAIR_KINDS,
        (TRANSLATE_TEXT_FUNCTION, 3) => BYTE_KINDS,
        _ => find_part_function(function_number).part_kinds,
    }
}

/// Whether a value is what a parameter takes, with nothing to convert.
#[inline(always)]
pub(crate) fn is_right_part(part_kind: PartKind, value_view: ValueView<'_>) -> bool {
    match value_view {
        ValueView::TextBytes(_) => matches!(
            part_kind,
            PartKind::PlainText
                | PartKind::MaybeText
                | PartKind::TextList
                | PartKind::MaybeTextList
                | PartKind::TextOfList
                | PartKind::TextOfMaybe
        ),
        ValueView::IntegerNumber(_) => matches!(
            part_kind,
            PartKind::WholeNumber
                | PartKind::MaybeNumber
                | PartKind::NumberList
                | PartKind::MaybeNumberList
        ),
        ValueView::BooleanValue(_) => part_kind == PartKind::TrueFalse,
        ValueView::NullValue => matches!(
            part_kind,
            PartKind::MaybeText
                | PartKind::MaybeNumber
                | PartKind::MaybeNumberList
                | PartKind::MaybeList
                | PartKind::MaybeTextList
        ),
        ValueView::ArrayItems(_) => matches!(
            part_kind,
            PartKind::TextList
                | PartKind::NumberList
                | PartKind::MaybeNumberList
                | PartKind::PlainList
                | PartKind::MaybeList
                | PartKind::MaybeTextList
                | PartKind::JoinedList
        ),
        _ => false,
    }
}

/// A call's values converted for its parameters, one after the other, with
/// PHP's warnings, which `give_notices` takes after each.
pub(crate) fn convert_arguments<'part, 'value: 'part>(
    part_kinds: &[PartKind],
    argument_reader: &ArgumentReader<'_, impl Fn(u32) -> ValueView<'value>>,
    value_buffers: &'part mut [ValueBuffer; MOST_PARTS],
    give_notices: &mut dyn FnMut(&NoticeList),
) -> Result<PartViews<'part>, FunctionFailure<'static>> {
    let mut part_views = [ValueView::NullValue; MOST_PARTS];
    let argument_count = argument_reader.argument_count as usize;
    for (((argument_index, part_view), part_kind), value_buffer) in (0..)
        .zip(&mut part_views)
        .zip(part_kinds)
        .zip(value_buffers)
        .take(argument_count)
    {
        let value_view = (argument_reader.read_argument)(argument_index);
        let converted_view = if is_right_part(*part_kind, value_view) {
            Ok(value_view)
        } else {
            let convert_number = |type_name: &'static str| {
                argument_reader
                    .find_integer(argument_index, type_name)
                    .map(ValueView::IntegerNumber)
            };
            // The type a value must be of, and the one `null` is for.
            let text_types = match part_kind {
                PartKind::PlainText => Some(("string", "string")),
                PartKind::MaybeText => Some(("?string", "?string")),
                PartKind::TextList => Some(("array|string", "array|string")),
                PartKind::MaybeTextList => Some(("array|string|null", "")),
                PartKind::TextOfList => Some(("string", "array|string")),
                PartKind::TextOfMaybe => Some(("string", "?string")),
                _ => None,
            };
            let refuse_type = |type_name: &'static str| {
                Err(argument_reader.refuse_type(argument_index, type_name, value_view))
            };
            match part_kind {
                _ if let Some((_, type_name)) = text_types
                    && value_view == ValueView::NullValue
                    && !argument_reader.is_strict =>
                {
                    argument_reader.add_null_notice(argument_index, type_name);
                    Ok(ValueView::TextBytes(b""))
                }
                _ if let Some((type_name, _)) = text_types => argument_reader
                    .convert_text(argument_index, type_name, value_buffer)
                    .map(ValueView::TextBytes),
                PartKind::PlainList => refuse_type("array"),
                PartKind::MaybeList => refuse_type("?array"),
                PartKind::JoinedList => Err(FunctionFailure::TextCall(
                    TextCallFailure::MissingArray("implode"),
                )),
                PartKind::WholeNumber => convert_number("int"),
                PartKind::MaybeNumber => convert_number("?int"),
                PartKind::NumberList => convert_number("array|int"),
                PartKind::MaybeNumberList => convert_number("array|int|null"),
                _ => argument_reader
                    .find_boolean(argument_index)
                    .map(ValueView::BooleanValue),
            }
        };
        if argument_reader.notice_list.has_notices() {
            give_notices(argument_reader.notice_list);
        }
        *part_view = converted_view?;
    }
    Ok(part_views)
}

/// The values of a call that was converted.
pub(crate) struct PartReader<'call, 'value> {
    own_function: &'static OwnFunction,
    part_views: &'call PartViews<'value>,
}

impl<'value> PartReader<'_, 'value> {
    #[inline(always)]
    pub(crate) fn view_part(&self, argument_index: usize) -> ValueView<'value> {
        self.part_views[argument_index]
    }

    #[inline(always)]
    pub(crate) fn read_text(&self, argument_index: usize) -> &'value [u8] {
        self.find_text(argument_index).unwrap_or_default()
    }

    #[inline(always)]
    pub(crate) fn find_text(&self, argument_index: usize) -> Option<&'value [u8]> {
        match self.part_views[argument_index] {
            ValueView::TextBytes(text_bytes) => Some(text_bytes),
            _ => None,
        }
    }

    #[inline(always)]
    pub(crate) fn read_number(&self, argument_index: usize) -> i64 {
        self.find_number(argument_index).unwrap_or(0)
    }

    #[inline(always)]
    pub(crate) fn find_number(&self, argument_index: usize) -> Option<i64> {
        match self.part_views[argument_index] {
            ValueView::IntegerNumber(whole_number) => Some(whole_number),
            _ => None,
        }
    }

    pub(crate) fn is_true(&self, argument_index: usize) -> bool {
        self.part_views[argument_index] == ValueView::BooleanValue(true)
    }

    pub(crate) fn is_false(&self, argument_index: usize) -> bool {
        self.part_views[argument_index] == ValueView::BooleanValue(false)
    }

    /// The bytes of a list ([`read_byte_list`]).
    pub(crate) fn read_set(&self, list_bytes: &[u8], notice_list: &NoticeList) -> ByteSet {
        read_byte_list(
            list_bytes,
            self.own_function.function_name,
            |value_notice| {
                notice_list.add_notice(value_notice);
            },
        )
    }

    /// The error for a value of a type the function doesn't take beside its
    /// others.
    #[cold]
    pub(crate) fn refuse_type(
        &self,
        argument_index: usize,
        type_name: &'static str,
        given_name: &'static str,
    ) -> FunctionFailure<'static> {
        FunctionFailure::WrongType(self.find_spot(argument_index), type_name, given_name)
    }

    #[cold]
    pub(crate) fn refuse_value(
        &self,
        argument_index: usize,
        rule_text: &'static str,
    ) -> FunctionFailure<'static> {
        FunctionFailure::RefusedValue(self.find_spot(argument_index), rule_text)
    }

    pub(crate) fn find_spot(&self, argument_index: usize) -> ArgumentSpot {
        ArgumentSpot {
            function_name: self.own_function.function_name,
            argument_number: argument_index as u8 + 1,
            parameter_name: self.own_function.parameter_names[argument_index],
        }
    }

    /// An offset into the first value, from its end when it is below zero.
    fn find_offset(&self, argument_index: usize) -> Result<usize, FunctionFailure<'static>> {
        find_inner_offset(self.read_text(0).len(), self.read_number(argument_index))
            .ok_or_else(|| self.refuse_value(argument_index, OUTSIDE_RULE))
    }
}

/// Where an offset is in a string, from its end when it is below zero;
/// `None` for one outside.
#[inline(always)]
pub(crate) fn find_inner_offset(text_length: usize, given_offset: i64) -> Option<usize> {
    let start_offset = if given_offset < 0 {
        given_offset + text_length as i64
    } else {
        given_offset
    };
    usize::try_from(start_offset)
        .ok()
        .filter(|&start_offset| start_offset <= text_length)
}

/// What `substr` gives.
#[inline(always)]
pub(crate) fn cut_text(text_bytes: &[u8], given_offset: i64, given_length: Option<i64>) -> &[u8] {
    let (start_offset, cut_length) = find_part(text_bytes.len(), given_offset, given_length);
    &text_bytes[start_offset..start_offset + cut_length]
}

/// Where the part of a string is that an offset and a length name, either
/// from its end when below zero, and how long it is: PHP moves what is
/// outside to the nearest place inside.
#[inline(always)]
fn find_part(text_length: usize, given_offset: i64, given_length: Option<i64>) -> (usize, usize) {
    let start_offset = if given_offset < 0 {
        text_length.saturating_sub(given_offset.unsigned_abs() as usize)
    } else {
        text_length.min(given_offset as usize)
    };
    let left_length = text_length - start_offset;
    let part_length = match given_length {
        None => left_length,
        Some(given_length) if given_length < 0 => {
            left_length.saturating_sub(given_length.unsigned_abs() as usize)
        }
        Some(given_length) => left_length.min(given_length as usize),
    };
    (start_offset, part_length)
}

/// A string made of bytes of another, or `false`.
#[inline(always)]
pub(crate) fn give_text(
    found_bytes: Option<&[u8]>,
    make_text: impl TextPlace,
) -> Option<ItemValue> {
    match found_bytes {
        Some(&[text_byte]) => ItemValue::create_character(text_byte),
        Some(found_bytes) => make_text.copy_text(found_bytes),
        None => Some(ItemValue::create_boolean(false)),
    }
}

/// A place, or `false`.
#[inline(always)]
pub(crate) fn give_place(found_place: Option<usize>) -> ItemValue {
    match found_place {
        Some(found_place) => ItemValue::create_integer(found_place as i64),
        None => ItemValue::create_boolean(false),
    }
}

/// Whether a function mostly gives a string of its own, or a list of them
/// that may be written over the one its result takes the place of.
#[allow(dead_code)]
pub(crate) const fn gives_new_text(function_number: i64) -> bool {
    matches!(
        find_part_number(function_number),
        CUT_TEXT_FUNCTION
            | CUT_FOUND_FUNCTION
            | CUT_FOUND_ALIAS_FUNCTION
            | CUT_ANY_CASE_FUNCTION
            | CUT_LAST_FUNCTION
            | CUT_AT_ANY_FUNCTION
            | READ_TOKEN_FUNCTION
            | COUNT_BYTES_FUNCTION
            | SPLIT_TEXT_FUNCTION
            | JOIN_ITEMS_ALIAS_FUNCTION..=TRIM_BOTH_FUNCTION | ROTATE_LETTERS_FUNCTION
    )
}

/// The value of a call whose values are of the right types, with nothing to
/// warn about; `None`, with nothing done, for every other. It is made for
/// each function, with a constant for its number.
#[inline(always)]
#[allow(dead_code)]
pub(crate) fn run_part_quickly<'value>(
    (function_number, argument_count): (i64, u32),
    read_argument: impl Fn(u32) -> ValueView<'value>,
    make_text: impl TextPlace,
) -> Option<ItemValue> {
    let part_number = find_part_number(function_number);
    if is_change_function(part_number) {
        let make_text =
            match run_short_change((part_number, argument_count), &read_argument, make_text) {
                Ok(given_item) => return given_item,
                Err(make_text) => make_text,
            };
        let part_views =
            read_parts_quickly::<true>((function_number, argument_count), read_argument)?;
        return run_change_quickly(part_number, &part_views, make_text);
    }
    let ValueView::TextBytes(first_text) = read_argument(0) else {
        return match (function_number, argument_count, read_argument(0)) {
            (CREATE_BYTE_FUNCTION, 1, ValueView::IntegerNumber(byte_number)) => {
                ItemValue::create_character(u8::try_from(byte_number).ok()?)
            }
            _ => None,
        };
    };
    let read_text = |argument_index: u32| match read_argument(argument_index) {
        ValueView::TextBytes(text_bytes) => Some(text_bytes),
        _ => None,
    };
    let read_number = |argument_index: u32| match read_argument(argument_index) {
        ValueView::IntegerNumber(whole_number) => Some(whole_number),
        _ => None,
    };
    match (part_number, argument_count) {
        (TEXT_LENGTH_FUNCTION, 1) => Some(ItemValue::create_integer(first_text.len() as i64)),
        (READ_BYTE_FUNCTION, 1) => match first_text {
            &[text_byte] => Some(ItemValue::create_integer(text_byte.into())),
            _ => None,
        },
        (CUT_TEXT_FUNCTION, 2 | 3) => {
            let given_length = match argument_count {
                2 => None,
                _ => match read_argument(2) {
                    ValueView::IntegerNumber(given_length) => Some(given_length),
                    ValueView::NullValue => None,
                    _ => return None,
                },
            };
            let cut_bytes = cut_text(first_text, read_number(1)?, given_length);
            give_text(Some(cut_bytes), make_text)
        }
        (FIND_TEXT_FUNCTION, 2 | 3) => {
            let searched_text = read_text(1)?;
            let start_offset = match argument_count {
                2 => 0,
                _ => find_inner_offset(first_text.len(), read_number(2)?)?,
            };
            let found_place = find_first::<false>(&first_text[start_offset..], searched_text);
            Some(give_place(
                found_place.map(|found_place| found_place + start_offset),
            ))
        }
        (HOLDS_TEXT_FUNCTION, 2) => Some(ItemValue::create_boolean(
            find_first::<false>(first_text, read_text(1)?).is_some(),
        )),
        (STARTS_TEXT_FUNCTION, 2) => Some(ItemValue::create_boolean(
            first_text.starts_with(read_text(1)?),
        )),
        (ENDS_TEXT_FUNCTION, 2) => Some(ItemValue::create_boolean(
            first_text.ends_with(read_text(1)?),
        )),
        // With no string given before, it warns.
        (READ_TOKEN_FUNCTION, 1) => cut_token(take_token_state()?, first_text, make_text),
        (READ_TOKEN_FUNCTION, 2) => {
            let set_bytes = read_text(1)?;
            cut_token(start_tokens(first_text).ok()?, set_bytes, make_text)
        }
        (COMPARE_TEXTS_FUNCTION, 2) => Some(ItemValue::create_integer(compare_bytes::<false>(
            first_text,
            read_text(1)?,
            usize::MAX,
        ))),
        _ => {
            let part_views =
                read_parts_quickly::<false>((part_number, argument_count), read_argument)?;
            let mut make_text = Some(make_text);
            run_rest_quickly(part_number, &part_views, &mut |made_bytes| {
                make_text.take()?.copy_text(made_bytes)
            })
        }
    }
}

/// The values of a call, `null` for those that weren't given; `None` when
/// one has to be converted, or there aren't as many as the function takes.
/// `HAS_LISTS`: arrays are given too.
#[inline(always)]
fn read_parts_quickly<'value, const HAS_LISTS: bool>(
    (function_number, argument_count): (i64, u32),
    read_argument: impl Fn(u32) -> ValueView<'value>,
) -> Option<PartViews<'value>> {
    let own_function = &find_part_function(function_number).own_function;
    let part_kinds = find_part_kinds(function_number, argument_count);
    let given_count = argument_count as usize;
    // A variable for a second result isn't read.
    let most_count = part_kinds.len() + usize::from(gives_results(function_number));
    if given_count < usize::from(own_function.needed_count) || given_count > most_count {
        return None;
    }
    let mut part_views = [ValueView::NullValue; MOST_PARTS];
    let mut read_part = |argument_index: usize| {
        let Some(&part_kind) = part_kinds
            .get(argument_index)
            .filter(|_| argument_index < given_count)
        else {
            return true;
        };
        let part_view = read_argument(argument_index as u32);
        part_views[argument_index] = part_view;
        is_right_part(part_kind, part_view)
            && (HAS_LISTS || !matches!(part_view, ValueView::ArrayItems(_)))
    };
    // One by one, each with what its parameter takes.
    (read_part(0) && read_part(1) && read_part(2) && read_part(3) && read_part(4))
        .then_some(part_views)
}

/// What a function of `text_changes.rs` gives with nothing to warn about.
#[inline(always)]
fn run_change_quickly(
    part_number: i64,
    part_views: &PartViews<'_>,
    make_text: impl TextPlace,
) -> Option<ItemValue> {
    // It always warns then.
    if part_number == READ_FIELDS_FUNCTION && part_views[3] == ValueView::NullValue {
        return None;
    }
    let notice_list = NoticeList::default();
    let mut has_warned = false;
    let given_item = run_change(
        &PartReader {
            own_function: &find_part_function(part_number).own_function,
            part_views,
        },
        part_number,
        &notice_list,
        &mut |_| has_warned = true,
        make_text,
    )
    .ok()?;
    (!has_warned && !notice_list.has_notices()).then_some(given_item)
}

/// [`run_known_part`], but for what it warns about.
#[inline(always)]
fn run_rest_quickly(
    part_number: i64,
    part_views: &PartViews<'_>,
    make_text: MakeText<'_>,
) -> Option<ItemValue> {
    let may_warn = match part_number {
        READ_TOKEN_FUNCTION => true,
        COUNT_WORDS_FUNCTION => matches!(part_views[2], ValueView::TextBytes(_)),
        READ_BYTE_FUNCTION => true,
        _ => false,
    };
    if may_warn {
        return None;
    }
    let notice_list = NoticeList::default();
    run_known_part(part_number, part_views, &notice_list, make_text).ok()
}

/// [`run_known_part`] of a function that isn't known when nphp is built.
#[inline(never)]
pub(crate) fn run_part(
    function_number: i64,
    part_views: &PartViews<'_>,
    notice_list: &NoticeList,
    give_notices: &mut dyn FnMut(&NoticeList),
    make_text: MakeText<'_>,
) -> GivenItem {
    let part_number = find_part_number(function_number);
    if is_change_function(part_number) {
        return run_change(
            &PartReader {
                own_function: &find_part_function(part_number).own_function,
                part_views,
            },
            part_number,
            notice_list,
            give_notices,
            make_text,
        );
    }
    run_known_part(function_number, part_views, notice_list, make_text)
}

/// The function's value, or the error PHP throws. It warns only once
/// nothing can go wrong any more, but for `substr_replace` of arrays
/// ([`replace_parts`]). With a constant for the number, only what that
/// function does is left of it.
#[inline(always)]
fn run_known_part(
    function_number: i64,
    part_views: &PartViews<'_>,
    notice_list: &NoticeList,
    make_text: MakeText<'_>,
) -> GivenItem {
    let part_reader = PartReader {
        own_function: &find_part_function(function_number).own_function,
        part_views,
    };
    let first_text = part_reader.read_text(0);
    let second_text = part_reader.read_text(1);
    let create_number = |whole_number: i64| Ok(ItemValue::create_integer(whole_number));
    let create_count = |byte_count: usize| Ok(ItemValue::create_integer(byte_count as i64));
    let create_answer = |is_true: bool| Ok(ItemValue::create_boolean(is_true));
    let found_text = match find_part_number(function_number) {
        TEXT_LENGTH_FUNCTION => return create_count(first_text.len()),
        CUT_TEXT_FUNCTION => Some(cut_text(
            first_text,
            part_reader.read_number(1),
            part_reader.find_number(2),
        )),
        FIND_TEXT_FUNCTION | FIND_ANY_CASE_FUNCTION => {
            let start_offset = part_reader.find_offset(2)?;
            let left_text = &first_text[start_offset..];
            let found_place = match find_part_number(function_number) {
                FIND_TEXT_FUNCTION => find_first::<false>(left_text, second_text),
                _ => find_first::<true>(left_text, second_text),
            };
            return Ok(give_place(
                found_place.map(|found_place| found_place + start_offset),
            ));
        }
        FIND_LAST_FUNCTION | FIND_LAST_ANY_CASE_FUNCTION => {
            let start_offset = part_reader.find_offset(2)?;
            // Below zero it is where the last place it may start at is.
            let (start_offset, end_offset) = if part_reader.read_number(2) < 0 {
                (0, (start_offset + second_text.len()).min(first_text.len()))
            } else {
                (start_offset, first_text.len())
            };
            let left_text = &first_text[start_offset..end_offset];
            let found_place = match function_number {
                FIND_LAST_FUNCTION => find_last::<false>(left_text, second_text),
                _ => find_last::<true>(left_text, second_text),
            };
            return Ok(give_place(
                found_place.map(|found_place| found_place + start_offset),
            ));
        }
        HOLDS_TEXT_FUNCTION => {
            return create_answer(find_first::<false>(first_text, second_text).is_some());
        }
        STARTS_TEXT_FUNCTION => return create_answer(first_text.starts_with(second_text)),
        ENDS_TEXT_FUNCTION => return create_answer(first_text.ends_with(second_text)),
        CUT_FOUND_FUNCTION | CUT_FOUND_ALIAS_FUNCTION => cut_at(
            first_text,
            find_first::<false>(first_text, second_text),
            part_reader.is_true(2),
        ),
        CUT_ANY_CASE_FUNCTION => cut_at(
            first_text,
            find_first::<true>(first_text, second_text),
            part_reader.is_true(2),
        ),
        CUT_LAST_FUNCTION => {
            // PHP looks for its first byte; an empty string has the zero
            // byte after its end.
            let searched_byte = second_text.first().copied().unwrap_or(0);
            cut_at(
                first_text,
                find_last::<false>(first_text, &[searched_byte]),
                part_reader.is_true(2),
            )
        }
        CUT_AT_ANY_FUNCTION => {
            if second_text.is_empty() {
                return Err(part_reader.refuse_value(1, "be a non-empty string"));
            }
            let start_count = ByteSet::create_set(second_text).count_start::<false>(first_text);
            Some(&first_text[start_count..]).filter(|found_text| !found_text.is_empty())
        }
        COMPARE_TEXTS_FUNCTION => {
            return create_number(compare_bytes::<false>(first_text, second_text, usize::MAX));
        }
        COMPARE_ANY_CASE_FUNCTION => {
            return create_number(compare_bytes::<true>(first_text, second_text, usize::MAX));
        }
        COMPARE_STARTS_FUNCTION | COMPARE_STARTS_ANY_CASE_FUNCTION => {
            let most_count = usize::try_from(part_reader.read_number(2))
                .map_err(|_| part_reader.refuse_value(2, BELOW_ZERO_RULE))?;
            return create_number(match function_number {
                COMPARE_STARTS_FUNCTION => {
                    compare_bytes::<false>(first_text, second_text, most_count)
                }
                _ => compare_bytes::<true>(first_text, second_text, most_count),
            });
        }
        COLLATE_FUNCTION => return create_number(collate_texts(first_text, second_text)),
        COMPARE_NATURALLY_FUNCTION | COMPARE_NATURALLY_ANY_CASE_FUNCTION => {
            return create_number(compare_naturally(
                first_text,
                second_text,
                function_number == COMPARE_NATURALLY_ANY_CASE_FUNCTION,
            ));
        }
        COMPARE_PART_FUNCTION => return create_number(compare_part(&part_reader)?),
        COUNT_FOUND_FUNCTION => return create_count(count_found(&part_reader)?),
        COUNT_START_IN_FUNCTION | COUNT_START_OUT_FUNCTION => {
            let searched_text = cut_text(
                first_text,
                part_reader.read_number(2),
                part_reader.find_number(3),
            );
            let byte_set = ByteSet::create_set(second_text);
            return create_count(match function_number {
                COUNT_START_IN_FUNCTION => byte_set.count_start::<true>(searched_text),
                _ => byte_set.count_start::<false>(searched_text),
            });
        }
        READ_TOKEN_FUNCTION => return read_token(&part_reader, notice_list, make_text),
        COUNT_WORDS_FUNCTION => return count_words(&part_reader, notice_list),
        COUNT_BYTES_FUNCTION => return count_bytes(&part_reader, make_text),
        READ_BYTE_FUNCTION => {
            if first_text.len() != 1 {
                notice_list.add_notice(ValueNotice::DeprecatedUse(if first_text.is_empty() {
                    "ord(): Providing an empty string is deprecated"
                } else {
                    "ord(): Providing a string that is not one byte long is deprecated. Use ord($str[0]) instead"
                }));
            }
            return create_number(first_text.first().copied().unwrap_or(0).into());
        }
        CREATE_BYTE_FUNCTION => {
            let byte_number = part_reader.read_number(0);
            if !(0..=255).contains(&byte_number) {
                notice_list.add_notice(ValueNotice::DeprecatedUse(
                    "chr(): Providing a value not in-between 0 and 255 is deprecated, this is because a byte value must be in the [0, 255] interval. The value used will be constrained using % 256",
                ));
            }
            return ItemValue::create_character(byte_number as u8).ok_or_else(fail_text);
        }
        COMPARE_VERSIONS_FUNCTION => return compare_versions(&part_reader),
        // `substr_replace` of one string ([`replace_parts`] for others).
        _ => {
            let (start_offset, cut_length) = find_part(
                first_text.len(),
                part_reader.read_number(2),
                part_reader.find_number(3),
            );
            return join_replaced(first_text, second_text, (start_offset, cut_length));
        }
    };
    give_text(found_text, make_text).ok_or_else(fail_text)
}

/// The part of a string before a place, or from it on.
#[inline(always)]
pub(crate) fn cut_at(
    text_bytes: &[u8],
    found_place: Option<usize>,
    is_before: bool,
) -> Option<&[u8]> {
    found_place.map(|found_place| {
        if is_before {
            &text_bytes[..found_place]
        } else {
            &text_bytes[found_place..]
        }
    })
}

/// `strcoll` without a language of its own: up to the first zero byte.
fn collate_texts(first_text: &[u8], second_text: &[u8]) -> i64 {
    let mut byte_offset = 0;
    loop {
        let [first_byte, second_byte] = [first_text, second_text]
            .map(|text_bytes| text_bytes.get(byte_offset).copied().unwrap_or(0));
        if first_byte != second_byte || first_byte == 0 {
            return i64::from(first_byte) - i64::from(second_byte);
        }
        byte_offset += 1;
    }
}

/// `substr_compare`.
fn compare_part(part_reader: &PartReader<'_, '_>) -> Result<i64, FunctionFailure<'static>> {
    let most_count = match part_reader.find_number(3) {
        None => usize::MAX,
        Some(0) => return Ok(0),
        Some(most_count) => {
            usize::try_from(most_count).map_err(|_| part_reader.refuse_value(3, BELOW_ZERO_RULE))?
        }
    };
    let first_text = part_reader.read_text(0);
    let given_offset = part_reader.read_number(2);
    // One before the start is the start, and one past the end an error.
    let start_offset = if given_offset < 0 {
        first_text
            .len()
            .saturating_sub(given_offset.unsigned_abs() as usize)
    } else {
        part_reader.find_offset(2)?
    };
    let compare_texts = if part_reader.is_true(4) {
        compare_bytes::<true>
    } else {
        compare_bytes::<false>
    };
    Ok(compare_texts(
        &first_text[start_offset..],
        part_reader.read_text(1),
        most_count,
    ))
}

/// `substr_count`.
fn count_found(part_reader: &PartReader<'_, '_>) -> Result<usize, FunctionFailure<'static>> {
    let searched_text = part_reader.read_text(1);
    if searched_text.is_empty() {
        return Err(part_reader.refuse_value(1, "not be empty"));
    }
    let left_text = &part_reader.read_text(0)[part_reader.find_offset(2)?..];
    let counted_length = match part_reader.find_number(3) {
        Some(given_length) => find_inner_offset(left_text.len(), given_length)
            .ok_or_else(|| part_reader.refuse_value(3, OUTSIDE_RULE))?,
        None => left_text.len(),
    };
    Ok(count_places(&left_text[..counted_length], searched_text))
}

/// `strtok`: with one value, the next part of the string it was given last.
fn read_token(
    part_reader: &PartReader<'_, '_>,
    notice_list: &NoticeList,
    make_text: MakeText<'_>,
) -> GivenItem {
    let first_text = part_reader.read_text(0);
    let (token_state, set_bytes) = match part_reader.find_text(1) {
        Some(set_bytes) => (Some(start_tokens(first_text)?), set_bytes),
        None => (take_token_state(), first_text),
    };
    let Some(token_state) = token_state else {
        notice_list.add_notice(ValueNotice::TextCall(TextNotice::CallWarning(
            "strtok",
            "Both arguments must be provided when starting tokenization",
        )));
        return Ok(ItemValue::create_boolean(false));
    };
    cut_token(token_state, set_bytes, make_text).ok_or_else(fail_text)
}

/// The string `strtok` goes through from now on.
fn start_tokens(text_bytes: &[u8]) -> Result<TokenState, FunctionFailure<'static>> {
    let token_text = KeyBlock::copy_bytes(text_bytes)
        .map(ItemValue::create_text)
        .ok_or_else(fail_text)?;
    // The one before is let go of.
    drop(take_token_state());
    Ok(TokenState {
        token_text,
        next_offset: 0,
    })
}

/// The next part of a string between bytes of a set. The string is
/// forgotten once nothing but those is left, not when it ends with a part.
/// `None` without the memory for the part: a call again gives the same.
#[inline(always)]
fn cut_token(
    mut token_state: TokenState,
    set_bytes: &[u8],
    make_text: impl TextPlace,
) -> Option<ItemValue> {
    let ValueView::TextBytes(token_bytes) = token_state.token_text.view_value() else {
        return Some(ItemValue::create_boolean(false));
    };
    let left_bytes = token_bytes
        .get(token_state.next_offset..)
        .unwrap_or_default();
    if left_bytes.is_empty() {
        put_token_state(token_state);
        return Some(ItemValue::create_boolean(false));
    }
    let byte_set = ByteSet::create_set(set_bytes);
    let token_start = byte_set.count_start::<true>(left_bytes);
    if token_start == left_bytes.len() {
        return Some(ItemValue::create_boolean(false));
    }
    let token_length = byte_set.count_start::<false>(&left_bytes[token_start..]);
    let given_item = give_text(
        Some(&left_bytes[token_start..token_start + token_length]),
        make_text,
    );
    if given_item.is_some() {
        token_state.next_offset += token_start + token_length + 1;
    }
    put_token_state(token_state);
    given_item
}

/// The bytes of a list as PHP's functions take one, with `a..e` for all
/// from the one to the other; what is wrong in it is warned of.
pub(crate) fn read_byte_list(
    list_bytes: &[u8],
    function_name: &'static str,
    mut give_warning: impl FnMut(ValueNotice),
) -> ByteSet {
    let mut byte_set = ByteSet::create_set(&[]);
    let mut byte_index = 0;
    while let Some(&list_byte) = list_bytes.get(byte_index) {
        let left_bytes = &list_bytes[byte_index..];
        if let &[first_byte, b'.', b'.', last_byte, ..] = left_bytes
            && last_byte >= first_byte
        {
            for set_byte in first_byte..=last_byte {
                byte_set.add_byte(set_byte);
            }
            byte_index += 4;
            continue;
        }
        if left_bytes.starts_with(b"..") {
            let rule_text = match (
                byte_index.checked_sub(1).map(|index| list_bytes[index]),
                left_bytes.get(2),
            ) {
                (None, _) => "Invalid '..'-range, no character to the left of '..'",
                (_, None) => "Invalid '..'-range, no character to the right of '..'",
                (Some(left_byte), Some(&right_byte)) if left_byte > right_byte => {
                    "Invalid '..'-range, '..'-range needs to be incrementing"
                }
                _ => "Invalid '..'-range",
            };
            give_warning(ValueNotice::TextCall(TextNotice::CallWarning(
                function_name,
                rule_text,
            )));
        } else {
            byte_set.add_byte(list_byte);
        }
        byte_index += 1;
    }
    byte_set
}

/// `str_word_count`: the words, as a count or as an array.
fn count_words(part_reader: &PartReader<'_, '_>, notice_list: &NoticeList) -> GivenItem {
    let text_bytes = part_reader.read_text(0);
    let given_form = part_reader.read_number(1);
    if !(0..=2).contains(&given_form) {
        return Err(part_reader.refuse_value(1, "be a valid format value"));
    }
    let mut word_list = match given_form {
        0 => None,
        _ => Some(ArrayValue::create_empty()),
    };
    let mut word_count = 0;
    if !text_bytes.is_empty() {
        let added_set = part_reader.find_text(2).map(|list_bytes| {
            read_byte_list(list_bytes, "str_word_count", |value_notice| {
                notice_list.add_notice(value_notice);
            })
        });
        let is_added = |text_byte: u8| {
            added_set
                .as_ref()
                .is_some_and(|added_set| added_set.has_byte(text_byte))
        };
        // Unless they are in the list, the first byte can't be one of these
        // and the last no `-`.
        let mut byte_index =
            usize::from(matches!(text_bytes[0], b'\'' | b'-') && !is_added(text_bytes[0]));
        let end_index = text_bytes.len()
            - usize::from(text_bytes[text_bytes.len() - 1] == b'-' && !is_added(b'-'));
        while byte_index < end_index {
            let word_start = byte_index;
            while byte_index < end_index
                && (text_bytes[byte_index].is_ascii_alphabetic()
                    || matches!(text_bytes[byte_index], b'\'' | b'-')
                    || is_added(text_bytes[byte_index]))
            {
                byte_index += 1;
            }
            if byte_index > word_start {
                word_count += 1;
                if let Some(word_list) = &mut word_list {
                    let word_item = KeyBlock::copy_bytes(&text_bytes[word_start..byte_index])
                        .map(ItemValue::create_text)
                        .ok_or_else(fail_text)?;
                    let array_key = match given_form {
                        1 => word_count - 1,
                        _ => word_start as i64,
                    };
                    word_list
                        .set_item(ArrayKey::WholeNumber(array_key), || None, word_item)
                        .map_err(|_| fail_text())?;
                }
            }
            byte_index += 1;
        }
    }
    Ok(match word_list {
        Some(word_list) => ItemValue::create_array(word_list),
        None => ItemValue::create_integer(word_count),
    })
}

/// `count_chars`: how often each byte is there, or the bytes that are, or
/// aren't.
fn count_bytes(part_reader: &PartReader<'_, '_>, make_text: MakeText<'_>) -> GivenItem {
    let given_mode = part_reader.read_number(1);
    if !(0..=4).contains(&given_mode) {
        return Err(part_reader.refuse_value(1, "be between 0 and 4 (inclusive)"));
    }
    let text_bytes = part_reader.read_text(0);
    if given_mode > 2 {
        let used_set = ByteSet::create_set(text_bytes);
        let listed_set = match given_mode {
            3 => used_set,
            _ => used_set.flip_set(),
        };
        let mut listed_bytes = [MaybeUninit::uninit(); 256];
        let mut listed_count = 0;
        for (listed_place, listed_byte) in listed_bytes.iter_mut().zip(listed_set.list_bytes()) {
            listed_place.write(listed_byte);
            listed_count += 1;
        }
        // Safety: that many were written.
        let listed_bytes = unsafe {
            core::slice::from_raw_parts(listed_bytes.as_ptr().cast::<u8>(), listed_count)
        };
        return give_text(Some(listed_bytes), make_text).ok_or_else(fail_text);
    }
    let mut byte_counts = [0u32; 256];
    for &text_byte in text_bytes {
        let byte_count = &mut byte_counts[usize::from(text_byte)];
        *byte_count = byte_count.wrapping_add(1);
    }
    let mut count_list = ArrayValue::create_empty();
    for (listed_byte, &byte_count) in (0..).zip(&byte_counts) {
        if given_mode != 0 && (byte_count == 0) != (given_mode == 2) {
            continue;
        }
        // PHP counts in 32 bits, which can be below zero.
        count_list
            .set_item(
                ArrayKey::WholeNumber(listed_byte),
                || None,
                ItemValue::create_integer(i64::from(byte_count as i32)),
            )
            .map_err(|_| fail_text())?;
    }
    Ok(ItemValue::create_array(count_list))
}

/// A string with a part of it replaced.
fn join_replaced(
    text_bytes: &[u8],
    replacing_bytes: &[u8],
    (start_offset, cut_length): (usize, usize),
) -> GivenItem {
    let mut text_maker = TextMaker::create_maker();
    text_maker.push_bytes(&text_bytes[..start_offset]);
    text_maker.push_bytes(replacing_bytes);
    text_maker.push_bytes(&text_bytes[start_offset + cut_length..]);
    text_maker.finish_text()
}

/// The elements of an array that is given, one for each string, or the one
/// value there is for all.
enum PartList<'value> {
    ListedItems(ArrayView<'value>, Option<usize>),
    OneValue(ValueView<'value>),
}

impl<'value> PartList<'value> {
    fn create_list(value_view: ValueView<'value>) -> PartList<'value> {
        match value_view {
            ValueView::ArrayItems(array_view) => {
                PartList::ListedItems(array_view, array_view.find_next_place(0))
            }
            _ => PartList::OneValue(value_view),
        }
    }

    /// The next value; `None` after the last of an array.
    fn take_next(&mut self) -> Option<ValueView<'value>> {
        match self {
            PartList::ListedItems(array_view, next_place) => {
                let place_index = (*next_place)?;
                *next_place = array_view.find_next_place(place_index + 1);
                array_view
                    .find_place_value(place_index)
                    .map(|listed_item| listed_item.view_value())
            }
            PartList::OneValue(value_view) => Some(*value_view),
        }
    }
}

/// An element made a string; PHP throws for a closure.
pub(crate) fn convert_element<'text>(
    element_view: ValueView<'text>,
    value_buffer: &'text mut ValueBuffer,
    notice_list: &NoticeList,
) -> Result<&'text [u8], FunctionFailure<'static>> {
    if let ValueView::ClosureItem(_) = element_view {
        return Err(FunctionFailure::ClosureText);
    }
    Ok(format_value(element_view, value_buffer, notice_list))
}

/// `substr_replace` with an array among its values: of each string of an
/// array, or of one with the first replacement of an array.
pub(crate) fn replace_parts(
    part_views: &PartViews<'_>,
    notice_list: &NoticeList,
    give_notices: &mut dyn FnMut(&NoticeList),
) -> GivenItem {
    let part_reader = PartReader {
        own_function: &find_part_function(REPLACE_PART_FUNCTION).own_function,
        part_views,
    };
    let mut replacing_list = PartList::create_list(part_views[1]);
    let ValueView::ArrayItems(text_list) = part_views[0] else {
        for argument_index in [2, 3] {
            if let ValueView::ArrayItems(_) = part_views[argument_index] {
                return Err(FunctionFailure::TextCall(TextCallFailure::TypeRule(
                    part_reader.find_spot(argument_index),
                    "cannot be an array when working on a single string",
                )));
            }
        }
        let text_bytes = part_reader.read_text(0);
        let mut value_buffer = ValueBuffer::default();
        let replacing_view = replacing_list
            .take_next()
            .unwrap_or(ValueView::TextBytes(b""));
        let replacing_bytes = convert_element(replacing_view, &mut value_buffer, notice_list)?;
        return join_replaced(
            text_bytes,
            replacing_bytes,
            find_part(
                text_bytes.len(),
                part_reader.read_number(2),
                part_reader.find_number(3),
            ),
        );
    };
    let mut offset_list = PartList::create_list(part_views[2]);
    let mut length_list = PartList::create_list(part_views[3]);
    let mut made_list = ArrayValue::create_empty();
    let mut next_place = text_list.find_next_place(0);
    let find_whole = |element_view: ValueView<'_>| match element_view {
        ValueView::IntegerNumber(whole_number) => whole_number,
        _ => match cast_value(CastKind::IntegerNumber, element_view, notice_list) {
            Some(ValueView::IntegerNumber(whole_number)) => whole_number,
            _ => 0,
        },
    };
    while let Some(place_index) = next_place {
        next_place = text_list.find_next_place(place_index + 1);
        let Some(text_item) = text_list.find_place_value(place_index) else {
            continue;
        };
        let mut give_waiting = || {
            if notice_list.has_notices() {
                give_notices(notice_list);
            }
        };
        let mut text_buffer = ValueBuffer::default();
        let text_bytes = convert_element(text_item.view_value(), &mut text_buffer, notice_list)?;
        let given_offset = offset_list.take_next().map_or(0, find_whole);
        // `null` alone, or none left in an array: to the end.
        let given_length = match (&mut length_list, part_views[3]) {
            (_, ValueView::NullValue) => None,
            (length_list, _) => length_list.take_next().map(find_whole),
        };
        give_waiting();
        let mut replacing_buffer = ValueBuffer::default();
        let replacing_bytes = match replacing_list.take_next() {
            Some(element_view) => {
                convert_element(element_view, &mut replacing_buffer, notice_list)?
            }
            None => b"",
        };
        give_waiting();
        let made_item = join_replaced(
            text_bytes,
            replacing_bytes,
            find_part(text_bytes.len(), given_offset, given_length),
        )?;
        let array_key = text_list.find_place_key(place_index);
        made_list
            .set_item(
                array_key,
                || match array_key {
                    ArrayKey::TextKey(key_bytes) => create_text_key(key_bytes),
                    ArrayKey::WholeNumber(_) => None,
                },
                made_item,
            )
            .map_err(|_| fail_text())?;
    }
    Ok(ItemValue::create_array(made_list))
}

/// `version_compare`.
fn compare_versions(part_reader: &PartReader<'_, '_>) -> GivenItem {
    let [first_version, second_version] = [0, 1].map(|index| part_reader.read_text(index));
    let version_order = match order_plain_versions(first_version, second_version) {
        Some(version_order) => version_order,
        None => order_versions(first_version, second_version)?,
    };
    let Some(operator_bytes) = part_reader.find_text(2) else {
        return Ok(ItemValue::create_integer(version_order));
    };
    Ok(ItemValue::create_boolean(match operator_bytes {
        b"<" | b"lt" => version_order < 0,
        b"<=" | b"le" => version_order <= 0,
        b">" | b"gt" => version_order > 0,
        b">=" | b"ge" => version_order >= 0,
        b"==" | b"=" | b"eq" => version_order == 0,
        b"!=" | b"<>" | b"ne" => version_order != 0,
        _ => return Err(part_reader.refuse_value(2, "be a valid comparison operator")),
    }))
}

/// What a version is compared with where the other has a part more.
const NUMBER_FORM: &[u8] = b"#N#";

/// The next part of a version of digits, letters and the bytes that part
/// them, taken from its start: a run of digits, or one of letters. It is
/// empty at the version's end; `None` for any other byte.
#[inline(always)]
fn take_plain_part<'version>(left_version: &mut &'version [u8]) -> Option<&'version [u8]> {
    let version_bytes = *left_version;
    let separator_count = version_bytes
        .iter()
        .take_while(|version_byte| matches!(version_byte, b'.' | b'-' | b'_' | b'+'))
        .count();
    let version_bytes = &version_bytes[separator_count..];
    let Some(first_byte) = version_bytes.first() else {
        *left_version = b"";
        return Some(b"");
    };
    let part_length = if first_byte.is_ascii_digit() {
        version_bytes
            .iter()
            .take_while(|version_byte| version_byte.is_ascii_digit())
            .count()
    } else {
        version_bytes
            .iter()
            .take_while(|version_byte| version_byte.is_ascii_alphabetic())
            .count()
    };
    if part_length == 0 {
        return None;
    }
    let (version_part, rest_version) = version_bytes.split_at(part_length);
    *left_version = rest_version;
    Some(version_part)
}

/// [`order_versions`] of two usual ones, with no string made: `None` for a
/// byte that is no usual one before the order is known.
fn order_plain_versions(first_version: &[u8], second_version: &[u8]) -> Option<i64> {
    let mut left_versions = [first_version, second_version];
    if !left_versions
        .iter()
        .all(|left_version| left_version.first().is_some_and(u8::is_ascii_alphanumeric))
    {
        return None;
    }
    loop {
        let [first_left, second_left] = &mut left_versions;
        let first_part = take_plain_part(first_left)?;
        let second_part = take_plain_part(second_left)?;
        let (left_part, version_sign) = match (first_part, second_part) {
            (b"", b"") => return Some(0),
            (left_part, b"") => (left_part, 1),
            (b"", left_part) => (left_part, -1),
            _ => {
                let part_order = order_parts(first_part, second_part);
                if part_order != 0 {
                    return Some(part_order);
                }
                continue;
            }
        };
        // One more number is a later version; a name is compared with one.
        return Some(if left_part[0].is_ascii_digit() {
            version_sign
        } else {
            version_sign * order_parts(left_part, NUMBER_FORM)
        });
    }
}

/// -1, 0 or 1 for two versions, each up to its first zero byte. (PHP's
/// `php_version_compare`.)
fn order_versions(
    first_version: &[u8],
    second_version: &[u8],
) -> Result<i64, FunctionFailure<'static>> {
    let [first_version, second_version] = [first_version, second_version].map(|version_bytes| {
        version_bytes
            .split(|&version_byte| version_byte == 0)
            .next()
            .unwrap_or_default()
    });
    if first_version.is_empty() || second_version.is_empty() {
        return Ok(first_version.len().cmp(&second_version.len()) as i64);
    }
    let [first_item, second_item] = [
        split_version(first_version)?,
        split_version(second_version)?,
    ];
    let mut left_versions =
        [&first_item, &second_item].map(|version_item| match version_item.view_value() {
            ValueView::TextBytes(version_bytes) => Some(version_bytes),
            _ => None,
        });
    loop {
        // One with nothing after its last point is as one that is empty.
        while let [Some(first_left), Some(second_left)] = left_versions
            && !first_left.is_empty()
            && !second_left.is_empty()
        {
            let (first_part, first_rest) = split_part(first_left);
            let (second_part, second_rest) = split_part(second_left);
            let part_order = order_parts(first_part, second_part);
            if part_order != 0 {
                return Ok(part_order);
            }
            left_versions = [first_rest, second_rest];
        }
        let (left_version, version_sign) = match left_versions {
            [Some(first_left), _] => (first_left, 1),
            [None, Some(second_left)] => (second_left, -1),
            [None, None] => return Ok(0),
        };
        if left_version.first().is_some_and(u8::is_ascii_digit) {
            return Ok(version_sign);
        }
        // PHP compares the rest with a number then, as two versions: one
        // that is empty is before any.
        if left_version.is_empty() {
            return Ok(-version_sign);
        }
        left_versions = match version_sign {
            1 => [Some(left_version), Some(NUMBER_FORM)],
            _ => [Some(NUMBER_FORM), Some(left_version)],
        };
    }
}

/// A version with a point between its parts, letters and digits being
/// parts of their own. (PHP's `php_canonicalize_version`.)
fn split_version(version_bytes: &[u8]) -> GivenItem {
    let mut text_maker = TextMaker::create_maker();
    if version_bytes[0] == b'#' {
        text_maker.push_bytes(version_bytes);
        return text_maker.finish_text();
    }
    let mut last_byte = version_bytes[0];
    // A point waits: one at the end is left out.
    let mut has_point = last_byte == b'.';
    if !has_point {
        text_maker.push_byte(last_byte);
    }
    for &version_byte in &version_bytes[1..] {
        let is_letter = |tested_byte: u8| !tested_byte.is_ascii_digit() && tested_byte != b'.';
        let changes_kind = is_letter(last_byte) && version_byte.is_ascii_digit()
            || last_byte.is_ascii_digit() && is_letter(version_byte);
        let is_special = matches!(version_byte, b'-' | b'_' | b'+');
        let is_written = !is_special && (changes_kind || version_byte.is_ascii_alphanumeric());
        has_point |= changes_kind || !is_written;
        if is_written {
            if core::mem::take(&mut has_point) {
                text_maker.push_byte(b'.');
            }
            text_maker.push_byte(version_byte);
        }
        last_byte = version_byte;
    }
    text_maker.finish_text()
}

/// The first part of a version, and what is after its point if there is
/// one.
fn split_part(version_bytes: &[u8]) -> (&[u8], Option<&[u8]>) {
    match find_first::<false>(version_bytes, b".") {
        Some(point_place) => (
            &version_bytes[..point_place],
            Some(&version_bytes[point_place + 1..]),
        ),
        None => (version_bytes, None),
    }
}

fn order_parts(first_part: &[u8], second_part: &[u8]) -> i64 {
    let starts_whole = |part_bytes: &[u8]| part_bytes.first().is_some_and(u8::is_ascii_digit);
    let read_whole = |part_bytes: &[u8]| {
        part_bytes
            .iter()
            .take_while(|part_byte| part_byte.is_ascii_digit())
            .fold(0i64, |whole_number, part_byte| {
                whole_number
                    .saturating_mul(10)
                    .saturating_add(i64::from(part_byte - b'0'))
            })
    };
    match (starts_whole(first_part), starts_whole(second_part)) {
        (true, true) => read_whole(first_part).cmp(&read_whole(second_part)) as i64,
        (is_first, is_second) => {
            let find_order = |part_bytes: &[u8], is_whole: bool| {
                find_form_order(if is_whole { NUMBER_FORM } else { part_bytes })
            };
            (find_order(first_part, is_first) - find_order(second_part, is_second)).signum()
        }
    }
}

/// Where a part that is no number is among PHP's: `dev` is before `alpha`,
/// a number before `pl`, and any other before all.
fn find_form_order(part_bytes: &[u8]) -> i64 {
    const FORM_ITEMS: [(&[u8], i64); 10] = [
        (b"dev", 0),
        (b"alpha", 1),
        (b"a", 1),
        (b"beta", 2),
        (b"b", 2),
        (b"RC", 3),
        (b"rc", 3),
        (b"#", 4),
        (b"pl", 5),
        (b"p", 5),
    ];
    FORM_ITEMS
        .iter()
        .find(|(form_name, _)| part_bytes.starts_with(form_name))
        .map_or(-1, |&(_, form_order)| form_order)
}
