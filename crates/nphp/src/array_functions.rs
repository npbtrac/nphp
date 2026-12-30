//! PHP's functions on arrays (epic 21), written once for both modes:
//! interpreter mode calls them from `script_interpreter.rs`, compiled
//! programs carry them in a piece of the runtime of their own
//! (`runtime/arrays_runtime.rs`), and only when the script can call one.
//!
//! They look at their values where they are: no array is copied to be
//! searched. [`ARRAY_FUNCTION_ITEMS`] says how many values each takes and
//! names its parameters; [`call_array_function`] does the call, with PHP's
//! conversions, warnings and errors.

#[allow(unused_imports)]
use crate::array_blocks::RUN_STEP;
use crate::array_blocks::{ArrayKey, ArrayValue, ArrayView, ListFiller};
use crate::array_builders::CopyItem;
#[cfg(not(nphp_borrows_lists))]
use crate::array_builders::{build_array, change_copy};
use crate::array_items::{ItemValue, create_text_key};
#[cfg(nphp_borrows_lists)]
use crate::late_code::{build_late_array as build_array, change_late_copy as change_copy};
use crate::own_arguments::{ANY_COUNT, ArgumentReader, OwnCall, OwnFunction};
use crate::php_messages::{ArrayNotice, NoticeList, ValueNotice};
use crate::random_source::RandomSource;
use crate::seeded_source::{is_seeded, pick_within, use_seeded};
#[allow(unused_imports)]
use crate::value_rules::float_power::has_fused_path;
use crate::value_rules::*;

/// How many bits [`pick_places`] keeps with no memory asked for: the
/// places of an array of so many elements.
const PLACE_WORD_COUNT: usize = 16;
/// PHP's warning for `array_key_exists(null, $array)`.
const NULL_KEY_NOTICE: &str = "Using null as the key parameter for array_key_exists() is deprecated, use an empty string instead";

/// The functions, in the order of their numbers down from
/// [`FIRST_ARRAY_FUNCTION`].
const ARRAY_FUNCTION_ITEMS: [OwnFunction; 36] = [
    OwnFunction::create_item("in_array", 2, 3, &["needle", "haystack", "strict"]),
    OwnFunction::create_item("array_search", 2, 3, &["needle", "haystack", "strict"]),
    OwnFunction::create_item("array_key_exists", 2, 2, &["key", "array"]),
    OwnFunction::create_item("key_exists", 2, 2, &["key", "array"]),
    OwnFunction::create_item("array_keys", 1, 3, &["array", "filter_value", "strict"]),
    OwnFunction::create_item("array_values", 1, 1, &["array"]),
    OwnFunction::create_item("array_key_first", 1, 1, &["array"]),
    OwnFunction::create_item("array_key_last", 1, 1, &["array"]),
    OwnFunction::create_item("array_first", 1, 1, &["array"]),
    OwnFunction::create_item("array_last", 1, 1, &["array"]),
    OwnFunction::create_item("array_is_list", 1, 1, &["array"]),
    OwnFunction::create_item("array_count_values", 1, 1, &["array"]),
    OwnFunction::create_item("array_sum", 1, 1, &["array"]),
    OwnFunction::create_item("array_product", 1, 1, &["array"]),
    OwnFunction::create_item("array_column", 2, 3, &["array", "column_key", "index_key"]),
    OwnFunction::create_item("array_rand", 1, 2, &["array", "num"]),
    OwnFunction::create_item("range", 2, 3, &["start", "end", "step"]),
    OwnFunction::create_item("array_merge", 0, ANY_COUNT, &[]),
    OwnFunction::create_item("array_merge_recursive", 0, ANY_COUNT, &[]),
    OwnFunction::create_item("array_replace", 1, ANY_COUNT, &["array"]),
    OwnFunction::create_item("array_replace_recursive", 1, ANY_COUNT, &["array"]),
    OwnFunction::create_item("array_combine", 2, 2, &["keys", "values"]),
    OwnFunction::create_item("array_fill", 3, 3, &["start_index", "count", "value"]),
    OwnFunction::create_item("array_fill_keys", 2, 2, &["keys", "value"]),
    OwnFunction::create_item("array_pad", 3, 3, &["array", "length", "value"]),
    OwnFunction::create_item("array_flip", 1, 1, &["array"]),
    OwnFunction::create_item(
        "array_slice",
        2,
        4,
        &["array", "offset", "length", "preserve_keys"],
    ),
    OwnFunction::create_item("array_chunk", 2, 3, &["array", "length", "preserve_keys"]),
    OwnFunction::create_item("array_reverse", 1, 2, &["array", "preserve_keys"]),
    OwnFunction::create_item("array_unique", 1, 2, &["array", "flags"]),
    OwnFunction::create_item("array_change_key_case", 1, 2, &["array", "case"]),
    OwnFunction::create_item("array_push", 1, ANY_COUNT, &["array"]),
    OwnFunction::create_item("array_pop", 1, 1, &["array"]),
    OwnFunction::create_item("array_shift", 1, 1, &["array"]),
    OwnFunction::create_item("array_unshift", 1, ANY_COUNT, &["array"]),
    OwnFunction::create_item(
        "array_splice",
        2,
        4,
        &["array", "offset", "length", "replacement"],
    ),
];

/// A call of an array function.
pub type ArrayCall = OwnCall;

pub type GivenItem = Result<ItemValue, FunctionFailure<'static>>;

/// What an end of `range` can be taken as.
#[derive(Clone, Copy, PartialEq)]
enum EndKind {
    WholeNumber,
    FloatNumber,
    /// A string that is no number: its first byte.
    TextByte,
    /// A digit in a string, which can be both.
    DigitByte,
}

/// An end of `range`, or its step.
#[derive(Clone, Copy)]
struct RangeEnd {
    end_kind: EndKind,
    whole_number: i64,
    float_number: f64,
    first_byte: u8,
}

impl RangeEnd {
    fn create_number(number_value: NumberValue) -> RangeEnd {
        let (end_kind, whole_number) = match number_value {
            NumberValue::IntegerNumber(whole_number) => (EndKind::WholeNumber, whole_number),
            NumberValue::FloatNumber(_) => (EndKind::FloatNumber, 0),
        };
        RangeEnd {
            end_kind,
            whole_number,
            float_number: number_value.convert_to_float(),
            first_byte: 0,
        }
    }

    fn is_text(self) -> bool {
        matches!(self.end_kind, EndKind::TextByte | EndKind::DigitByte)
    }
}

