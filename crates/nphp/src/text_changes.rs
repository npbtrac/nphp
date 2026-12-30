//! PHP's functions that make another string of one, or take one apart
//! (epic 20, story 4), written once for both modes. `text_parts.rs` lists
//! them with those of story 3, converts a call's values and calls
//! [`run_change`]; `text_lists.rs` has those that take or give an array,
//! `text_codes.rs` those that compare two strings, spell one by its sound
//! or take marks out of it.
//!
//! The same code does the quick calls: they are asked for with no way to
//! warn, and one that did or that failed is made again the long way.

#[cfg(not(nphp_runtime))]
use crate::array_items::use_random;
use crate::array_items::{ItemValue, KeyBlock};
use crate::php_messages::NoticeList;
use crate::seeded_source::{is_seeded, use_seeded};
#[cfg(nphp_runtime)]
use crate::text_cells::use_random;
use crate::text_codes::*;
use crate::text_lists::*;
use crate::text_maker::{TextMaker, TextPlace, fail_text};
use crate::text_parts::{GivenItem, PartReader, give_text};
use crate::text_searches::*;
use crate::value_rules::*;
use core::mem::ManuallyDrop;

/// The bytes `trim` takes away when a call names none: `" \n\r\t\v\0"`.
const TRIMMED_BYTES: u64 = 1 << b' ' | 1 << b'\n' | 1 << b'\r' | 1 << b'\t' | 1 << 0x0B | 1;
/// The bytes after which `ucwords` starts a word: `" \t\r\n\f\v"`.
const WORD_ENDS: &[u8] = b" \t\r\n\x0C\x0B";

/// `STR_PAD_LEFT`, `STR_PAD_RIGHT` and `STR_PAD_BOTH`.
const PAD_LEFT: i64 = 0;
const PAD_RIGHT: i64 = 1;
const PAD_BOTH: i64 = 2;

const POSITIVE_RULE: &str = "be greater than 0";
const LETTERS_RULE: &str = "be composed only of alphanumeric ASCII characters";
const FILLED_RULE: &str = "not be empty";

/// Which ends of a string `trim`, `ltrim` or `rtrim` looks at.
const fn finds_ends(part_number: i64) -> (bool, bool) {
    (
        !matches!(part_number, TRIM_END_FUNCTION | TRIM_END_ALIAS_FUNCTION),
        part_number != TRIM_START_FUNCTION,
    )
}

/// The usual calls of the functions that loops call most, of short strings:
/// before the general way reads the call's values into a list. Gives
/// `make_text` back, with nothing done, for any other call.
#[inline(always)]
pub(crate) fn run_short_change<'value, Place: TextPlace>(
    (part_number, argument_count): (i64, u32),
    read_argument: &impl Fn(u32) -> ValueView<'value>,
    make_text: Place,
) -> Result<Option<ItemValue>, Place> {
    let read_text = |argument_index: u32| match read_argument(argument_index) {
        ValueView::TextBytes(text_bytes) => Some(text_bytes),
        _ => None,
    };
    match (part_number, argument_count) {
        (
            TRIM_BOTH_FUNCTION | TRIM_START_FUNCTION | TRIM_END_FUNCTION | TRIM_END_ALIAS_FUNCTION,
            1,
        ) => {
            if let Some(text_bytes) = read_text(0) {
                let trimmed_text = trim_ends(text_bytes, finds_ends(part_number), is_usual_space);
                return Ok(give_text(Some(trimmed_text), make_text));
            }
        }
        (LOWER_TEXT_FUNCTION | UPPER_TEXT_FUNCTION, 1) => {
            if let Some(text_bytes) = read_text(0)
                && (2..=16).contains(&text_bytes.len())
            {
                let short_bytes = change_few_letters(text_bytes, part_number);
                return Ok(make_text.copy_text(&short_bytes[..text_bytes.len()]));
            }
        }
        (REPLACE_TEXTS_FUNCTION, 3) => {
            if let (Some(searched_bytes), Some(replacing_bytes), Some(text_bytes)) =
                (read_text(0), read_text(1), read_text(2))
            {
                let mut made_bytes: ReplacedRoom = [0; _];
                if let Some(made_length) =
                    replace_once(text_bytes, searched_bytes, replacing_bytes, &mut made_bytes)
                {
                    return Ok(give_text(Some(&made_bytes[..made_length]), make_text));
                }
            }
        }
        (PAD_TEXT_FUNCTION, 2..=4) => {
            let pad_text = match argument_count {
                2 => Some(&b" "[..]),
                _ => read_text(2),
            };
            let pad_side = match argument_count {
                4 => read_argument(3),
                _ => ValueView::IntegerNumber(PAD_RIGHT),
            };
            if let (
                Some(text_bytes),
                ValueView::IntegerNumber(wanted_length),
                Some(&[pad_byte]),
                ValueView::IntegerNumber(pad_side @ (PAD_LEFT | PAD_RIGHT)),
            ) = (read_text(0), read_argument(1), pad_text, pad_side)
            {
                if wanted_length <= text_bytes.len() as i64 {
                    return Ok(give_text(Some(text_bytes), make_text));
                }
                if wanted_length <= 8 {
                    let wanted_length = wanted_length as usize;
                    let made_bytes = if pad_side == PAD_LEFT {
                        pad_short::<true>(text_bytes, wanted_length, pad_byte)
                    } else {
                        pad_short::<false>(text_bytes, wanted_length, pad_byte)
                    };
                    return Ok(give_text(Some(&made_bytes[..wanted_length]), make_text));
                }
            }
        }
        (SPLIT_TEXT_FUNCTION, 2) => {
            if let (Some(&[separator_byte]), Some(text_bytes)) = (read_text(0), read_text(1))
                && let Some(short_block) = ShortBlock::create_block(text_bytes)
            {
                let found_places = short_block.find_byte_places(separator_byte);
                return Ok(split_short(text_bytes, found_places, make_text).ok());
            }
        }
        _ => {}
    }
    Err(make_text)
}

