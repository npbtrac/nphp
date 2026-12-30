//! PHP's functions that print a value or make a string from a format
//! (epic 20, story 2), and the way to those that look at a string
//! (`text_parts.rs`, story 3), written once for both modes: interpreter mode calls
//! them from `script_interpreter.rs`, compiled programs carry them in a
//! piece of the runtime of their own (`runtime/texts_runtime.rs`), and only
//! when the script can call one.
//!
//! [`TEXT_FUNCTION_ITEMS`] says how many values each takes and names its
//! parameters; [`call_text_function`] does the call. What it prints comes
//! after its warnings, as in PHP: nothing is printed before a value that
//! can warn was converted.

use crate::array_items::{ItemValue, KeyBlock};
use crate::own_arguments::{ANY_COUNT, ArgumentReader, OwnCall, OwnFunction};
use crate::php_messages::{NoticeList, TextNotice, ValueNotice};
use crate::text_formats::{FormatValues, format_number, format_values, list_whole_values};
use crate::text_maker::TextMaker;
use crate::text_parts::{
    MOST_PARTS, PartKind, convert_arguments, find_part_function, find_part_kinds, replace_parts,
    run_part,
};
use crate::text_scans::scan_text;
use crate::value_printers::{PrintForm, print_value};
use crate::value_rules::*;

/// What takes PHP's warnings, each time there are any.
pub(crate) type GiveNotices<'give> = &'give mut dyn FnMut(&NoticeList);

/// Where a call's warnings go, and what it prints.
pub(crate) trait CallOutlet {
    fn give_notices(&mut self, notice_list: &NoticeList);
    /// Prints bytes after the messages that were given.
    fn print_bytes(&mut self, printed_bytes: &[u8]);
}

/// The functions, in the order of their numbers down from
/// [`FIRST_TEXT_FUNCTION`].
const TEXT_FUNCTION_ITEMS: [OwnFunction; 10] = [
    OwnFunction::create_item("var_dump", 1, ANY_COUNT, &["value", "values"]),
    OwnFunction::create_item("print_r", 1, 2, &["value", "return"]),
    OwnFunction::create_item("var_export", 1, 2, &["value", "return"]),
    OwnFunction::create_item("printf", 1, ANY_COUNT, &["format", "values"]),
    OwnFunction::create_item("sprintf", 1, ANY_COUNT, &["format", "values"]),
    OwnFunction::create_item("vprintf", 2, 2, &["format", "values"]),
    OwnFunction::create_item("vsprintf", 2, 2, &["format", "values"]),
    OwnFunction::create_item(
        "number_format",
        1,
        4,
        &[
            "num",
            "decimals",
            "decimal_separator",
            "thousands_separator",
        ],
    ),
    OwnFunction::create_item("sscanf", 2, ANY_COUNT, &["string", "format", "vars"]),
    OwnFunction::create_item("sscanf", 3, 3, &["string", "format", "vars"]),
];

type GivenItem = Result<ItemValue, FunctionFailure<'static>>;