/// The call of an array function: what it gives, or the error PHP throws.
/// PHP's warnings go through `give_notices`, each time there are any: a
/// function may give one for each element. (One copy of the functions'
/// code for every way a call holds its values: `quick_arrays.rs` does the
/// calls that must be fast.)
#[inline(never)]
pub fn call_array_function<'value>(
    array_call: ArrayCall,
    read_argument: &dyn Fn(u32) -> ValueView<'value>,
    copy_item: CopyItem<'_>,
    random_source: &mut RandomSource,
    give_notices: &mut dyn FnMut(&NoticeList),
) -> GivenItem {
    let notice_list = NoticeList::default();
    let own_function = find_function_item(array_call.function_number);
    own_function.check_count(array_call.argument_count)?;
    let argument_reader = ArgumentReader {
        own_function,
        argument_count: array_call.argument_count,
        is_strict: array_call.is_strict,
        read_argument,
        notice_list: &notice_list,
    };
    if is_changing_function(array_call.function_number) {
        return change_copy(array_call, read_argument, copy_item, give_notices);
    }
    let given_item = run_array_function(
        array_call.function_number,
        &argument_reader,
        copy_item,
        random_source,
        give_notices,
    );
    if notice_list.has_notices() {
        give_notices(&notice_list);
    }
    given_item
}

/// The most values of a call that looks at them where they are.
#[allow(dead_code)]
pub const MOST_LOOKED_COUNT: u32 = 4;

/// Whether a function on arrays takes `argument_count` values, few enough
/// to look at them where they are; `false` for any other function, and for
/// one that changes its first.
#[allow(dead_code)]
pub fn takes_count(function_number: i64, argument_count: u32) -> bool {
    is_array_look(function_number)
        || is_array_function(function_number)
            && !is_changing_function(function_number)
            && argument_count <= MOST_LOOKED_COUNT
            && find_function_item(function_number)
                .check_count(argument_count)
                .is_ok()
}

/// How a function's name, its parameters and how many values it takes are
/// written.
pub fn find_function_item(function_number: i64) -> &'static OwnFunction {
    let listed_number = match function_number {
        NAMED_KEY_FUNCTION | UNSET_KEY_FUNCTION => HAS_KEY_FUNCTION,
        NAMED_SEARCH_FUNCTION | UNSET_SEARCH_FUNCTION => IN_ARRAY_FUNCTION,
        _ => function_number,
    };
    &ARRAY_FUNCTION_ITEMS[(FIRST_ARRAY_FUNCTION - listed_number) as usize]
}

#[inline(always)]
fn run_array_function<'value, ReadArgument: Fn(u32) -> ValueView<'value>>(
    function_number: i64,
    reader: &ArgumentReader<'_, ReadArgument>,
    copy_item: CopyItem<'_>,
    random_source: &mut RandomSource,
    give_notices: &mut dyn FnMut(&NoticeList),
) -> GivenItem {
    let has_argument = |argument_index: u32| argument_index < reader.argument_count;
    Ok(match function_number {
        IN_ARRAY_FUNCTION | NAMED_SEARCH_FUNCTION | UNSET_SEARCH_FUNCTION | SEARCH_FUNCTION => {
            let needle_view = (reader.read_argument)(0);
            let array_view = reader.find_array(1)?;
            let is_exact = has_argument(2) && reader.find_boolean(2)?;
            let found_place = find_value_place(array_view, needle_view, is_exact);
            match found_place {
                Some(place_index) if function_number == SEARCH_FUNCTION => {
                    create_key_item(array_view, place_index)?
                }
                _ => ItemValue::create_boolean(found_place.is_some()),
            }
        }
        HAS_KEY_FUNCTION | KEY_EXISTS_FUNCTION | NAMED_KEY_FUNCTION | UNSET_KEY_FUNCTION => {
            let array_view = reader.find_array(1)?;
            let array_key = match (reader.read_argument)(0) {
                ValueView::NullValue => {
                    if function_number != UNSET_KEY_FUNCTION {
                        reader
                            .notice_list
                            .add_notice(ValueNotice::DeprecatedUse(NULL_KEY_NOTICE));
                    }
                    ArrayKey::TextKey(b"")
                }
                ValueView::ArrayItems(_) if !is_unshown_call(function_number) => {
                    return Err(FunctionFailure::ArrayCall(
                        ArrayCallFailure::InvalidKeyType(reader.find_spot(0)),
                    ));
                }
                key_view => find_array_key(key_view, KeyUse::PlainKey, reader.notice_list)
                    .map_err(FunctionFailure::OperationFailed)?,
            };
            ItemValue::create_boolean(find_place(array_view, array_key).is_some())
        }
        LIST_KEYS_FUNCTION => {
            let array_view = reader.find_array(0)?;
            let is_exact = has_argument(2) && reader.find_boolean(2)?;
            if has_argument(1) {
                list_matching_keys(array_view, (reader.read_argument)(1), is_exact)?
            } else {
                list_keys(array_view)?
            }
        }
        LIST_VALUES_FUNCTION => list_values(reader.find_array(0)?)?,
        FIRST_KEY_FUNCTION | LAST_KEY_FUNCTION | FIRST_VALUE_FUNCTION | LAST_VALUE_FUNCTION => {
            let array_view = reader.find_array(0)?;
            let is_first = matches!(function_number, FIRST_KEY_FUNCTION | FIRST_VALUE_FUNCTION);
            let is_key = matches!(function_number, FIRST_KEY_FUNCTION | LAST_KEY_FUNCTION);
            match find_end_place(array_view, is_first) {
                None => ItemValue::NULL_VALUE,
                Some(place_index) if is_key => create_key_item(array_view, place_index)?,
                Some(place_index) => array_view.read_place_items()[place_index]
                    .see_through()
                    .clone(),
            }
        }
        IS_LIST_FUNCTION => ItemValue::create_boolean(has_list_keys(reader.find_array(0)?)),
        COUNT_VALUES_FUNCTION => count_values(reader.find_array(0)?, reader, give_notices)?,
        SUM_FUNCTION | PRODUCT_FUNCTION => ItemValue::create_number(join_numbers(
            reader.find_array(0)?,
            function_number == PRODUCT_FUNCTION,
            reader,
            give_notices,
        )),
        COLUMN_FUNCTION => collect_column(reader, give_notices)?,
        PICK_KEYS_FUNCTION => pick_keys(reader, random_source)?,
        RANGE_FUNCTION => create_range(reader)?,
        _ => return build_array(function_number, reader, copy_item, give_notices),
    })
}

