//! PHP's functions on strings that take an array or give one (epic 20,
//! story 4): `implode`, `explode`, `str_split`, `str_replace`, `strtr` and
//! `str_getcsv`, for both modes. `text_changes.rs` calls them.

use crate::array_blocks::{ArrayValue, ArrayView, ListFiller};
use crate::array_items::{ItemValue, KeyBlock, create_text_key};
use crate::php_messages::{NoticeList, TextNotice, ValueNotice};
use crate::text_maker::{TextMaker, TextPlace, copy_short_bytes, fail_text};
use crate::text_parts::{GivenItem, PartReader, convert_element, give_text};
use crate::text_searches::*;
use crate::value_rules::*;

/// A string of this many bytes, or fewer, has what is replaced in it
/// written as it is found; in a longer one that is counted first.
const COUNTED_SIZE: usize = 256;

/// A list of two values.
pub(crate) fn create_pair(first_item: ItemValue, second_item: ItemValue) -> GivenItem {
    let mut pair_items = [Some(first_item), Some(second_item)].into_iter();
    ArrayValue::fill_list(2, || pair_items.next().flatten())
        .map(ItemValue::create_array)
        .ok_or_else(fail_text)
}

/// A string of its own as a value.
#[inline(always)]
fn copy_text(text_bytes: &[u8]) -> Option<ItemValue> {
    match text_bytes {
        &[text_byte] => ItemValue::create_character(text_byte),
        _ => KeyBlock::copy_bytes(text_bytes).map(ItemValue::create_text),
    }
}

/// Lets go of the warnings there are.
#[inline(always)]
fn give_waiting(notice_list: &NoticeList, give_notices: &mut dyn FnMut(&NoticeList)) {
    if notice_list.has_notices() {
        give_notices(notice_list);
    }
}

/// `implode`: the elements of an array as one string.
#[inline(always)]
pub(crate) fn join_items(
    part_reader: &PartReader<'_, '_>,
    notice_list: &NoticeList,
    give_notices: &mut dyn FnMut(&NoticeList),
    make_text: impl TextPlace,
) -> GivenItem {
    let (joined_view, glue_bytes): (_, &[u8]) =
        match (part_reader.view_part(0), part_reader.view_part(1)) {
            (ValueView::ArrayItems(joined_view), ValueView::NullValue) => (joined_view, b""),
            (ValueView::TextBytes(glue_bytes), ValueView::ArrayItems(joined_view)) => {
                (joined_view, glue_bytes)
            }
            (ValueView::ArrayItems(_), _) => {
                return Err(part_reader.refuse_type(0, "string", "array"));
            }
            _ => {
                return Err(FunctionFailure::TextCall(TextCallFailure::MissingArray(
                    part_reader.find_spot(0).function_name,
                )));
            }
        };
    if let Some(made_item) = join_plain_items(joined_view, glue_bytes, make_text) {
        return made_item;
    }
    let mut text_maker = TextMaker::create_maker();
    let mut next_place = joined_view.find_next_place(0);
    while let Some(place_index) = next_place {
        next_place = joined_view.find_next_place(place_index + 1);
        let Some(joined_item) = joined_view.find_place_value(place_index) else {
            continue;
        };
        let mut value_buffer = ValueBuffer::default();
        text_maker.push_bytes(convert_element(
            joined_item.view_value(),
            &mut value_buffer,
            notice_list,
        )?);
        give_waiting(notice_list, give_notices);
        if next_place.is_some() {
            text_maker.push_bytes(glue_bytes);
        }
    }
    text_maker.finish_text()
}

/// [`join_items`] of strings and whole numbers, whose length is worked out
/// first; `None` when there is any other value.
#[inline(always)]
fn join_plain_items(
    joined_view: ArrayView<'_>,
    glue_bytes: &[u8],
    make_text: impl TextPlace,
) -> Option<GivenItem> {
    let place_items = joined_view.read_place_items();
    let mut joined_length = 0;
    let mut item_count = 0;
    for place_item in place_items {
        joined_length += match place_item.see_through().view_value() {
            ValueView::TextBytes(item_bytes) => item_bytes.len(),
            ValueView::IntegerNumber(whole_number) => count_number_bytes(whole_number),
            _ if place_item.is_unset() => continue,
            _ => return None,
        };
        item_count += 1;
    }
    let made_length =
        crate::text_changes::join_lengths(glue_bytes.len(), item_count.max(1) - 1, joined_length);
    Some(crate::text_changes::write_text(
        made_length,
        make_text,
        #[inline(always)]
        |made_bytes| {
            let mut free_bytes = made_bytes;
            let mut left_count = item_count;
            for place_item in place_items {
                let mut integer_buffer = [0; 20];
                let item_bytes = match place_item.see_through().view_value() {
                    ValueView::TextBytes(item_bytes) => item_bytes,
                    ValueView::IntegerNumber(whole_number) => {
                        format_integer(whole_number, &mut integer_buffer)
                    }
                    _ => continue,
                };
                push_front(&mut free_bytes, item_bytes);
                left_count -= 1;
                if left_count > 0 {
                    push_front(&mut free_bytes, glue_bytes);
                }
            }
        },
    ))
}