/// A string of 16 bytes at most as `strtolower` or `strtoupper` changes it,
/// and zeros after it.
#[inline(always)]
fn change_few_letters(text_bytes: &[u8], part_number: i64) -> [u8; 16] {
    if part_number == LOWER_TEXT_FUNCTION {
        change_short_case::<false>(text_bytes)
    } else {
        change_short_case::<true>(text_bytes)
    }
}

/// What the function gives, or the error PHP throws. `make_text` makes the
/// string when it is a part of another; `give_notices` takes the warnings
/// while an array's elements are converted. With a constant for the number,
/// only what that function does is left of it.
#[inline(always)]
pub(crate) fn run_change(
    part_reader: &PartReader<'_, '_>,
    part_number: i64,
    notice_list: &NoticeList,
    give_notices: &mut dyn FnMut(&NoticeList),
    make_text: impl TextPlace,
) -> GivenItem {
    let first_text = part_reader.read_text(0);
    let create_count = |whole_number: i64| Ok(ItemValue::create_integer(whole_number));
    match part_number {
        TRIM_BOTH_FUNCTION | TRIM_START_FUNCTION | TRIM_END_FUNCTION | TRIM_END_ALIAS_FUNCTION => {
            let trimmed_ends = finds_ends(part_number);
            let trimmed_text = match part_reader.find_text(1) {
                None => trim_ends(first_text, trimmed_ends, is_usual_space),
                Some(&[only_byte]) => {
                    trim_ends(first_text, trimmed_ends, |text_byte| text_byte == only_byte)
                }
                Some(list_bytes) => {
                    let byte_set = part_reader.read_set(list_bytes, notice_list);
                    trim_ends(first_text, trimmed_ends, |text_byte| {
                        byte_set.has_byte(text_byte)
                    })
                }
            };
            give_text(Some(trimmed_text), make_text).ok_or_else(fail_text)
        }
        LOWER_TEXT_FUNCTION | UPPER_TEXT_FUNCTION => {
            let change_bytes = |made_bytes: &mut [u8]| {
                if part_number == LOWER_TEXT_FUNCTION {
                    change_case::<false>(first_text, made_bytes);
                } else {
                    change_case::<true>(first_text, made_bytes);
                }
            };
            // A few letters are changed at once, then written at once.
            if (2..=16).contains(&first_text.len()) {
                let short_bytes = change_few_letters(first_text, part_number);
                return make_text
                    .copy_text(&short_bytes[..first_text.len()])
                    .ok_or_else(fail_text);
            }
            write_text(first_text.len(), make_text, change_bytes)
        }
        UPPER_FIRST_FUNCTION | LOWER_FIRST_FUNCTION => {
            write_text(first_text.len(), make_text, |made_bytes| {
                made_bytes.copy_from_slice(first_text);
                if let Some(first_byte) = made_bytes.first_mut() {
                    *first_byte = if part_number == UPPER_FIRST_FUNCTION {
                        first_byte.to_ascii_uppercase()
                    } else {
                        first_byte.to_ascii_lowercase()
                    };
                }
            })
        }
        UPPER_WORDS_FUNCTION => {
            // Of an empty string PHP doesn't look at the list.
            let end_set = match part_reader.find_text(1) {
                Some(list_bytes) if !first_text.is_empty() => {
                    part_reader.read_set(list_bytes, notice_list)
                }
                _ => ByteSet::create_set(WORD_ENDS),
            };
            write_text(first_text.len(), make_text, |made_bytes| {
                let mut starts_word = true;
                for (made_byte, &text_byte) in made_bytes.iter_mut().zip(first_text) {
                    *made_byte = if starts_word {
                        text_byte.to_ascii_uppercase()
                    } else {
                        text_byte
                    };
                    // PHP looks at the byte once it is changed.
                    starts_word = end_set.has_byte(*made_byte);
                }
            })
        }
        ROTATE_LETTERS_FUNCTION => write_text(first_text.len(), make_text, |made_bytes| {
            for (made_byte, &text_byte) in made_bytes.iter_mut().zip(first_text) {
                *made_byte = match text_byte | 0x20 {
                    b'a'..=b'm' => text_byte + 13,
                    b'n'..=b'z' => text_byte - 13,
                    _ => text_byte,
                };
            }
        }),
        REVERSE_TEXT_FUNCTION => write_text(first_text.len(), make_text, |made_bytes| {
            for (made_byte, &text_byte) in made_bytes.iter_mut().zip(first_text.iter().rev()) {
                *made_byte = text_byte;
            }
        }),
        REPEAT_TEXT_FUNCTION => {
            let Ok(repeat_count) = usize::try_from(part_reader.read_number(1)) else {
                return Err(part_reader.refuse_value(1, "be greater than or equal to 0"));
            };
            let made_length = join_lengths(first_text.len(), repeat_count, 0);
            write_text(made_length, make_text, |made_bytes| {
                fill_repeated(made_bytes, first_text);
            })
        }
        PAD_TEXT_FUNCTION => pad_text(part_reader, make_text),
        WRAP_WORDS_FUNCTION => wrap_words(part_reader, make_text),
        BREAK_LINES_FUNCTION => {
            // Not given, it is true.
            let break_mark: &[u8] = match part_reader.is_false(1) {
                true => b"<br>",
                false => b"<br />",
            };
            break_lines(first_text, break_mark, make_text)
        }
        SPLIT_CHUNKS_FUNCTION => {
            let chunk_length = part_reader.find_number(1).unwrap_or(76);
            if chunk_length <= 0 {
                return Err(part_reader.refuse_value(1, POSITIVE_RULE));
            }
            let chunk_end = part_reader.find_text(2).unwrap_or(b"\r\n");
            let chunk_length = chunk_length as usize;
            // An empty string has one, of no bytes.
            let chunk_count = first_text.len().div_ceil(chunk_length).max(1);
            let made_length = join_lengths(chunk_end.len(), chunk_count, first_text.len());
            write_text(made_length, make_text, |made_bytes| {
                let mut left_text = first_text;
                for made_chunk in made_bytes.chunks_mut(
                    chunk_length
                        .saturating_add(chunk_end.len())
                        .min(made_length.max(1)),
                ) {
                    let copied_count = left_text.len().min(chunk_length);
                    let (copied_text, rest_text) = left_text.split_at(copied_count);
                    left_text = rest_text;
                    let (chunk_text, written_end) = made_chunk.split_at_mut(copied_count);
                    chunk_text.copy_from_slice(copied_text);
                    written_end.copy_from_slice(chunk_end);
                }
            })
        }
        SHUFFLE_TEXT_FUNCTION => write_text(first_text.len(), make_text, |made_bytes| {
            made_bytes.copy_from_slice(first_text);
            for last_index in (1..made_bytes.len()).rev() {
                made_bytes.swap(last_index, pick_place(last_index));
            }
        }),
        INCREMENT_TEXT_FUNCTION | DECREMENT_TEXT_FUNCTION => {
            if first_text.is_empty() {
                return Err(part_reader.refuse_value(0, FILLED_RULE));
            }
            if !first_text.iter().all(u8::is_ascii_alphanumeric) {
                return Err(part_reader.refuse_value(0, LETTERS_RULE));
            }
            if part_number == INCREMENT_TEXT_FUNCTION {
                increment_text(first_text)
            } else {
                decrement_text(first_text)
            }
        }
        TRANSLATE_TEXT_FUNCTION => {
            translate_text(part_reader, notice_list, give_notices, make_text)
        }
        REPLACE_TEXTS_FUNCTION
        | REPLACE_ANY_CASE_FUNCTION
        | COUNT_REPLACED_FUNCTION
        | COUNT_REPLACED_ANY_CASE_FUNCTION => {
            let gives_count = matches!(
                part_number,
                COUNT_REPLACED_FUNCTION | COUNT_REPLACED_ANY_CASE_FUNCTION
            );
            let mut replaced_count = 0;
            let made_item = if matches!(
                part_number,
                REPLACE_TEXTS_FUNCTION | COUNT_REPLACED_FUNCTION
            ) {
                replace_texts::<false>(
                    part_reader,
                    &mut replaced_count,
                    notice_list,
                    give_notices,
                    make_text,
                )?
            } else {
                replace_texts::<true>(
                    part_reader,
                    &mut replaced_count,
                    notice_list,
                    give_notices,
                    make_text,
                )?
            };
            if gives_count {
                return create_pair(made_item, ItemValue::create_integer(replaced_count));
            }
            Ok(made_item)
        }
        JOIN_ITEMS_FUNCTION | JOIN_ITEMS_ALIAS_FUNCTION => {
            join_items(part_reader, notice_list, give_notices, make_text)
        }
        SPLIT_TEXT_FUNCTION => {
            if first_text.is_empty() {
                return Err(part_reader.refuse_value(0, FILLED_RULE));
            }
            split_text(
                part_reader.read_text(1),
                first_text,
                part_reader.find_number(2).unwrap_or(i64::MAX),
                make_text,
            )
        }
        LIST_PIECES_FUNCTION => {
            let piece_length = part_reader.find_number(1).unwrap_or(1);
            if piece_length <= 0 {
                return Err(part_reader.refuse_value(1, POSITIVE_RULE));
            }
            list_pieces(first_text, piece_length as usize)
        }
        READ_FIELDS_FUNCTION => read_fields(part_reader, notice_list),
        COUNT_ALIKE_FUNCTION => create_count(count_alike(first_text, part_reader.read_text(1))),
        MEASURE_ALIKE_FUNCTION => {
            let second_text = part_reader.read_text(1);
            let alike_count = count_alike(first_text, second_text);
            let whole_length = first_text.len() + second_text.len();
            let alike_percent = if whole_length == 0 {
                0.0
            } else {
                alike_count as f64 * 200.0 / whole_length as f64
            };
            create_pair(
                ItemValue::create_integer(alike_count),
                ItemValue::create_number(NumberValue::FloatNumber(alike_percent)),
            )
        }
        MEASURE_DISTANCE_FUNCTION => {
            let read_cost = |argument_index| part_reader.find_number(argument_index).unwrap_or(1);
            measure_distance(
                first_text,
                part_reader.read_text(1),
                [read_cost(2), read_cost(3), read_cost(4)],
            )
            .map(ItemValue::create_integer)
            .ok_or_else(fail_text)
        }
        SOUND_CODE_FUNCTION => {
            give_text(Some(&find_sound_code(first_text)), make_text).ok_or_else(fail_text)
        }
        PHONE_CODE_FUNCTION => {
            let Ok(most_count) = usize::try_from(part_reader.read_number(1)) else {
                return Err(part_reader.refuse_value(1, "be greater than or equal to 0"));
            };
            spell_phones(first_text, most_count)
        }
        REORDER_HEBREW_FUNCTION => reorder_hebrew(first_text, part_reader.read_number(1)),
        _ => strip_tags(part_reader, notice_list, give_notices),
    }
}