/// The call of a function that prints or formats: what it gives, or the
/// error PHP throws.
#[inline(never)]
pub(crate) fn call_text_function<'value>(
    text_call: OwnCall,
    read_argument: &dyn Fn(u32) -> ValueView<'value>,
    call_outlet: &mut dyn CallOutlet,
) -> GivenItem {
    let notice_list = NoticeList::default();
    let own_function = find_function_item(text_call.function_number);
    // Written as a call, that one is another function (`create_text_scan`).
    if text_call.function_number == SCAN_TEXT_FUNCTION && text_call.argument_count > 2 {
        return Err(FunctionFailure::MissingForm(
            "sscanf() with variables, called by a name found while the script runs,",
        ));
    }
    // PHP refuses anything but a variable there before it counts the values.
    let read_count = text_call
        .argument_count
        .min(u32::from(own_function.most_count));
    if find_pair_number(text_call.function_number, read_count as usize).is_some() {
        return Err(FunctionFailure::MissingForm(
            match text_call.function_number {
                COUNT_ALIKE_FUNCTION => "similar_text() with a variable for the percentage,",
                _ => "str_replace() with a variable for the count,",
            },
        ));
    }
    // Asked first with how many variables there are alone, for what
    // `quick_texts.rs` reads: `null` has the call ask again.
    if text_call.function_number == SCAN_VARIABLES_FUNCTION
        && matches!(read_argument(2), ValueView::IntegerNumber(_))
    {
        return Ok(ItemValue::NULL_VALUE);
    }
    own_function.check_count(text_call.argument_count)?;
    let argument_reader = ArgumentReader {
        own_function,
        argument_count: text_call.argument_count,
        is_strict: text_call.is_strict,
        read_argument,
        notice_list: &notice_list,
    };
    if is_part_function(text_call.function_number) {
        return call_part(text_call.function_number, &argument_reader, call_outlet);
    }
    let given_item = match text_call.function_number {
        DUMP_VALUE_FUNCTION => {
            return dump_values(&argument_reader, call_outlet);
        }
        PRINT_VALUE_FUNCTION | EXPORT_VALUE_FUNCTION => {
            show_value(text_call.function_number, &argument_reader, call_outlet)
        }
        FORMAT_NUMBER_FUNCTION => format_number(&argument_reader),
        SCAN_TEXT_FUNCTION | SCAN_VARIABLES_FUNCTION => scan_argument(&argument_reader),
        function_number => format_arguments(function_number, &argument_reader, call_outlet),
    };
    if notice_list.has_notices() {
        call_outlet.give_notices(&notice_list);
    }
    let given_item = given_item?;
    // `printf` and `vprintf` print their string, and give how long it is.
    if matches!(
        text_call.function_number,
        PRINT_FORMAT_FUNCTION | PRINT_LIST_FUNCTION
    ) && let ValueView::TextBytes(made_bytes) = given_item.view_value()
    {
        call_outlet.print_bytes(made_bytes);
        return Ok(ItemValue::create_integer(made_bytes.len() as i64));
    }
    Ok(given_item)
}

/// A function of `text_parts.rs`.
#[inline(never)]
fn call_part<'value>(
    function_number: i64,
    argument_reader: &ArgumentReader<'_, impl Fn(u32) -> ValueView<'value>>,
    call_outlet: &mut dyn CallOutlet,
) -> GivenItem {
    let notice_list = argument_reader.notice_list;
    let mut give_notices = |notice_list: &NoticeList| call_outlet.give_notices(notice_list);
    let mut value_buffers = [ValueBuffer::default(); MOST_PARTS];
    let part_views = convert_arguments(
        find_part_kinds(function_number, argument_reader.argument_count),
        argument_reader,
        &mut value_buffers,
        &mut give_notices,
    )?;
    let has_array = part_views
        .iter()
        .any(|part_view| matches!(part_view, ValueView::ArrayItems(_)));
    let is_change = is_change_function(find_part_number(function_number));
    let given_item = if has_array && !is_change {
        replace_parts(&part_views, notice_list, &mut give_notices)
    } else {
        run_part(
            function_number,
            &part_views,
            notice_list,
            &mut give_notices,
            &mut |made_bytes| KeyBlock::copy_bytes(made_bytes).map(ItemValue::create_text),
        )
    };
    if notice_list.has_notices() {
        give_notices(notice_list);
    }
    given_item
}

/// Whether a function that prints or formats takes `argument_count`
/// values; `false` for any other function. (It reads and compiles code, so in the
/// piece for `eval` it is no late code.)
#[allow(dead_code)]
#[cfg_attr(nphp_shares_writers, unsafe(link_section = ".text.takes_text_count"))]
#[inline(never)]
pub(crate) fn takes_text_count(function_number: i64, argument_count: u32) -> bool {
    is_text_function(function_number)
        // With variables, that call is another one.
        && find_pair_number(function_number, argument_count as usize).is_none()
        && !(function_number == SCAN_TEXT_FUNCTION && argument_count > 2)
        && find_function_item(function_number)
            .check_count(argument_count)
            .is_ok()
}

/// How many values a stack trace shows of a call, and one of them: what the
/// variables of `sscanf` have is in an array.
#[cold]
pub(crate) fn count_shown_values<'value>(
    text_call: OwnCall,
    read_argument: &dyn Fn(u32) -> ValueView<'value>,
) -> u32 {
    match text_call.function_number {
        SCAN_VARIABLES_FUNCTION => match read_argument(2) {
            ValueView::ArrayItems(kept_values) => 2 + kept_values.count_elements() as u32,
            _ => 2,
        },
        _ => text_call.argument_count,
    }
}