#[cold]
pub fn fail_memory() -> FunctionFailure<'static> {
    FunctionFailure::OperationFailed(crate::script_memory::find_text_failure())
}

/// The place of a key. (This and those after it are what several
/// functions need: in one copy in the piece for `eval`, which has all the
/// functions in few bytes, and with no call anywhere else.)
#[cfg_attr(nphp_borrows_lists, inline(never))]
#[cfg_attr(not(nphp_borrows_lists), inline(always))]
fn find_place(array_view: ArrayView<'_>, array_key: ArrayKey<'_>) -> Option<usize> {
    array_view.find_key_place(array_key)
}

/// The element of a key; the value of a reference.
#[inline(always)]
fn find_element<'array>(
    array_view: ArrayView<'array>,
    array_key: ArrayKey<'_>,
) -> Option<&'array ItemValue> {
    find_place(array_view, array_key)
        .map(|place_index| array_view.read_place_items()[place_index].see_through())
}

/// Whether a place has an element.
#[cfg_attr(nphp_borrows_lists, inline(never))]
#[cfg_attr(not(nphp_borrows_lists), inline(always))]
fn has_element(array_view: ArrayView<'_>, place_index: usize) -> bool {
    array_view.find_place_value(place_index).is_some()
}

/// Gives a table of this file's own an element.
#[cfg_attr(nphp_borrows_lists, inline(never))]
#[cfg_attr(not(nphp_borrows_lists), inline(always))]
fn set_element(
    array_table: &mut ArrayValue,
    array_key: ArrayKey<'_>,
    item_value: ItemValue,
) -> Result<(), FunctionFailure<'static>> {
    let create_text = || match array_key {
        ArrayKey::TextKey(key_bytes) => create_text_key(key_bytes),
        ArrayKey::WholeNumber(_) => None,
    };
    array_table
        .set_item(array_key, create_text, item_value)
        .map(|_| ())
        .map_err(|_| fail_memory())
}

/// [`ArrayValue::fill_list`].
#[inline(always)]
fn fill_list(
    room_count: usize,
    mut give_value: impl FnMut() -> Option<ItemValue>,
) -> Option<ArrayValue> {
    if cfg!(nphp_borrows_lists) {
        fill_list_once(room_count, &mut give_value)
    } else {
        ArrayValue::fill_list(room_count, give_value)
    }
}

/// [`fill_list`], in one copy for every function.
#[inline(never)]
fn fill_list_once(
    room_count: usize,
    give_value: &mut dyn FnMut() -> Option<ItemValue>,
) -> Option<ArrayValue> {
    ArrayValue::fill_list(room_count, give_value)
}

/// [`ArrayValue::create_list`].
#[inline(always)]
fn create_list(
    value_count: usize,
    mut give_value: impl FnMut(usize) -> ItemValue,
) -> Option<ArrayValue> {
    if cfg!(nphp_borrows_lists) {
        let mut value_places = 0..value_count;
        fill_list(value_count, || value_places.next().map(&mut give_value))
    } else {
        ArrayValue::create_list(value_count, give_value)
    }
}

/// The key at a place that has an element, as a value.
#[cfg_attr(nphp_borrows_lists, inline(never))]
#[cfg_attr(not(nphp_borrows_lists), inline(always))]
pub fn create_key_item(array_view: ArrayView<'_>, place_index: usize) -> GivenItem {
    if let ArrayKey::WholeNumber(key_number) = array_view.find_place_key(place_index) {
        return Ok(create_whole(key_number));
    }
    array_view
        .find_place_text(place_index)
        // As both modes count places: from 1.
        .and_then(|key_text| key_text.read_text(place_index + 1))
        .map(ItemValue::create_text)
        .ok_or_else(fail_memory)
}

#[inline(always)]
pub fn create_whole(whole_number: i64) -> ItemValue {
    ItemValue::create_number(NumberValue::IntegerNumber(whole_number))
}

/// The place of the first element that is the value: `===` it when
/// `is_exact`, else `==`.
#[inline(always)]
fn find_value_place(
    array_view: ArrayView<'_>,
    needle_view: ValueView<'_>,
    is_exact: bool,
) -> Option<usize> {
    find_next_match(array_view.read_place_items(), needle_view, is_exact, 0)
}

/// [`find_value_place`] from a place on.
#[cfg_attr(nphp_borrows_lists, inline(never))]
#[cfg_attr(not(nphp_borrows_lists), inline(always))]
pub fn find_next_match(
    place_items: &[ItemValue],
    needle_view: ValueView<'_>,
    is_exact: bool,
    first_place: usize,
) -> Option<usize> {
    let later_items = place_items.get(first_place..)?;
    match needle_view {
        ValueView::IntegerNumber(needle_number) => {
            later_items
                .iter()
                .position(|item_value| match item_value.view_integer() {
                    Some(item_number) => item_number == needle_number,
                    None => is_same_other(item_value, needle_view, is_exact),
                })
        }
        // A string that can't be a number is only the same bytes.
        ValueView::TextBytes(needle_bytes) if is_exact || is_word_text(needle_bytes) => later_items
            .iter()
            .position(|item_value| match item_value.view_text() {
                Some(item_bytes) => is_same_bytes(item_bytes, needle_bytes),
                None => is_same_other(item_value, needle_view, is_exact),
            }),
        _ => later_items
            .iter()
            .position(|item_value| is_same_other(item_value, needle_view, is_exact)),
    }
    .map(|item_index| first_place + item_index)
}

/// Whether a place has an element, of any type or a reference, that is
/// `===` the value, or `==` it.
#[inline(never)]
fn is_same_other(item_value: &ItemValue, needle_view: ValueView<'_>, is_exact: bool) -> bool {
    !item_value.is_unset()
        && if is_exact {
            is_identical(item_value.view_value(), needle_view)
        } else {
            compare_values(
                ComparisonOperator::IsEqual,
                needle_view,
                item_value.view_value(),
            )
        }
}

/// The place of the first element, or of the last one.
#[cfg_attr(nphp_borrows_lists, inline(never))]
#[cfg_attr(not(nphp_borrows_lists), inline(always))]
fn find_end_place(array_view: ArrayView<'_>, is_first: bool) -> Option<usize> {
    let place_items = array_view.read_place_items();
    if is_first {
        place_items
            .iter()
            .position(|item_value| !item_value.is_unset())
    } else {
        place_items
            .iter()
            .rposition(|item_value| !item_value.is_unset())
    }
}