/// Writes bytes at the start of those that are left to be written.
#[inline(always)]
fn push_front(free_bytes: &mut &mut [u8], pushed_bytes: &[u8]) {
    let whole_bytes = core::mem::take(free_bytes);
    let Some((written_bytes, rest_bytes)) = whole_bytes.split_at_mut_checked(pushed_bytes.len())
    else {
        return;
    };
    // Safety: as many bytes as are written.
    unsafe { copy_short_bytes(written_bytes.as_mut_ptr(), pushed_bytes) };
    *free_bytes = rest_bytes;
}

/// How many bytes a whole number is written with.
#[inline(always)]
fn count_number_bytes(whole_number: i64) -> usize {
    if let 0..10 = whole_number {
        return 1;
    }
    whole_number.unsigned_abs().max(1).ilog10() as usize + 1 + usize::from(whole_number < 0)
}

/// `explode` of a short string, with a bit for each place that has the
/// separator, one byte: every piece is kept.
#[inline(always)]
pub(crate) fn split_short(
    text_bytes: &[u8],
    found_places: u32,
    make_text: impl TextPlace,
) -> GivenItem {
    let piece_count = found_places.count_ones() as usize + 1;
    // The piece that starts at a place, where the next one starts, and the
    // places left then: given back, so that a loop keeps them in registers.
    let cut_piece = |piece_start: usize, left_places: u32| {
        let piece_end = (left_places.trailing_zeros() as usize).min(text_bytes.len());
        (
            &text_bytes[piece_start..piece_end],
            piece_end + 1,
            left_places & left_places.wrapping_sub(1),
        )
    };
    let (mut next_start, mut left_places) = (0, found_places);
    let mut piece_bytes;
    if let Some(spare_list) = make_text.take_spare_list(piece_count) {
        let first_item = spare_list.find_view().find_items();
        for piece_index in 0..piece_count {
            (piece_bytes, next_start, left_places) = cut_piece(next_start, left_places);
            // Safety: the list has as many values.
            if !unsafe { (*first_item.add(piece_index)).rewrite_text(piece_bytes) } {
                return Err(fail_text());
            }
        }
        return Ok(ItemValue::create_array(spare_list));
    }
    let mut list_filler = ListFiller::create_filler(piece_count).ok_or_else(fail_text)?;
    for _ in 0..piece_count {
        (piece_bytes, next_start, left_places) = cut_piece(next_start, left_places);
        let piece_item = copy_text(piece_bytes).ok_or_else(fail_text)?;
        // Safety: the list was made for as many.
        unsafe { list_filler.add_item(piece_item) };
    }
    Ok(ItemValue::create_array(list_filler.finish_list()))
}

/// `explode`, with a separator that isn't empty.
#[inline(always)]
pub(crate) fn split_text(
    text_bytes: &[u8],
    separator_bytes: &[u8],
    given_limit: i64,
    make_text: impl TextPlace,
) -> GivenItem {
    let separator_count = match given_limit {
        0 | 1 => 0,
        _ => count_places(text_bytes, separator_bytes),
    };
    let piece_count = separator_count as i64 + 1;
    // Below zero: how many are left out at the end.
    let kept_count = if given_limit < 0 {
        piece_count.saturating_add(given_limit).max(0)
    } else {
        piece_count.min(given_limit.max(1))
    } as usize;
    if kept_count == 0 {
        return Ok(ItemValue::create_array(ArrayValue::create_empty()));
    }
    let has_rest = given_limit >= 0;
    // Over the list the call's target holds, and its strings, when it has as
    // many: a loop that splits one line after another asks for no memory.
    if let Some(spare_list) = make_text.take_spare_list(kept_count) {
        let mut next_item = spare_list.find_view().find_items();
        let is_split = split_pieces(
            (text_bytes, separator_bytes),
            (kept_count, has_rest),
            #[inline(always)]
            |piece_bytes| {
                // Safety: the list has as many values.
                unsafe {
                    let is_written = (*next_item).rewrite_text(piece_bytes);
                    next_item = next_item.add(1);
                    is_written
                }
            },
        );
        return if is_split {
            Ok(ItemValue::create_array(spare_list))
        } else {
            Err(fail_text())
        };
    }
    let mut list_filler = ListFiller::create_filler(kept_count).ok_or_else(fail_text)?;
    let is_split = split_pieces(
        (text_bytes, separator_bytes),
        (kept_count, has_rest),
        #[inline(always)]
        |piece_bytes| {
            let Some(piece_item) = copy_text(piece_bytes) else {
                return false;
            };
            // Safety: the list was made for as many.
            unsafe { list_filler.add_item(piece_item) };
            true
        },
    );
    if is_split {
        Ok(ItemValue::create_array(list_filler.finish_list()))
    } else {
        Err(fail_text())
    }
}