/// See [`count_shown_values`].
#[cold]
pub(crate) fn read_shown_value<'value>(
    text_call: OwnCall,
    argument_index: u32,
    read_argument: &dyn Fn(u32) -> ValueView<'value>,
) -> ValueView<'value> {
    if text_call.function_number == SCAN_VARIABLES_FUNCTION && argument_index > 1 {
        return match read_argument(2) {
            ValueView::ArrayItems(kept_values) => kept_values
                .find_place_value(argument_index as usize - 2)
                .map_or(ValueView::NullValue, |kept_item| kept_item.view_value()),
            _ => ValueView::NullValue,
        };
    }
    read_argument(argument_index)
}

/// A value of a call that failed, as a stack trace shows it: PHP converts
/// a value for a parameter that takes a string or a number where it is.
/// `None` when it is shown as given.
#[cold]
pub(crate) fn convert_shown_text<'text>(
    (function_number, shown_count): (i64, u32),
    function_failure: &FunctionFailure<'_>,
    argument_index: u32,
    (value_view, value_buffer): (ValueView<'text>, &'text mut ValueBuffer),
) -> Option<ValueView<'text>> {
    let was_converted = match function_failure {
        FunctionFailure::WrongCount(..) => false,
        // The values before the refused one.
        FunctionFailure::WrongType(argument_spot, ..) => {
            argument_index + 1 < u32::from(argument_spot.argument_number)
        }
        _ => true,
    };
    if !was_converted {
        return None;
    }
    let notice_list = NoticeList::default();
    if is_part_function(function_number) {
        // An instruction of PHP's has them as they were given.
        if is_named_part(function_number) {
            return None;
        }
        // One is made another string only where it takes no array.
        return match find_part_kinds(function_number, shown_count).get(argument_index as usize)? {
            PartKind::MaybeText | PartKind::MaybeTextList if value_view == ValueView::NullValue => {
                None
            }
            PartKind::PlainText
            | PartKind::MaybeText
            | PartKind::TextList
            | PartKind::MaybeTextList
            | PartKind::TextOfList
            | PartKind::TextOfMaybe => match value_view {
                ValueView::ArrayItems(_) | ValueView::ClosureItem(_) => None,
                _ => show_as_text(value_view, value_buffer, &notice_list),
            },
            _ => None,
        };
    }
    match (function_number, argument_index) {
        (FORMAT_NUMBER_FUNCTION, 0) => match value_view {
            ValueView::TextBytes(text_bytes) => {
                Some(match parse_numeric_text(text_bytes).find_number() {
                    NumberValue::IntegerNumber(whole_number) => {
                        ValueView::IntegerNumber(whole_number)
                    }
                    NumberValue::FloatNumber(float_number) => ValueView::FloatNumber(float_number),
                })
            }
            ValueView::NullValue | ValueView::BooleanValue(_) => {
                cast_value(CastKind::IntegerNumber, value_view, &notice_list)
            }
            _ => None,
        },
        (FORMAT_NUMBER_FUNCTION, 2 | 3) if value_view == ValueView::NullValue => None,
        (FORMAT_NUMBER_FUNCTION, 2 | 3)
        | (
            PRINT_FORMAT_FUNCTION
            | FORMAT_TEXT_FUNCTION
            | PRINT_LIST_FUNCTION
            | FORMAT_LIST_FUNCTION,
            0,
        )
        | (SCAN_TEXT_FUNCTION | SCAN_VARIABLES_FUNCTION, 0 | 1) => {
            show_as_text(value_view, value_buffer, &notice_list)
        }
        _ => None,
    }
}

/// A value as a string, unless it is one.
fn show_as_text<'text>(
    value_view: ValueView<'text>,
    value_buffer: &'text mut ValueBuffer,
    notice_list: &NoticeList,
) -> Option<ValueView<'text>> {
    match value_view {
        ValueView::TextBytes(_) => None,
        _ => Some(ValueView::TextBytes(format_value(
            value_view,
            value_buffer,
            notice_list,
        ))),
    }
}

#[inline(always)]
fn find_function_item(function_number: i64) -> &'static OwnFunction {
    if is_part_function(function_number) {
        return &find_part_function(function_number).own_function;
    }
    &TEXT_FUNCTION_ITEMS[(FIRST_TEXT_FUNCTION - function_number) as usize]
}