/// A string of `made_length` bytes that `write_bytes` writes.
#[inline(always)]
pub(crate) fn write_text(
    made_length: usize,
    make_text: impl TextPlace,
    write_bytes: impl FnOnce(&mut [u8]),
) -> GivenItem {
    make_text
        .fill_text(made_length, write_bytes)
        .ok_or_else(fail_text)
}

/// A number from 0 to `last_number`, none more likely than another: the
/// seed's, when the script gave one.
fn pick_place(last_number: usize) -> usize {
    if is_seeded()
        && let Some(picked_number) =
            use_seeded(|seeded_source| seeded_source.pick_from(0, last_number as u64 + 1))
    {
        return picked_number as usize;
    }
    use_random(|random_source| random_source.pick_from(0, last_number as u64 + 1) as usize)
}

/// How long `part_count` parts and `other_length` bytes are together: more
/// than there can be memory for when that is no number.
pub(crate) fn join_lengths(part_length: usize, part_count: usize, other_length: usize) -> usize {
    const TOO_LONG: usize = 1 << 40;
    part_length
        .checked_mul(part_count)
        .and_then(|joined_length| joined_length.checked_add(other_length))
        .map_or(TOO_LONG, |joined_length| joined_length.min(TOO_LONG))
}

/// Whether `trim` takes a byte away when its call names none.
#[inline(always)]
fn is_usual_space(text_byte: u8) -> bool {
    text_byte <= b' ' && TRIMMED_BYTES >> text_byte & 1 != 0
}