/// Whether the keys are 0, 1, 2 and so on, in this order.
#[inline(always)]
pub fn has_list_keys(array_view: ArrayView<'_>) -> bool {
    if array_view.is_list() {
        return array_view.is_filled_whole();
    }
    let mut next_key = 0;
    (0..array_view.count_places())
        .filter(|&place_index| has_element(array_view, place_index))
        .all(|place_index| {
            let is_next = array_view.find_place_key(place_index) == ArrayKey::WholeNumber(next_key);
            next_key += 1;
            is_next
        })
}

/// `array_keys($array)`.
#[inline(always)]
fn list_keys(array_view: ArrayView<'_>) -> GivenItem {
    let element_count = array_view.count_elements();
    if element_count == 0 {
        return Ok(ItemValue::create_array(ArrayValue::create_empty()));
    }
    if array_view.is_list() && array_view.is_filled_whole() {
        let mut key_list =
            ArrayValue::create_with_room(false, element_count).ok_or_else(fail_memory)?;
        key_list.append_number_run(0, element_count);
        return Ok(ItemValue::create_array(key_list));
    }
    collect_places(array_view, element_count, |place_index, _| {
        create_key_item(array_view, place_index).map(Some)
    })
}

/// `array_keys($array, $value)`: the keys of the elements that are the
/// value.
fn list_matching_keys(
    array_view: ArrayView<'_>,
    needle_view: ValueView<'_>,
    is_exact: bool,
) -> GivenItem {
    if array_view.count_elements() == 0 {
        return Ok(ItemValue::create_array(ArrayValue::create_empty()));
    }
    let mut key_list = ArrayValue::create_empty();
    let mut next_place = 0;
    let place_items = array_view.read_place_items();
    while let Some(found_place) = find_next_match(place_items, needle_view, is_exact, next_place) {
        key_list
            .append_item(create_key_item(array_view, found_place)?)
            .map_err(|_| fail_memory())?;
        next_place = found_place + 1;
    }
    Ok(ItemValue::create_array(key_list))
}

/// `array_values($array)`: the array itself when its keys are those of
/// the new one already.
#[inline(always)]
fn list_values(array_view: ArrayView<'_>) -> GivenItem {
    let element_count = array_view.count_elements();
    if element_count == 0 {
        return Ok(ItemValue::create_array(ArrayValue::create_empty()));
    }
    if array_view.is_list()
        && array_view.is_filled_whole()
        && array_view.find_next_key() == element_count as i64
    {
        return Ok(ItemValue::create_array(array_view.share_array()));
    }
    let value_item = collect_places(array_view, element_count, |_, item_value| {
        Ok(Some(item_value.copy_item()))
    })?;
    if !array_view.has_references() {
        return Ok(value_item);
    }
    // An element that is a reference stays one, as in a copy of the array.
    value_item
        .take_array()
        .map(|mut value_list| {
            value_list.note_references();
            ItemValue::create_array(value_list)
        })
        .map_err(|_| fail_memory())
}

/// A list of what `give_value` gives for each element, in their order,
/// with room for `room_count`; those it gives `None` for are left out.
#[inline(always)]
fn collect_places(
    array_view: ArrayView<'_>,
    room_count: usize,
    mut give_value: impl FnMut(usize, &ItemValue) -> Result<Option<ItemValue>, FunctionFailure<'static>>,
) -> GivenItem {
    let mut place_items = array_view.read_place_items().iter().enumerate();
    let mut list_failure = None;
    let value_list = fill_list(room_count, || {
        for (place_index, item_value) in place_items.by_ref() {
            if item_value.is_unset() {
                continue;
            }
            match give_value(place_index, item_value) {
                Ok(None) => {}
                Ok(given_item) => return given_item,
                Err(function_failure) => {
                    list_failure = Some(function_failure);
                    return None;
                }
            }
        }
        None
    });
    match (value_list, list_failure) {
        (_, Some(function_failure)) => Err(function_failure),
        (Some(value_list), None) => Ok(ItemValue::create_array(value_list)),
        (None, None) => Err(fail_memory()),
    }
}

/// `array_count_values($array)`.
fn count_values<ReadArgument>(
    array_view: ArrayView<'_>,
    reader: &ArgumentReader<'_, ReadArgument>,
    give_notices: &mut dyn FnMut(&NoticeList),
) -> GivenItem {
    let mut count_table = ArrayValue::create_empty();
    for item_value in array_view.read_place_items() {
        if item_value.is_unset() {
            continue;
        }
        let array_key = match item_value.view_value() {
            ValueView::IntegerNumber(key_number) => ArrayKey::WholeNumber(key_number),
            ValueView::TextBytes(key_bytes) => find_text_key(key_bytes),
            _ => {
                reader
                    .notice_list
                    .add_notice(ValueNotice::ArrayCall(ArrayNotice::UncountedValue));
                give_notices(reader.notice_list);
                continue;
            }
        };
        if let Some(place_index) = find_place(count_table.find_view(), array_key) {
            // The table is this function's own.
            let counted_item = count_table.find_place_mut(place_index);
            let value_count = counted_item.view_integer().unwrap_or(0);
            *counted_item = create_whole(value_count + 1);
            continue;
        }
        set_element(&mut count_table, array_key, create_whole(1))?;
    }
    Ok(ItemValue::create_array(count_table))
}

/// `array_sum($array)` or `array_product($array)`.
#[inline(always)]
fn join_numbers<ReadArgument>(
    array_view: ArrayView<'_>,
    is_product: bool,
    reader: &ArgumentReader<'_, ReadArgument>,
    give_notices: &mut dyn FnMut(&NoticeList),
) -> NumberValue {
    let place_items = array_view.read_place_items();
    let mut whole_total = i64::from(is_product);
    for (place_index, item_value) in place_items.iter().enumerate() {
        let next_total = item_value.view_integer().and_then(|item_number| {
            if is_product {
                whole_total.checked_mul(item_number)
            } else {
                whole_total.checked_add(item_number)
            }
        });
        match next_total {
            Some(next_total) => whole_total = next_total,
            None => {
                return join_other_numbers(
                    &place_items[place_index..],
                    NumberValue::IntegerNumber(whole_total),
                    is_product,
                    reader.notice_list,
                    give_notices,
                );
            }
        }
    }
    NumberValue::IntegerNumber(whole_total)
}