/// Gives `take_piece` the first `kept_count` pieces, the last of them with
/// all that is left when `has_rest`; `false` as soon as it says so.
#[inline(always)]
fn split_pieces(
    (text_bytes, separator_bytes): (&[u8], &[u8]),
    (kept_count, has_rest): (usize, bool),
    mut take_piece: impl FnMut(&[u8]) -> bool,
) -> bool {
    let mut left_count = kept_count - usize::from(has_rest);
    let mut piece_start = 0;
    let mut is_failed = false;
    if left_count > 0 {
        visit_places::<false>(
            text_bytes,
            separator_bytes,
            #[inline(always)]
            |place_offset| {
                if !take_piece(&text_bytes[piece_start..place_offset]) {
                    is_failed = true;
                    return false;
                }
                piece_start = place_offset + separator_bytes.len();
                left_count -= 1;
                left_count > 0
            },
        );
    }
    !is_failed && (!has_rest || take_piece(&text_bytes[piece_start..]))
}

/// `str_split`.
#[inline(always)]
pub(crate) fn list_pieces(text_bytes: &[u8], piece_length: usize) -> GivenItem {
    if text_bytes.is_empty() {
        return Ok(ItemValue::create_array(ArrayValue::create_empty()));
    }
    let mut list_filler =
        ListFiller::create_filler(text_bytes.len().div_ceil(piece_length)).ok_or_else(fail_text)?;
    for piece_bytes in text_bytes.chunks(piece_length) {
        let piece_item = copy_text(piece_bytes).ok_or_else(fail_text)?;
        // Safety: the list was made for as many.
        unsafe { list_filler.add_item(piece_item) };
    }
    Ok(ItemValue::create_array(list_filler.finish_list()))
}

/// A string with each place of `searched_bytes`, not empty, replaced;
/// `None` when it has none.
#[inline(always)]
fn replace_places<const IGNORED: bool>(
    text_bytes: &[u8],
    (searched_bytes, replacing_bytes): (&[u8], &[u8]),
    replaced_count: &mut i64,
    make_text: impl TextPlace,
) -> Option<GivenItem> {
    let mut found_count = 0;
    let mut copied_count = 0;
    if text_bytes.len() <= COUNTED_SIZE && replacing_bytes.len() <= COUNTED_SIZE {
        let mut text_maker = TextMaker::create_maker();
        visit_places::<IGNORED>(
            text_bytes,
            searched_bytes,
            #[inline(always)]
            |place_offset| {
                text_maker.push_bytes(&text_bytes[copied_count..place_offset]);
                text_maker.push_bytes(replacing_bytes);
                copied_count = place_offset + searched_bytes.len();
                found_count += 1;
                true
            },
        );
        if found_count == 0 {
            return None;
        }
        *replaced_count += found_count;
        text_maker.push_bytes(&text_bytes[copied_count..]);
        return Some(text_maker.finish_with(make_text));
    }
    visit_places::<IGNORED>(text_bytes, searched_bytes, |_| {
        found_count += 1;
        true
    });
    if found_count == 0 {
        return None;
    }
    *replaced_count += found_count;
    let kept_length = text_bytes.len() - found_count as usize * searched_bytes.len();
    let made_length =
        crate::text_changes::join_lengths(replacing_bytes.len(), found_count as usize, kept_length);
    let made_item = ItemValue::create_exact(made_length, |made_bytes| {
        let mut free_bytes = made_bytes;
        visit_places::<IGNORED>(text_bytes, searched_bytes, |place_offset| {
            push_front(&mut free_bytes, &text_bytes[copied_count..place_offset]);
            push_front(&mut free_bytes, replacing_bytes);
            copied_count = place_offset + searched_bytes.len();
            true
        });
        push_front(&mut free_bytes, &text_bytes[copied_count..]);
    });
    Some(made_item.ok_or_else(fail_text))
}