/// A string without the bytes at its ends that `is_trimmed` tells.
#[inline(always)]
fn trim_ends(
    text_bytes: &[u8],
    (from_start, from_end): (bool, bool),
    is_trimmed: impl Fn(u8) -> bool,
) -> &[u8] {
    let mut left_bytes = text_bytes;
    if from_start {
        while let [first_byte, rest_bytes @ ..] = left_bytes
            && is_trimmed(*first_byte)
        {
            left_bytes = rest_bytes;
        }
    }
    if from_end {
        while let [rest_bytes @ .., last_byte] = left_bytes
            && is_trimmed(*last_byte)
        {
            left_bytes = rest_bytes;
        }
    }
    left_bytes
}

/// Fills bytes with a string over and over, the last time as far as there
/// is room.
#[inline(always)]
fn fill_repeated(filled_bytes: &mut [u8], repeated_bytes: &[u8]) {
    match repeated_bytes {
        [] => {}
        &[repeated_byte] => filled_bytes.fill(repeated_byte),
        _ => {
            let filled_length = filled_bytes.len();
            let mut written_count = repeated_bytes.len().min(filled_length);
            filled_bytes[..written_count].copy_from_slice(&repeated_bytes[..written_count]);
            // What is written is written again after itself.
            while written_count < filled_length {
                let copied_count = written_count.min(filled_length - written_count);
                filled_bytes.copy_within(..copied_count, written_count);
                written_count += copied_count;
            }
        }
    }
}