/// [`join_numbers`] from the first value that is no whole number on, or
/// that takes the total past them.
#[inline(never)]
fn join_other_numbers(
    place_items: &[ItemValue],
    first_total: NumberValue,
    is_product: bool,
    notice_list: &NoticeList,
    give_notices: &mut dyn FnMut(&NoticeList),
) -> NumberValue {
    let arithmetic_operator = if is_product {
        ArithmeticOperator::MultiplyOperator
    } else {
        ArithmeticOperator::AddOperator
    };
    let mut number_total = first_total;
    for item_value in place_items {
        if item_value.is_unset() {
            continue;
        }
        let item_view = item_value.view_value();
        if let (NumberValue::FloatNumber(float_total), ValueView::FloatNumber(item_float)) =
            (number_total, item_view)
        {
            number_total = NumberValue::FloatNumber(if is_product {
                float_total * item_float
            } else {
                float_total + item_float
            });
            continue;
        }
        let total_view = |number_total| match number_total {
            NumberValue::IntegerNumber(whole_total) => ValueView::IntegerNumber(whole_total),
            NumberValue::FloatNumber(float_total) => ValueView::FloatNumber(float_total),
        };
        let added_result = compute_arithmetic(
            arithmetic_operator,
            total_view(number_total),
            item_view,
            notice_list,
        );
        match added_result {
            Ok(next_total) => number_total = next_total,
            Err(_) => {
                // A string that is no number counts as 0, an array not at
                // all.
                if matches!(item_view, ValueView::TextBytes(_))
                    && let Ok(next_total) = compute_arithmetic(
                        arithmetic_operator,
                        total_view(number_total),
                        ValueView::IntegerNumber(0),
                        notice_list,
                    )
                {
                    number_total = next_total;
                }
                notice_list.add_notice(ValueNotice::ArrayCall(ArrayNotice::RefusedTotal(
                    is_product,
                    find_type_name(item_view),
                )));
            }
        }
        if notice_list.has_notices() {
            give_notices(notice_list);
        }
    }
    number_total
}

/// A value for a parameter of type `string|int|null`, as the key it is;
/// `None` for `null`. (PHP's order: a value that is no string becomes a
/// whole number when it can.)
fn find_column_key<'text, 'value: 'text, ReadArgument: Fn(u32) -> ValueView<'value>>(
    reader: &ArgumentReader<'_, ReadArgument>,
    argument_index: u32,
    value_buffer: &'text mut ValueBuffer,
) -> Result<Option<ArrayKey<'text>>, FunctionFailure<'static>> {
    let value_view = (reader.read_argument)(argument_index);
    Ok(Some(match value_view {
        ValueView::NullValue => return Ok(None),
        ValueView::IntegerNumber(key_number) => ArrayKey::WholeNumber(key_number),
        ValueView::TextBytes(key_bytes) => find_text_key(key_bytes),
        ValueView::FloatNumber(float_value)
            if !reader.is_strict && !is_integer_range(float_value) =>
        {
            find_text_key(reader.find_text(argument_index, value_buffer)?)
        }
        _ => ArrayKey::WholeNumber(reader.find_integer(argument_index, "string|int|null")?),
    }))
}

/// `array_column($array, $column_key, $index_key)`.
fn collect_column<'value, ReadArgument: Fn(u32) -> ValueView<'value>>(
    reader: &ArgumentReader<'_, ReadArgument>,
    give_notices: &mut dyn FnMut(&NoticeList),
) -> GivenItem {
    let array_view = reader.find_array(0)?;
    let mut value_buffers = [ValueBuffer::default(), ValueBuffer::default()];
    let [column_buffer, index_buffer] = &mut value_buffers;
    let column_key = find_column_key(reader, 1, column_buffer)?;
    let index_key = if reader.argument_count > 2 {
        find_column_key(reader, 2, index_buffer)?
    } else {
        None
    };
    // A row's value: the row itself with no column.
    let find_value = |row_value: &'value ItemValue| match (column_key, row_value.view_value()) {
        (None, _) => Some(row_value.see_through()),
        (Some(column_key), ValueView::ArrayItems(row_view)) => find_element(row_view, column_key),
        _ => None,
    };
    let element_count = array_view.count_elements();
    let row_items = array_view.read_place_items();
    let Some(index_key) = index_key else {
        let mut row_items = row_items.iter();
        return fill_list(element_count, || {
            row_items
                .by_ref()
                .filter(|row_value| !row_value.is_unset())
                .find_map(find_value)
                .cloned()
        })
        .map(ItemValue::create_array)
        .ok_or_else(fail_memory);
    };
    let mut column_table = ArrayValue::create_empty();
    // A value that can't be a key stops nothing: PHP gives the warnings of
    // the rows after it too, before the error.
    let mut first_failure = None;
    for row_value in row_items.iter().filter(|row_value| !row_value.is_unset()) {
        let Some(column_value) = find_value(row_value) else {
            continue;
        };
        let key_item = match row_value.view_value() {
            ValueView::ArrayItems(row_view) => find_element(row_view, index_key),
            _ => None,
        };
        let Some(key_item) = key_item else {
            // Past the largest key, PHP leaves it out.
            if column_table.append_item(column_value.clone())
                == Err(crate::array_blocks::ArrayFailure::MemoryShortage)
            {
                return Err(fail_memory());
            }
            continue;
        };
        let found_key = find_array_key(key_item.view_value(), KeyUse::PlainKey, reader.notice_list);
        if reader.notice_list.has_notices() {
            give_notices(reader.notice_list);
        }
        match found_key {
            Ok(array_key) => set_element(&mut column_table, array_key, column_value.clone())?,
            Err(key_failure) => {
                first_failure =
                    first_failure.or(Some(FunctionFailure::OperationFailed(key_failure)));
            }
        }
    }
    first_failure.map_or_else(|| Ok(ItemValue::create_array(column_table)), Err)
}

/// A number from 0 to `last_number`, as PHP picks one for its own
/// functions: the seed's, when the script gave one.
#[cfg_attr(nphp_borrows_lists, inline(never))]
#[cfg_attr(not(nphp_borrows_lists), inline(always))]
pub fn pick_index(random_source: &mut RandomSource, last_number: usize) -> usize {
    if is_seeded()
        && let Some(picked_index) = use_seeded(|seeded_source| {
            pick_within(last_number as u64, || seeded_source.produce_word())
        })
    {
        return picked_index as usize;
    }
    random_source.pick_from(0, last_number as u64 + 1) as usize
}