/// `str_replace` and `str_ireplace`, of one string or of each of an array.
#[inline(always)]
pub(crate) fn replace_texts<const IGNORED: bool>(
    part_reader: &PartReader<'_, '_>,
    replaced_count: &mut i64,
    notice_list: &NoticeList,
    give_notices: &mut dyn FnMut(&NoticeList),
    make_text: impl TextPlace,
) -> GivenItem {
    let part_views = [0, 1, 2].map(|argument_index| part_reader.view_part(argument_index));
    if let [
        ValueView::TextBytes(searched_bytes),
        ValueView::TextBytes(replacing_bytes),
        ValueView::TextBytes(text_bytes),
    ] = part_views
    {
        if searched_bytes.is_empty() {
            return give_text(Some(text_bytes), make_text).ok_or_else(fail_text);
        }
        let mut make_text = Some(make_text);
        let mut make_once = |made_bytes: &[u8]| make_text.take()?.copy_text(made_bytes);
        return match replace_places::<IGNORED>(
            text_bytes,
            (searched_bytes, replacing_bytes),
            replaced_count,
            &mut make_once,
        ) {
            Some(made_item) => made_item,
            None => give_text(Some(text_bytes), make_once).ok_or_else(fail_text),
        };
    }
    if let [ValueView::TextBytes(_), ValueView::ArrayItems(_), _] = part_views {
        return Err(FunctionFailure::TextCall(TextCallFailure::TypeRule(
            part_reader.find_spot(1),
            "must be of type string when argument #1 ($search) is a string",
        )));
    }
    replace_listed::<IGNORED>(part_views, replaced_count, notice_list, give_notices)
}