/// `str_pad`.
#[inline(always)]
fn pad_text(part_reader: &PartReader<'_, '_>, make_text: impl TextPlace) -> GivenItem {
    let text_bytes = part_reader.read_text(0);
    let wanted_length = part_reader.read_number(1);
    if wanted_length <= text_bytes.len() as i64 {
        return give_text(Some(text_bytes), make_text).ok_or_else(fail_text);
    }
    let pad_bytes = part_reader.find_text(2).unwrap_or(b" ");
    if pad_bytes.is_empty() {
        return Err(part_reader.refuse_value(2, FILLED_RULE));
    }
    let pad_count = wanted_length as usize - text_bytes.len();
    let left_count = match part_reader.find_number(3).unwrap_or(PAD_RIGHT) {
        PAD_LEFT => pad_count,
        PAD_RIGHT => 0,
        PAD_BOTH => pad_count / 2,
        _ => {
            return Err(
                part_reader.refuse_value(3, "be STR_PAD_LEFT, STR_PAD_RIGHT, or STR_PAD_BOTH")
            );
        }
    };
    write_text(wanted_length as usize, make_text, |made_bytes| {
        let (left_bytes, rest_bytes) = made_bytes.split_at_mut(left_count);
        let (copied_bytes, right_bytes) = rest_bytes.split_at_mut(text_bytes.len());
        fill_repeated(left_bytes, pad_bytes);
        copied_bytes.copy_from_slice(text_bytes);
        fill_repeated(right_bytes, pad_bytes);
    })
}