/// `array_rand($array, $num)`.
#[inline(always)]
fn pick_keys<'value, ReadArgument: Fn(u32) -> ValueView<'value>>(
    reader: &ArgumentReader<'_, ReadArgument>,
    random_source: &mut RandomSource,
) -> GivenItem {
    let array_view = reader.find_array(0)?;
    let wanted_count = if reader.argument_count > 1 {
        reader.find_integer(1, "int")?
    } else {
        1
    };
    let element_count = array_view.count_elements();
    let place_count = array_view.count_places();
    if element_count == 0 {
        return Err(reader.refuse_value(0, "not be empty"));
    }
    if wanted_count == 1 {
        if element_count < place_count - place_count / 2 {
            // Too many empty places to try some until one has an element.
            let picked_index = pick_index(random_source, element_count - 1);
            let found_place = (0..place_count)
                .filter(|&place_index| has_element(array_view, place_index))
                .nth(picked_index);
            if let Some(found_place) = found_place {
                return create_key_item(array_view, found_place);
            }
        }
        loop {
            let place_index = pick_index(random_source, place_count - 1);
            if has_element(array_view, place_index) {
                return create_key_item(array_view, place_index);
            }
        }
    }
    if wanted_count <= 0 || wanted_count > element_count as i64 {
        return Err(reader.refuse_value(
            1,
            "be between 1 and the number of elements in argument #1 ($array)",
        ));
    }
    pick_places(array_view, wanted_count as usize, |last_number| {
        pick_index(random_source, last_number)
    })
}

/// The keys of `wanted_count` elements picked at random, in their order.
#[inline(always)]
pub fn pick_places(
    array_view: ArrayView<'_>,
    wanted_count: usize,
    mut pick_element: impl FnMut(usize) -> usize,
) -> GivenItem {
    let element_count = array_view.count_elements();
    // Those left out are picked when they are fewer.
    let picks_kept = wanted_count <= element_count / 2;
    let mut left_count = if picks_kept {
        wanted_count
    } else {
        element_count - wanted_count
    };
    // One bit for each element: in a list of numbers for a large array.
    let word_count = element_count.div_ceil(64);
    let mut few_words = [0_u64; PLACE_WORD_COUNT];
    let has_list = word_count > PLACE_WORD_COUNT;
    let mut word_list = if has_list {
        create_list(word_count, |_| create_whole(0)).ok_or_else(fail_memory)?
    } else {
        ArrayValue::create_empty()
    };
    while left_count > 0 {
        let picked_index = pick_element(element_count - 1);
        let picked_bit = 1_u64 << (picked_index % 64);
        let word_index = picked_index / 64;
        let old_word = if has_list {
            read_word(&word_list, word_index)
        } else {
            few_words[word_index]
        };
        // One picked before is picked again, and not counted twice.
        left_count -= usize::from(old_word & picked_bit == 0);
        if has_list {
            *word_list.find_place_mut(word_index) = create_whole((old_word | picked_bit) as i64);
        } else {
            few_words[word_index] = old_word | picked_bit;
        }
    }
    let read_kept = |word_index: usize| {
        let picked_word = if has_list {
            read_word(&word_list, word_index)
        } else {
            few_words[word_index]
        };
        if picks_kept {
            picked_word
        } else {
            !picked_word
        }
    };
    if array_view.is_filled_whole() {
        // The bits that are set, and no element between them.
        let (mut word_index, mut kept_word) = (0, read_kept(0));
        let mut key_failure = None;
        let key_list = fill_list(wanted_count, || {
            while kept_word == 0 {
                word_index += 1;
                kept_word = read_kept(word_index);
            }
            let place_index = 64 * word_index + kept_word.trailing_zeros() as usize;
            kept_word &= kept_word - 1;
            match create_key_item(array_view, place_index) {
                Ok(key_item) => Some(key_item),
                Err(function_failure) => {
                    key_failure = Some(function_failure);
                    None
                }
            }
        });
        return match (key_list, key_failure) {
            (Some(key_list), None) => Ok(ItemValue::create_array(key_list)),
            (_, key_failure) => Err(key_failure.unwrap_or_else(fail_memory)),
        };
    }
    let mut element_index = 0;
    collect_places(array_view, wanted_count, |place_index, _| {
        let is_kept = read_kept(element_index / 64) >> (element_index % 64) & 1 != 0;
        element_index += 1;
        if is_kept {
            create_key_item(array_view, place_index).map(Some)
        } else {
            Ok(None)
        }
    })
}

fn read_word(word_list: &ArrayValue, word_index: usize) -> u64 {
    word_list
        .find_view()
        .find_place_value(word_index)
        .and_then(ItemValue::view_integer)
        .unwrap_or(0) as u64
}

/// PHP's warning for a value of `range` that it reads in another way.
#[cold]
#[inline(never)]
fn add_range_notice<'value, ReadArgument: Fn(u32) -> ValueView<'value>>(
    reader: &ArgumentReader<'_, ReadArgument>,
    argument_index: u32,
    rule_text: &'static str,
) {
    let argument_spot = reader.find_spot(argument_index);
    reader
        .notice_list
        .add_notice(ValueNotice::ArrayCall(ArrayNotice::RangeText(
            argument_spot,
            rule_text,
        )));
}

/// An end of `range` (`php_range_process_input`).
fn find_range_end<'value, ReadArgument: Fn(u32) -> ValueView<'value>>(
    reader: &ArgumentReader<'_, ReadArgument>,
    argument_index: u32,
    end_view: ValueView<'_>,
) -> Result<RangeEnd, FunctionFailure<'static>> {
    let mut range_end = match end_view {
        ValueView::IntegerNumber(whole_number) => {
            RangeEnd::create_number(NumberValue::IntegerNumber(whole_number))
        }
        ValueView::FloatNumber(float_number) => {
            RangeEnd::create_number(NumberValue::FloatNumber(float_number))
        }
        ValueView::TextBytes(b"") => {
            add_range_notice(reader, argument_index, "not be empty, casted to 0");
            RangeEnd::create_number(NumberValue::IntegerNumber(0))
        }
        ValueView::TextBytes(end_bytes) => match parse_numeric_text(end_bytes) {
            TextNumber::WholeText(number_value) => RangeEnd {
                first_byte: end_bytes[0],
                ..RangeEnd::create_number(number_value)
            },
            _ => {
                if end_bytes.len() != 1 {
                    add_range_notice(
                        reader,
                        argument_index,
                        "be a single byte, subsequent bytes are ignored",
                    );
                }
                RangeEnd {
                    end_kind: EndKind::TextByte,
                    whole_number: 0,
                    float_number: 0.0,
                    first_byte: end_bytes[0],
                }
            }
        },
        // Each other value was converted before.
        _ => RangeEnd::create_number(NumberValue::IntegerNumber(0)),
    };
    if let ValueView::TextBytes([_]) = end_view
        && range_end.end_kind == EndKind::WholeNumber
    {
        range_end.end_kind = EndKind::DigitByte;
    }
    if range_end.end_kind == EndKind::FloatNumber {
        check_finite(reader, argument_index, range_end.float_number)?;
    }
    Ok(range_end)
}