/// [`replace_texts`] with an array among its values.
#[inline(never)]
fn replace_listed<const IGNORED: bool>(
    part_views: [ValueView<'_>; 3],
    replaced_count: &mut i64,
    notice_list: &NoticeList,
    give_notices: &mut dyn FnMut(&NoticeList),
) -> GivenItem {
    let [searched_view, replacing_view, text_view] = part_views;
    let mut replace_all = |text_bytes: &[u8]| {
        replace_each::<IGNORED>(
            text_bytes,
            (searched_view, replacing_view),
            replaced_count,
            notice_list,
            give_notices,
        )
    };
    let text_list = match text_view {
        ValueView::ArrayItems(text_list) => text_list,
        ValueView::TextBytes(text_bytes) => return replace_all(text_bytes),
        _ => return replace_all(b""),
    };
    let mut made_list = ArrayValue::create_empty();
    let mut next_place = text_list.find_next_place(0);
    while let Some(place_index) = next_place {
        next_place = text_list.find_next_place(place_index + 1);
        let Some(text_item) = text_list.find_place_value(place_index) else {
            continue;
        };
        let mut text_buffer = ValueBuffer::default();
        let text_bytes = convert_element(text_item.view_value(), &mut text_buffer, notice_list)?;
        let made_item = replace_all(text_bytes)?;
        let array_key = text_list.find_place_key(place_index);
        made_list
            .set_item(
                array_key,
                || match array_key {
                    crate::array_blocks::ArrayKey::TextKey(key_bytes) => create_text_key(key_bytes),
                    crate::array_blocks::ArrayKey::WholeNumber(_) => None,
                },
                made_item,
            )
            .map_err(|_| fail_text())?;
    }
    Ok(ItemValue::create_array(made_list))
}

/// One string with each of the strings of an array, or the one there is,
/// replaced one after the other.
fn replace_each<const IGNORED: bool>(
    text_bytes: &[u8],
    (searched_view, replacing_view): (ValueView<'_>, ValueView<'_>),
    replaced_count: &mut i64,
    notice_list: &NoticeList,
    give_notices: &mut dyn FnMut(&NoticeList),
) -> GivenItem {
    // What converting the string itself warned about.
    give_waiting(notice_list, give_notices);
    let mut made_item: Option<ItemValue> = None;
    let mut replace_one = |searched_bytes: &[u8], replacing_bytes: &[u8]| {
        let changed_bytes = match &made_item {
            Some(made_item) => match made_item.view_value() {
                ValueView::TextBytes(made_bytes) => made_bytes,
                _ => b"",
            },
            None => text_bytes,
        };
        if searched_bytes.is_empty() {
            return Ok(true);
        }
        if let Some(changed_item) = replace_places::<IGNORED>(
            changed_bytes,
            (searched_bytes, replacing_bytes),
            replaced_count,
            copy_text,
        ) {
            let changed_item = changed_item?;
            let is_empty = changed_item.view_value() == ValueView::TextBytes(b"");
            made_item = Some(changed_item);
            return Ok(!is_empty);
        }
        Ok(true)
    };
    match searched_view {
        _ if text_bytes.is_empty() => {}
        ValueView::ArrayItems(searched_list) => {
            let replacing_list = match replacing_view {
                ValueView::ArrayItems(replacing_list) => Some(replacing_list),
                _ => None,
            };
            let mut replacing_place = 0;
            let mut next_place = searched_list.find_next_place(0);
            while let Some(place_index) = next_place {
                next_place = searched_list.find_next_place(place_index + 1);
                let Some(searched_item) = searched_list.find_place_value(place_index) else {
                    continue;
                };
                let mut searched_buffer = ValueBuffer::default();
                let searched_bytes = convert_element(
                    searched_item.view_value(),
                    &mut searched_buffer,
                    notice_list,
                )?;
                give_waiting(notice_list, give_notices);
                let mut replacing_buffer = ValueBuffer::default();
                let element_view = match replacing_list {
                    None => replacing_view,
                    // With none left, there is nothing in its place.
                    Some(replacing_list) => replacing_list
                        .find_next_place(replacing_place)
                        .and_then(|found_place| {
                            replacing_place = found_place + 1;
                            replacing_list.find_place_value(found_place)
                        })
                        .map_or(ValueView::TextBytes(b""), |replacing_item| {
                            replacing_item.view_value()
                        }),
                };
                let replacing_bytes =
                    convert_element(element_view, &mut replacing_buffer, notice_list)?;
                give_waiting(notice_list, give_notices);
                if !replace_one(searched_bytes, replacing_bytes)? {
                    break;
                }
            }
        }
        ValueView::TextBytes(searched_bytes) => {
            if let ValueView::TextBytes(replacing_bytes) = replacing_view {
                replace_one(searched_bytes, replacing_bytes)?;
            }
        }
        _ => {}
    }
    match made_item {
        Some(made_item) => Ok(made_item),
        None => copy_text(text_bytes).ok_or_else(fail_text),
    }
}

/// `strtr`: each byte of one string by that of another at its place, or
/// each key of an array by its value.
#[inline(always)]
pub(crate) fn translate_text(
    part_reader: &PartReader<'_, '_>,
    notice_list: &NoticeList,
    give_notices: &mut dyn FnMut(&NoticeList),
    make_text: impl TextPlace,
) -> GivenItem {
    let text_bytes = part_reader.read_text(0);
    let pair_list = match part_reader.view_part(1) {
        ValueView::ArrayItems(pair_list) => pair_list,
        ValueView::TextBytes(from_bytes) => {
            let into_bytes = part_reader.read_text(2);
            let byte_table = create_byte_table(from_bytes, into_bytes);
            return crate::text_changes::write_text(text_bytes.len(), make_text, |made_bytes| {
                for (made_byte, &text_byte) in made_bytes.iter_mut().zip(text_bytes) {
                    *made_byte = byte_table[usize::from(text_byte)];
                }
            });
        }
        _ => return give_text(Some(text_bytes), make_text).ok_or_else(fail_text),
    };
    if text_bytes.is_empty() {
        return give_text(Some(b""), make_text).ok_or_else(fail_text);
    }
    translate_pairs(text_bytes, pair_list, notice_list, give_notices)
}

/// What each byte becomes: the last of several that are the same counts.
#[inline(always)]
fn create_byte_table(from_bytes: &[u8], into_bytes: &[u8]) -> [u8; 256] {
    let mut byte_table = const {
        let mut byte_table = [0; 256];
        let mut byte_index = 0;
        while byte_index < 256 {
            byte_table[byte_index] = byte_index as u8;
            byte_index += 1;
        }
        byte_table
    };
    for (&from_byte, &into_byte) in from_bytes.iter().zip(into_bytes) {
        byte_table[usize::from(from_byte)] = into_byte;
    }
    byte_table
}

/// Which lengths the keys of `strtr`'s array have: a bit for each, and the
/// least and the largest.
struct KeyLengths {
    length_bits: [u64; 4],
    least_length: usize,
    most_length: usize,
    /// The bytes the keys start with.
    start_set: ByteSet,
}

impl KeyLengths {
    fn note_key(&mut self, key_bytes: &[u8], text_length: usize) {
        // PHP leaves out one that is longer than the string.
        let Some(&first_byte) = key_bytes.first() else {
            return;
        };
        if key_bytes.len() > text_length {
            return;
        }
        // The last bit stands for every longer one too.
        let bit_index = key_bytes.len().min(255);
        self.length_bits[bit_index / 64] |= 1 << (bit_index % 64);
        self.least_length = self.least_length.min(key_bytes.len());
        self.most_length = self.most_length.max(key_bytes.len());
        self.start_set.add_byte(first_byte);
    }

    #[inline(always)]
    fn has_length(&self, key_length: usize) -> bool {
        let bit_index = key_length.min(255);
        self.length_bits[bit_index / 64] >> (bit_index % 64) & 1 != 0
    }
}

/// The most pairs [`translate_few_pairs`] takes.
const FEW_PAIRS: usize = 4;

/// [`translate_pairs`] for a few pairs of strings, whose keys are compared
/// where they may be, longest first; `None`, with nothing done, for others.
#[inline(always)]
fn translate_few_pairs(text_bytes: &[u8], pair_list: ArrayView<'_>) -> Option<GivenItem> {
    let mut pair_items: [(&[u8], &[u8]); FEW_PAIRS] = [(b"", b""); FEW_PAIRS];
    let mut pair_count = 0;
    let mut next_place = pair_list.find_next_place(0);
    while let Some(place_index) = next_place {
        next_place = pair_list.find_next_place(place_index + 1);
        let crate::array_blocks::ArrayKey::TextKey(key_bytes) =
            pair_list.find_place_key(place_index)
        else {
            return None;
        };
        let ValueView::TextBytes(replacing_bytes) = pair_list
            .find_place_value(place_index)?
            .see_through()
            .view_value()
        else {
            return None;
        };
        if key_bytes.is_empty() {
            return None;
        }
        let mut pair_index = pair_count;
        while pair_index > 0 && pair_items[pair_index - 1].0.len() < key_bytes.len() {
            pair_items[pair_index] = pair_items[pair_index - 1];
            pair_index -= 1;
        }
        pair_items[pair_index] = (key_bytes, replacing_bytes);
        pair_count += 1;
    }
    let pair_items = &pair_items[..pair_count];
    let mut text_maker = TextMaker::create_maker();
    let mut copied_count = 0;
    for block_offset in (0..text_bytes.len()).step_by(16) {
        let mut found_places = find_any_places(
            text_bytes,
            block_offset,
            pair_items.iter().map(|(key_bytes, _)| key_bytes[0]),
        );
        while found_places != 0 {
            let byte_offset = block_offset + found_places.trailing_zeros() as usize;
            found_places &= found_places - 1;
            // Part of what was replaced already.
            if byte_offset < copied_count {
                continue;
            }
            let left_bytes = &text_bytes[byte_offset..];
            if let Some((key_bytes, replacing_bytes)) = pair_items
                .iter()
                .find(|(key_bytes, _)| left_bytes.starts_with(key_bytes))
            {
                text_maker.push_bytes(&text_bytes[copied_count..byte_offset]);
                text_maker.push_bytes(replacing_bytes);
                copied_count = byte_offset + key_bytes.len();
            }
        }
    }
    if copied_count == 0 {
        return Some(copy_text(text_bytes).ok_or_else(fail_text));
    }
    text_maker.push_bytes(&text_bytes[copied_count..]);
    Some(text_maker.finish_text())
}

/// `strtr` with an array: at each place the longest key that is there is
/// replaced, and what was put there isn't looked at again.
#[inline(never)]
fn translate_pairs(
    text_bytes: &[u8],
    pair_list: ArrayView<'_>,
    notice_list: &NoticeList,
    give_notices: &mut dyn FnMut(&NoticeList),
) -> GivenItem {
    if (2..=FEW_PAIRS).contains(&pair_list.count_elements())
        && let Some(given_item) = translate_few_pairs(text_bytes, pair_list)
    {
        return given_item;
    }
    let warn_empty = || {
        notice_list.add_notice(ValueNotice::TextCall(TextNotice::CallWarning(
            "strtr",
            "Ignoring replacement of empty string",
        )));
    };
    let is_single = pair_list.count_elements() == 1;
    let mut key_lengths = KeyLengths {
        length_bits: [0; 4],
        least_length: usize::MAX,
        most_length: 0,
        start_set: ByteSet::create_set(b""),
    };
    let mut next_place = pair_list.find_next_place(0);
    while let Some(place_index) = next_place {
        next_place = pair_list.find_next_place(place_index + 1);
        let mut integer_buffer = [0; 20];
        let key_bytes = match pair_list.find_place_key(place_index) {
            crate::array_blocks::ArrayKey::TextKey(key_bytes) => key_bytes,
            crate::array_blocks::ArrayKey::WholeNumber(key_number) => {
                format_integer(key_number, &mut integer_buffer)
            }
        };
        if is_single {
            let mut value_buffer = ValueBuffer::default();
            let replacing_view = pair_list
                .find_place_value(place_index)
                .map_or(ValueView::NullValue, |replacing_item| {
                    replacing_item.view_value()
                });
            let replacing_bytes = convert_element(replacing_view, &mut value_buffer, notice_list)?;
            if key_bytes.is_empty() {
                warn_empty();
            } else if let Some(made_item) =
                replace_places::<false>(text_bytes, (key_bytes, replacing_bytes), &mut 0, copy_text)
            {
                return made_item;
            }
            return copy_text(text_bytes).ok_or_else(fail_text);
        }
        if key_bytes.is_empty() {
            warn_empty();
            give_waiting(notice_list, give_notices);
        }
        key_lengths.note_key(key_bytes, text_bytes.len());
    }
    let mut text_maker = TextMaker::create_maker();
    let mut copied_count = 0;
    let mut byte_offset = 0;
    while byte_offset + key_lengths.least_length.min(text_bytes.len() + 1) <= text_bytes.len() {
        byte_offset += key_lengths
            .start_set
            .count_start::<false>(&text_bytes[byte_offset..]);
        let left_bytes = &text_bytes[byte_offset..];
        let mut key_length = key_lengths.most_length.min(left_bytes.len());
        let mut found_length = 0;
        while key_length >= key_lengths.least_length {
            if key_lengths.has_length(key_length)
                && let Some(replacing_item) =
                    pair_list.find_item(find_text_key(&left_bytes[..key_length]))
            {
                let mut value_buffer = ValueBuffer::default();
                let replacing_bytes = convert_element(
                    replacing_item.see_through().view_value(),
                    &mut value_buffer,
                    notice_list,
                )?;
                text_maker.push_bytes(&text_bytes[copied_count..byte_offset]);
                text_maker.push_bytes(replacing_bytes);
                give_waiting(notice_list, give_notices);
                copied_count = byte_offset + key_length;
                found_length = key_length;
                break;
            }
            key_length -= 1;
        }
        byte_offset += found_length.max(1);
    }
    if copied_count == 0 {
        return copy_text(text_bytes).ok_or_else(fail_text);
    }
    text_maker.push_bytes(&text_bytes[copied_count..]);
    text_maker.finish_text()
}

/// How many bytes the character at the start of `text_bytes`, not empty,
/// has as UTF-8, in which PHP reads values; `None` when it isn't one.
#[inline(always)]
fn measure_character(text_bytes: &[u8]) -> Option<usize> {
    if text_bytes[0] < 0x80 {
        return Some(1);
    }
    measure_long_character(text_bytes)
}

#[inline(never)]
fn measure_long_character(text_bytes: &[u8]) -> Option<usize> {
    let character_length = match text_bytes[0] {
        0xC2..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF4 => 4,
        _ => return None,
    };
    core::str::from_utf8(text_bytes.get(..character_length)?)
        .is_ok()
        .then_some(character_length)
}

/// How long a line is without its end: `\n`, `\r` or `\r\n`.
#[inline(always)]
fn count_line_bytes(line_bytes: &[u8]) -> usize {
    line_bytes.len()
        - match line_bytes {
            [.., 0x80..=0xFF, _] | [.., 0x80..=0xFF] => count_end_bytes(line_bytes),
            [.., b'\r', b'\n'] => 2,
            [.., b'\r' | b'\n'] => 1,
            _ => 0,
        }
}

/// How many bytes PHP takes off a line for its end when one of its last two
/// is no character of its own: the end is what the last two characters are,
/// and a byte that is part of none isn't looked at, but is one of those
/// taken off.
#[cold]
#[inline(never)]
fn count_end_bytes(line_bytes: &[u8]) -> usize {
    let mut last_bytes = [0, 0];
    let mut byte_offset = 0;
    while byte_offset < line_bytes.len() {
        let character_length = measure_character(&line_bytes[byte_offset..]);
        if character_length.is_some() {
            last_bytes = [last_bytes[1], line_bytes[byte_offset]];
        }
        byte_offset += character_length.unwrap_or(1);
    }
    match last_bytes {
        [b'\r', b'\n'] => 2,
        [_, b'\r' | b'\n'] => 1,
        _ => 0,
    }
}

/// `str_getcsv`.
pub(crate) fn read_fields(part_reader: &PartReader<'_, '_>, notice_list: &NoticeList) -> GivenItem {
    let read_byte =
        |argument_index: usize, usual_byte: u8| match part_reader.find_text(argument_index) {
            None => Ok(usual_byte),
            Some(&[given_byte]) => Ok(given_byte),
            Some(_) => Err(part_reader.refuse_value(argument_index, "be a single character")),
        };
    let separator_byte = read_byte(1, b',')?;
    let quote_byte = read_byte(2, b'"')?;
    let escape_byte = match part_reader.find_text(3) {
        None => {
            notice_list.add_notice(ValueNotice::DeprecatedUse(
                "str_getcsv(): the $escape parameter must be provided as its default value will change",
            ));
            Some(b'\\')
        }
        Some(b"") => None,
        Some(&[escape_byte]) => Some(escape_byte),
        Some(_) => {
            return Err(part_reader.refuse_value(3, "be empty or a single character"));
        }
    };
    let text_bytes = part_reader.read_text(0);
    let mut field_reader = FieldReader {
        text_bytes,
        line_length: count_line_bytes(text_bytes),
        byte_offset: 0,
        separator_byte,
        quote_byte,
        escape_byte,
    };
    let mut field_list = ArrayValue::create_empty();
    loop {
        field_reader.skip_spaces();
        if field_list.find_view().count_elements() == 0
            && field_reader.byte_offset == field_reader.line_length
        {
            // An empty line has one field, `null`.
            field_list
                .append_item(ItemValue::NULL_VALUE)
                .map_err(|_| fail_text())?;
            break;
        }
        let (field_item, is_last) = field_reader.read_field()?;
        field_list
            .append_item(field_item)
            .map_err(|_| fail_text())?;
        if is_last {
            break;
        }
    }
    Ok(ItemValue::create_array(field_list))
}

/// A line of values, and how far it was read.
struct FieldReader<'text> {
    text_bytes: &'text [u8],
    line_length: usize,
    byte_offset: usize,
    separator_byte: u8,
    quote_byte: u8,
    escape_byte: Option<u8>,
}