/// `wordwrap`.
#[inline(always)]
fn wrap_words(part_reader: &PartReader<'_, '_>, make_text: impl TextPlace) -> GivenItem {
    let text_bytes = part_reader.read_text(0);
    let line_length = part_reader.find_number(1).unwrap_or(75);
    let break_bytes = part_reader.find_text(2).unwrap_or(b"\n");
    let cuts_words = part_reader.is_true(3);
    if text_bytes.is_empty() {
        return give_text(Some(b""), make_text).ok_or_else(fail_text);
    }
    if break_bytes.is_empty() {
        return Err(part_reader.refuse_value(2, FILLED_RULE));
    }
    if line_length == 0 && cuts_words {
        return Err(FunctionFailure::TextCall(TextCallFailure::ValueRule(
            part_reader.find_spot(3),
            "cannot be true when argument #2 ($width) is 0",
        )));
    }
    if let &[break_byte] = break_bytes
        && !cuts_words
    {
        // A space becomes the break: the string stays as long as it is.
        return write_text(text_bytes.len(), make_text, |made_bytes| {
            made_bytes.copy_from_slice(text_bytes);
            let mut line_start = 0;
            let mut last_space = 0;
            for (byte_index, &text_byte) in text_bytes.iter().enumerate() {
                let is_full = || (byte_index - line_start) as i64 >= line_length;
                if text_byte == break_byte {
                    line_start = byte_index + 1;
                    last_space = line_start;
                } else if text_byte == b' ' {
                    if is_full() {
                        made_bytes[byte_index] = break_byte;
                        line_start = byte_index + 1;
                    }
                    last_space = byte_index;
                } else if is_full() && line_start != last_space {
                    made_bytes[last_space] = break_byte;
                    line_start = last_space + 1;
                }
            }
        });
    }
    wrap_long_words(text_bytes, line_length, break_bytes, cuts_words)
}

/// `wordwrap` with a break of several bytes, or one that cuts words.
fn wrap_long_words(
    text_bytes: &[u8],
    line_length: i64,
    break_bytes: &[u8],
    cuts_words: bool,
) -> GivenItem {
    // PHP compares no byte of the break after a zero byte.
    let compared_count = break_bytes
        .iter()
        .position(|&break_byte| break_byte == 0)
        .map_or(break_bytes.len(), |zero_index| zero_index + 1);
    let mut text_maker = TextMaker::create_maker();
    let mut line_start = 0;
    let mut last_space = 0;
    let mut byte_index = 0;
    while byte_index < text_bytes.len() {
        // Below zero after a line that was cut right before a space.
        let is_full = byte_index as i64 - line_start as i64 >= line_length;
        // Where the line ends, and where the next one starts.
        let mut found_end = None;
        if byte_index + break_bytes.len() <= text_bytes.len()
            && text_bytes[byte_index..].starts_with(&break_bytes[..compared_count])
        {
            text_maker.push_bytes(&text_bytes[line_start..byte_index + break_bytes.len()]);
            byte_index += break_bytes.len() - 1;
            line_start = byte_index + 1;
            last_space = line_start;
        } else if text_bytes[byte_index] == b' ' {
            if is_full {
                found_end = Some((byte_index, byte_index + 1));
            }
            last_space = byte_index;
        } else if is_full && cuts_words && line_start >= last_space {
            found_end = Some((byte_index, byte_index));
            last_space = byte_index;
        } else if is_full && line_start < last_space {
            found_end = Some((last_space, last_space + 1));
            last_space += 1;
        }
        if let Some((line_end, next_start)) = found_end {
            text_maker.push_bytes(&text_bytes[line_start..line_end]);
            text_maker.push_bytes(break_bytes);
            line_start = next_start;
        }
        byte_index += 1;
    }
    text_maker.push_bytes(text_bytes.get(line_start..).unwrap_or_default());
    text_maker.finish_text()
}