fn check_finite<'value, ReadArgument: Fn(u32) -> ValueView<'value>>(
    reader: &ArgumentReader<'_, ReadArgument>,
    argument_index: u32,
    float_number: f64,
) -> Result<(), FunctionFailure<'static>> {
    if float_number.is_nan() {
        return Err(reader.refuse_value(argument_index, "be a finite number, NAN provided"));
    }
    if float_number.is_infinite() {
        return Err(reader.refuse_value(argument_index, "be a finite number, INF provided"));
    }
    Ok(())
}

/// A value for a parameter of type `string|int|float`: a string as it is.
fn find_end_value<'value, ReadArgument: Fn(u32) -> ValueView<'value>>(
    reader: &ArgumentReader<'_, ReadArgument>,
    argument_index: u32,
) -> Result<ValueView<'value>, FunctionFailure<'static>> {
    match (reader.read_argument)(argument_index) {
        end_view @ ValueView::TextBytes(_) => Ok(end_view),
        _ => reader
            .convert_number(argument_index, "string|int|float")
            .map(|number_value| match number_value {
                NumberValue::IntegerNumber(whole_number) => ValueView::IntegerNumber(whole_number),
                NumberValue::FloatNumber(float_number) => ValueView::FloatNumber(float_number),
            }),
    }
}

/// `range($start, $end, $step)`.
fn create_range<'value, ReadArgument: Fn(u32) -> ValueView<'value>>(
    reader: &ArgumentReader<'_, ReadArgument>,
) -> GivenItem {
    let start_view = find_end_value(reader, 0)?;
    let end_view = find_end_value(reader, 1)?;
    let step_value = if reader.argument_count > 2 {
        reader.find_number(2)?
    } else {
        NumberValue::IntegerNumber(1)
    };
    // The step with no sign: a float of a whole number is one.
    let mut is_float_step = false;
    let (whole_step, float_step, is_down_step) = match step_value {
        NumberValue::FloatNumber(step_number) => {
            check_finite(reader, 2, step_number)?;
            let float_step = step_number.abs();
            let whole_step = if is_integer_range(float_step) {
                float_step as i64
            } else {
                0
            };
            is_float_step = whole_step as f64 != float_step;
            (whole_step as u64, float_step, step_number < 0.0)
        }
        NumberValue::IntegerNumber(i64::MIN) => {
            return Err(reader.refuse_value(2, "be greater than -9223372036854775808"));
        }
        NumberValue::IntegerNumber(step_number) => (
            step_number.unsigned_abs(),
            step_number.unsigned_abs() as f64,
            step_number < 0,
        ),
    };
    if float_step == 0.0 {
        return Err(FunctionFailure::ArrayCall(
            ArrayCallFailure::RefusedArgument(reader.find_spot(2), "cannot be 0"),
        ));
    }
    let start_end = find_range_end(reader, 0, start_view)?;
    let last_end = find_range_end(reader, 1, end_view)?;
    let (mut start_kind, mut last_kind) = (start_end.end_kind, last_end.end_kind);
    let refuse_down = || Err(reader.refuse_value(2, "be greater than 0 for increasing ranges"));
    let refuse_step = || {
        Err(reader.refuse_value(
            2,
            "be less than the range spanned by argument #1 ($start) and argument #2 ($end)",
        ))
    };
    match (start_end.is_text(), last_end.is_text()) {
        (true, true) if !is_float_step => {
            let (start_byte, last_byte) = (start_end.first_byte, last_end.first_byte);
            if start_byte < last_byte && is_down_step {
                return refuse_down();
            }
            let byte_distance = start_byte.abs_diff(last_byte);
            if byte_distance != 0 && u64::from(byte_distance) < whole_step {
                return refuse_step();
            }
            let byte_step = whole_step.min(u64::from(u8::MAX)) as u8;
            return fill_byte_range(start_byte, last_byte, byte_step)
                .map(ItemValue::create_array)
                .ok_or_else(fail_memory);
        }
        (true, true) => {
            if start_kind == EndKind::TextByte || last_kind == EndKind::TextByte {
                add_range_notice(
                    reader,
                    2,
                    "be of type int when generating an array of characters, inputs converted to 0",
                );
            }
            start_kind = EndKind::WholeNumber;
            last_kind = EndKind::WholeNumber;
        }
        (false, true) => {
            if last_kind == EndKind::TextByte {
                add_range_notice(
                    reader,
                    0,
                    "be a single byte string if argument #2 ($end) is a single byte string, \
                     argument #2 ($end) converted to 0",
                );
            }
            last_kind = EndKind::WholeNumber;
        }
        (true, false) => {
            if start_kind == EndKind::TextByte {
                add_range_notice(
                    reader,
                    1,
                    "be a single byte string if argument #1 ($start) is a single byte string, \
                     argument #1 ($start) converted to 0",
                );
            }
            start_kind = EndKind::WholeNumber;
        }
        (false, false) => {}
    }
    if is_float_step || start_kind == EndKind::FloatNumber || last_kind == EndKind::FloatNumber {
        let (start_float, last_float) = (start_end.float_number, last_end.float_number);
        if start_float < last_float && is_down_step {
            return refuse_down();
        }
        let float_distance = (start_float - last_float).abs();
        if float_distance != 0.0 && float_distance < float_step {
            return refuse_step();
        }
        return create_float_range(start_float, last_float, float_step);
    }
    let (start_number, last_number) = (start_end.whole_number, last_end.whole_number);
    if start_number < last_number && is_down_step {
        return refuse_down();
    }
    let number_distance = start_number.abs_diff(last_number);
    if number_distance != 0 && number_distance < whole_step {
        return refuse_step();
    }
    create_whole_range(start_number, last_number, whole_step)
}