impl FieldReader<'_> {
    /// Leaves out the spaces before a quote.
    #[inline(always)]
    fn skip_spaces(&mut self) {
        if self.byte_offset >= self.line_length {
            return;
        }
        let space_count = self.text_bytes[self.byte_offset..]
            .iter()
            .take_while(|&&text_byte| {
                text_byte != self.separator_byte
                    && matches!(text_byte, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
            })
            .count();
        let quote_offset = self.byte_offset + space_count;
        if quote_offset < self.line_length && self.text_bytes[quote_offset] == self.quote_byte {
            self.byte_offset = quote_offset;
        }
    }

    /// The offset of the next separator, or of the line's end.
    #[inline(always)]
    fn find_field_end(&self, start_offset: usize) -> usize {
        if self.separator_byte >= 0x80 {
            return self.find_byte_end(start_offset);
        }
        find_first::<false>(
            &self.text_bytes[start_offset..self.line_length],
            &[self.separator_byte],
        )
        .map_or(self.line_length, |found_place| start_offset + found_place)
    }

    /// [`Self::find_field_end`] for a separator that may be part of a
    /// character, where PHP doesn't see it.
    #[cold]
    #[inline(never)]
    fn find_byte_end(&self, start_offset: usize) -> usize {
        let mut byte_offset = start_offset;
        while byte_offset < self.line_length {
            let character_length = self.measure_at(byte_offset);
            if character_length == 1 && self.text_bytes[byte_offset] == self.separator_byte {
                break;
            }
            byte_offset += character_length;
        }
        byte_offset
    }

    /// How many bytes PHP reads at once at an offset before the line's end.
    #[inline(always)]
    fn measure_at(&self, byte_offset: usize) -> usize {
        measure_character(&self.text_bytes[byte_offset..self.line_length]).unwrap_or(1)
    }

    /// The next field, and whether it is the last.
    fn read_field(&mut self) -> Result<(ItemValue, bool), FunctionFailure<'static>> {
        let has_quote = self.byte_offset < self.line_length
            && self.text_bytes[self.byte_offset] == self.quote_byte;
        if has_quote {
            return self.read_quoted();
        }
        let field_end = self.find_field_end(self.byte_offset);
        let field_bytes = &self.text_bytes[self.byte_offset..field_end];
        let field_item =
            copy_text(&field_bytes[..count_line_bytes(field_bytes)]).ok_or_else(fail_text)?;
        self.byte_offset = field_end + 1;
        Ok((field_item, field_end == self.line_length))
    }

    /// [`Self::read_field`] of one with quotes around it.
    fn read_quoted(&mut self) -> Result<(ItemValue, bool), FunctionFailure<'static>> {
        let mut text_maker = TextMaker::create_maker();
        let mut copied_offset = self.byte_offset + 1;
        let mut read_offset = copied_offset;
        // PHP measures what comes after the first quote as it did the quote.
        let mut character_length = self.measure_at(self.byte_offset);
        loop {
            let Some(&text_byte) = self.text_bytes[..self.line_length].get(read_offset) else {
                let mut left_offset = copied_offset.min(self.line_length);
                if read_offset == self.byte_offset + 1 && character_length == 1 {
                    // PHP reads one byte more after a quote that ends the
                    // line: that of the line's end, or the 0 after a string.
                    let end_byte = self.text_bytes.get(read_offset).copied().unwrap_or(0);
                    if end_byte == self.quote_byte {
                        left_offset = self.text_bytes.len();
                    } else if Some(end_byte) == self.escape_byte {
                        text_maker.push_bytes(&[end_byte]);
                    }
                }
                // No quote ends it: it has the end of the line too.
                text_maker.push_bytes(&self.text_bytes[left_offset..]);
                copied_offset = self.line_length;
                read_offset = self.line_length;
                break;
            };
            if character_length > 1 {
                read_offset = (read_offset + character_length).min(self.line_length);
            } else if text_byte == self.quote_byte {
                read_offset += 1;
                text_maker.push_bytes(&self.text_bytes[copied_offset..read_offset - 1]);
                copied_offset = read_offset;
                let is_doubled = self.text_bytes[..self.line_length].get(read_offset)
                    == Some(&self.quote_byte)
                    && self.measure_at(read_offset) == 1;
                if !is_doubled {
                    break;
                }
                // The second of two is a quote of the field.
                read_offset += 1;
            } else if Some(text_byte) == self.escape_byte {
                // Whatever is after it stays, itself too.
                read_offset += 1;
                if read_offset < self.line_length {
                    read_offset += self.measure_at(read_offset);
                }
            } else {
                read_offset += 1;
            }
            if read_offset < self.line_length {
                character_length = self.measure_at(read_offset);
            }
        }
        let field_end = self.find_field_end(read_offset);
        text_maker.push_bytes(&self.text_bytes[copied_offset..field_end]);
        self.byte_offset = field_end + 1;
        Ok((text_maker.finish_text()?, field_end == self.line_length))
    }
}