/// `nl2br`: a mark before each end of a line, of one byte or two.
#[inline(always)]
fn break_lines(text_bytes: &[u8], break_mark: &[u8], make_text: impl TextPlace) -> GivenItem {
    let end_set = ByteSet::create_set(b"\r\n");
    let first_length = end_set.count_start::<false>(text_bytes);
    if first_length == text_bytes.len() {
        return give_text(Some(text_bytes), make_text).ok_or_else(fail_text);
    }
    let mut text_maker = TextMaker::create_maker();
    let (mut left_bytes, mut line_length) = (text_bytes, first_length);
    while line_length < left_bytes.len() {
        text_maker.push_bytes(&left_bytes[..line_length]);
        text_maker.push_bytes(break_mark);
        let end_length = match left_bytes[line_length..] {
            [b'\r', b'\n', ..] | [b'\n', b'\r', ..] => 2,
            _ => 1,
        };
        text_maker.push_bytes(&left_bytes[line_length..line_length + end_length]);
        left_bytes = &left_bytes[line_length + end_length..];
        line_length = end_set.count_start::<false>(left_bytes);
    }
    text_maker.push_bytes(left_bytes);
    text_maker.finish_text()
}

/// `str_increment`: the next one, as `++` counts letters and digits.
fn increment_text(text_bytes: &[u8]) -> GivenItem {
    let wrapped_count = text_bytes
        .iter()
        .rev()
        .take_while(|text_byte| matches!(text_byte, b'z' | b'Z' | b'9'))
        .count();
    let kept_count = text_bytes.len() - wrapped_count;
    let added_count = usize::from(kept_count == 0);
    ItemValue::create_exact(text_bytes.len() + added_count, |made_bytes| {
        let (added_bytes, counted_bytes) = made_bytes.split_at_mut(added_count);
        counted_bytes.copy_from_slice(text_bytes);
        for wrapped_byte in &mut counted_bytes[kept_count..] {
            *wrapped_byte = find_first_byte(*wrapped_byte);
        }
        match kept_count.checked_sub(1) {
            Some(changed_index) => counted_bytes[changed_index] += 1,
            // One more: `Zz` is followed by `AAa`, and 99 by 100.
            None => {
                added_bytes[0] = match counted_bytes[0] {
                    b'0' => b'1',
                    first_byte => first_byte,
                }
            }
        }
    })
    .ok_or_else(fail_text)
}

/// The byte a letter or digit counts from: `a`, `A` or `0`.
fn find_first_byte(counted_byte: u8) -> u8 {
    match counted_byte {
        b'0'..=b'9' => b'0',
        b'A'..=b'Z' => b'A',
        _ => b'a',
    }
}

/// A copy of a string that is never let go of, for the message of an error,
/// which ends the script; `None` past a memory limit.
#[cold]
fn keep_bytes(text_bytes: &[u8]) -> Option<&'static [u8]> {
    let kept_item =
        ManuallyDrop::new(KeyBlock::copy_bytes(text_bytes).map(ItemValue::create_text)?);
    let ValueView::TextBytes(kept_bytes) = kept_item.view_value() else {
        return None;
    };
    // Safety: the block stays, as nothing drops the value.
    Some(unsafe { core::slice::from_raw_parts(kept_bytes.as_ptr(), kept_bytes.len()) })
}

/// `str_decrement`: the one before.
fn decrement_text(text_bytes: &[u8]) -> GivenItem {
    let refuse_text = || {
        Err(match keep_bytes(text_bytes) {
            Some(kept_bytes) => FunctionFailure::TextCall(TextCallFailure::BelowRange(kept_bytes)),
            None => fail_text(),
        })
    };
    let wrapped_count = text_bytes
        .iter()
        .rev()
        .take_while(|text_byte| matches!(text_byte, b'a' | b'A' | b'0'))
        .count();
    let kept_count = text_bytes.len() - wrapped_count;
    if text_bytes[0] == b'0' || (kept_count == 0 && text_bytes.len() == 1) {
        return refuse_text();
    }
    // `aa` is after `z`, and 10 after 9.
    let is_shorter = kept_count == 0 || (kept_count == 1 && text_bytes[0] == b'1');
    let lost_count = usize::from(is_shorter && text_bytes.len() > 1);
    ItemValue::create_exact(text_bytes.len() - lost_count, |made_bytes| {
        for (byte_index, (made_byte, &text_byte)) in
            (lost_count..).zip(made_bytes.iter_mut().zip(&text_bytes[lost_count..]))
        {
            *made_byte = if byte_index + 1 == kept_count {
                text_byte - 1
            } else if byte_index < kept_count {
                text_byte
            } else if text_byte == b'0' {
                b'9'
            } else {
                text_byte + 25
            };
        }
    })
    .ok_or_else(fail_text)
}