/// The numbers from one to the other, up or down, with a step no greater
/// than their distance.
#[inline(always)]
fn create_whole_range(start_number: i64, last_number: i64, number_step: u64) -> GivenItem {
    let step_count = start_number.abs_diff(last_number) / number_step;
    if step_count >= MOST_RANGE_COUNT - 1 {
        return Err(FunctionFailure::ArrayCall(ArrayCallFailure::LongRange(
            start_number.max(last_number),
            start_number.min(last_number),
            number_step,
        )));
    }
    let number_count = step_count as usize + 1;
    let number_list = if number_step == 1 && start_number <= last_number {
        ArrayValue::create_with_room(false, number_count).map(|mut number_list| {
            number_list.append_number_run(start_number, number_count);
            number_list
        })
    } else {
        // Below, the same as adding what is taken from 0.
        let added_step = if start_number <= last_number {
            number_step
        } else {
            number_step.wrapping_neg()
        };
        create_list(number_count, |number_index| {
            create_whole(
                start_number.wrapping_add_unsigned(added_step.wrapping_mul(number_index as u64)),
            )
        })
    };
    number_list
        .map(ItemValue::create_array)
        .ok_or_else(fail_memory)
}

pub fn create_float_range(start_float: f64, last_float: f64, float_step: f64) -> GivenItem {
    if start_float != last_float
        && count_range_floats(start_float, last_float, float_step) >= MOST_RANGE_COUNT as f64
    {
        return Err(FunctionFailure::ArrayCall(
            ArrayCallFailure::LongFloatRange(
                start_float.max(last_float),
                start_float.min(last_float),
                float_step,
            ),
        ));
    }
    fill_float_range(start_float, last_float, float_step)
        .map(ItemValue::create_array)
        .ok_or_else(fail_memory)
}

/// How many numbers a range has, before it is rounded.
#[inline(always)]
fn count_range_floats(start_float: f64, last_float: f64, float_step: f64) -> f64 {
    (start_float - last_float).abs() / float_step + 1.0
}

/// [`create_float_range`] with no message: `None` past a memory limit, and
/// for one that is too long. The numbers are finite.
#[inline(never)]
pub fn fill_float_range(start_float: f64, last_float: f64, float_step: f64) -> Option<ArrayValue> {
    // Of two that are the same the step may be anything.
    let wanted_count = if start_float == last_float {
        1.0
    } else {
        count_range_floats(start_float, last_float, float_step)
    };
    if wanted_count.is_nan() || wanted_count >= MOST_RANGE_COUNT as f64 {
        return None;
    }
    // Halves up, as PHP rounds it: of a number from 1 up the sum is exact,
    // or past the next whole one either way.
    // Safety: it is from 1 up, and less than an `i32` can be.
    let number_count = unsafe { (wanted_count + 0.5).to_int_unchecked::<i32>() };
    let is_down = start_float > last_float;
    let signed_step = if is_down { -float_step } else { float_step };
    let is_past_end = |number_index: i32| {
        let range_float = start_float + f64::from(number_index) * signed_step;
        if is_down {
            range_float < last_float
        } else {
            range_float > last_float
        }
    };
    #[cfg(any(not(nphp_runtime), nphp_takes_spares))]
    if number_count >= RUN_STEP as i32 && !is_past_end(number_count - 1) && has_fused_path() {
        // Safety: the processor has AVX2.
        return unsafe {
            ArrayValue::create_float_list(number_count as usize, start_float, signed_step)
        };
    }
    // Each is as far as the one before or farther, so only the last ones
    // can be past the end.
    let mut given_count = number_count;
    while given_count > 1 && is_past_end(given_count - 1) {
        given_count -= 1;
    }
    fill_float_list(
        (number_count as usize, given_count as usize),
        start_float,
        signed_step,
    )
}

/// The first of [`fill_float_range`]'s numbers, one by one: apart from it,
/// so that its usual way keeps no registers. The list has room for as many
/// as PHP's has.
#[inline(never)]
fn fill_float_list(
    (number_count, given_count): (usize, usize),
    start_float: f64,
    signed_step: f64,
) -> Option<ArrayValue> {
    let mut list_filler = ListFiller::create_filler(number_count)?;
    // Safety: as many as the list was made for, or fewer.
    unsafe {
        // The first is the start as it is, `-0.0` too.
        list_filler.add_item(ItemValue::create_number(NumberValue::FloatNumber(
            start_float,
        )));
        for number_index in 1..given_count {
            list_filler.add_item(ItemValue::create_number(NumberValue::FloatNumber(
                start_float + number_index as f64 * signed_step,
            )));
        }
    }
    Some(list_filler.finish_list())
}

/// The strings of one byte from one to the other, up or down.
/// `None` past a memory limit.
#[inline(never)]
pub fn fill_byte_range(start_byte: u8, last_byte: u8, byte_step: u8) -> Option<ArrayValue> {
    let byte_distance = start_byte.abs_diff(last_byte);
    // Nearly always 1, and a division takes longer than a value.
    let step_count = if byte_step == 1 {
        byte_distance
    } else {
        byte_distance / byte_step
    };
    let byte_count = usize::from(step_count) + 1;
    let signed_step = if start_byte > last_byte {
        -i16::from(byte_step)
    } else {
        i16::from(byte_step)
    };
    ItemValue::create_character_list(start_byte, byte_count, signed_step)
}

/// A value of a call that failed, as a stack trace shows it: `range`
/// converts its values where they are, before it looks at them. `None`
/// when it is shown as given.
pub fn convert_shown_number(
    function_number: i64,
    function_failure: &FunctionFailure<'_>,
    argument_index: u32,
    value_view: ValueView<'_>,
) -> Option<ValueView<'static>> {
    let was_converted = function_number == RANGE_FUNCTION
        && match function_failure {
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
    match value_view {
        ValueView::NullValue => Some(ValueView::IntegerNumber(0)),
        ValueView::BooleanValue(boolean_value) => {
            Some(ValueView::IntegerNumber(boolean_value.into()))
        }
        ValueView::TextBytes(text_bytes) if argument_index == 2 => {
            Some(match parse_numeric_text(text_bytes).find_number() {
                NumberValue::IntegerNumber(whole_number) => ValueView::IntegerNumber(whole_number),
                NumberValue::FloatNumber(float_number) => ValueView::FloatNumber(float_number),
            })
        }
        _ => None,
    }
}