/// `var_dump`: each value printed as it is walked.
fn dump_values<'value>(
    argument_reader: &ArgumentReader<'_, impl Fn(u32) -> ValueView<'value>>,
    call_outlet: &mut dyn CallOutlet,
) -> GivenItem {
    let mut print_bytes = |printed_bytes: &[u8]| call_outlet.print_bytes(printed_bytes);
    let mut text_maker = TextMaker::create_printer(&mut print_bytes);
    for argument_index in 0..argument_reader.argument_count {
        let value_view = (argument_reader.read_argument)(argument_index);
        print_value(&mut text_maker, PrintForm::TypedValue, value_view, || {})?;
    }
    text_maker.finish_output();
    Ok(ItemValue::NULL_VALUE)
}

/// `print_r` and `var_export`.
fn show_value<'value>(
    function_number: i64,
    argument_reader: &ArgumentReader<'_, impl Fn(u32) -> ValueView<'value>>,
    call_outlet: &mut dyn CallOutlet,
) -> GivenItem {
    let gives_text = argument_reader.argument_count > 1 && argument_reader.find_boolean(1)?;
    let is_export = function_number == EXPORT_VALUE_FUNCTION;
    let print_form = if is_export {
        PrintForm::ScriptCode
    } else {
        PrintForm::PlainText
    };
    let mut text_maker = TextMaker::create_maker();
    print_value(
        &mut text_maker,
        print_form,
        (argument_reader.read_argument)(0),
        || {
            if is_export {
                let notice_list = NoticeList::default();
                notice_list.add_notice(ValueNotice::TextCall(TextNotice::CircularValue));
                call_outlet.give_notices(&notice_list);
            }
        },
    )?;
    let made_item = text_maker.finish_text()?;
    if gives_text {
        return Ok(made_item);
    }
    if argument_reader.notice_list.has_notices() {
        call_outlet.give_notices(argument_reader.notice_list);
    }
    if let ValueView::TextBytes(made_bytes) = made_item.view_value() {
        call_outlet.print_bytes(made_bytes);
    }
    Ok(if is_export {
        ItemValue::NULL_VALUE
    } else {
        ItemValue::create_boolean(true)
    })
}

/// `sprintf` and those like it: the string.
fn format_arguments<'value>(
    function_number: i64,
    argument_reader: &ArgumentReader<'_, impl Fn(u32) -> ValueView<'value>>,
    call_outlet: &mut dyn CallOutlet,
) -> GivenItem {
    let mut format_buffer = ValueBuffer::default();
    let format_bytes = argument_reader.find_text(0, &mut format_buffer)?;
    let mut text_maker = TextMaker::create_maker();
    let whole_values;
    // Its values may live as long as the list here only.
    let read_value = |argument_index: u32| (argument_reader.read_argument)(argument_index);
    let (listed_values, added_count) =
        if matches!(function_number, PRINT_LIST_FUNCTION | FORMAT_LIST_FUNCTION) {
            whole_values = list_whole_values(argument_reader.find_array(1)?)?;
            (FormatValues::ListValues(whole_values.find_view()), None)
        } else {
            let value_count = argument_reader.argument_count - 1;
            (FormatValues::CallValues(&read_value, value_count), Some(1))
        };
    let mut give_notices = |notice_list: &NoticeList| call_outlet.give_notices(notice_list);
    if argument_reader.notice_list.has_notices() {
        give_notices(argument_reader.notice_list);
    }
    format_values(
        &mut text_maker,
        format_bytes,
        listed_values,
        (argument_reader.own_function.function_name, added_count),
        &mut give_notices,
    )?;
    text_maker.finish_text()
}

/// `sscanf`: a call with variables has their count as its last value.
fn scan_argument<'value>(
    argument_reader: &ArgumentReader<'_, impl Fn(u32) -> ValueView<'value>>,
) -> GivenItem {
    let mut text_buffer = ValueBuffer::default();
    let text_bytes = argument_reader.find_text(0, &mut text_buffer)?;
    let mut format_buffer = ValueBuffer::default();
    let format_bytes = argument_reader.find_text(1, &mut format_buffer)?;
    let kept_values = match argument_reader.argument_count {
        3 => match (argument_reader.read_argument)(2) {
            ValueView::ArrayItems(kept_values) => Some(kept_values),
            _ => None,
        },
        _ => None,
    };
    scan_text(text_bytes, format_bytes, kept_values)
}
