//! PHP's functions that say how alike two strings are, spell one by its
//! sound, or take a page's marks out of it (epic 20, story 4), for both
//! modes. `text_changes.rs` calls them.

use crate::array_items::{ItemValue, allocate_bytes, release_bytes};
use crate::php_messages::NoticeList;
use crate::text_maker::{TextMaker, fail_text};
use crate::text_parts::{GivenItem, PartReader, convert_element};
use crate::text_searches::*;
use crate::value_rules::*;

/// How long the shorter string of `levenshtein` may be to have a bit of one
/// number for each of its bytes.
const WORD_BITS: usize = 64;

/// `similar_text`: the longest part both have, and the same of what is
/// before it and what is after it.
pub(crate) fn count_alike(first_bytes: &[u8], second_bytes: &[u8]) -> i64 {
    let (mut first_left, mut second_left) = (first_bytes, second_bytes);
    let mut alike_count = 0;
    loop {
        let (mut longest_count, mut found_count) = (0, 0);
        let mut found_places = (0, 0);
        for first_place in 0..first_left.len() {
            let first_part = &first_left[first_place..];
            // Nothing longer is left.
            if first_part.len() <= longest_count {
                break;
            }
            for second_place in 0..second_left.len().saturating_sub(longest_count) {
                let second_part = &second_left[second_place..];
                // It can't be longer than the longest so far.
                if first_part.get(longest_count) != second_part.get(longest_count) {
                    continue;
                }
                let same_count = first_part
                    .iter()
                    .zip(second_part)
                    .take_while(|(first_byte, second_byte)| first_byte == second_byte)
                    .count();
                if same_count > longest_count {
                    longest_count = same_count;
                    found_count += 1;
                    found_places = (first_place, second_place);
                    if first_part.len() <= longest_count {
                        break;
                    }
                }
            }
        }
        if longest_count == 0 {
            return alike_count;
        }
        alike_count += longest_count as i64;
        let (first_place, second_place) = found_places;
        if first_place > 0 && second_place > 0 && found_count > 1 {
            alike_count += count_alike(&first_left[..first_place], &second_left[..second_place]);
        }
        first_left = &first_left[first_place + longest_count..];
        second_left = &second_left[second_place + longest_count..];
    }
}

/// `levenshtein`, with what it costs to put a byte in, to replace one and
/// to take one out; `None` without the memory for it.
pub(crate) fn measure_distance(
    first_bytes: &[u8],
    second_bytes: &[u8],
    [insert_cost, replace_cost, delete_cost]: [i64; 3],
) -> Option<i64> {
    if first_bytes.is_empty() {
        return Some((second_bytes.len() as i64).wrapping_mul(insert_cost));
    }
    if second_bytes.is_empty() {
        return Some((first_bytes.len() as i64).wrapping_mul(delete_cost));
    }
    let is_even = insert_cost == replace_cost && replace_cost == delete_cost;
    let (first_bytes, second_bytes) = if is_even && first_bytes.len() < second_bytes.len() {
        (second_bytes, first_bytes)
    } else {
        (first_bytes, second_bytes)
    };
    if is_even && insert_cost == 1 && second_bytes.len() <= WORD_BITS {
        return Some(measure_short(first_bytes, second_bytes));
    }
    let row_size = (second_bytes.len() + 1) * size_of::<i64>();
    let row_start = allocate_bytes(row_size).cast::<i64>();
    if row_start.is_null() {
        return None;
    }
    let mut row_cost = 0i64;
    // Safety: the row has a number for each byte of the second string and
    // one more, each written here before it is read; it is let go of once.
    let cost_row = unsafe {
        for row_index in 0..=second_bytes.len() {
            row_start.add(row_index).write(row_cost);
            row_cost = row_cost.wrapping_add(insert_cost);
        }
        core::slice::from_raw_parts_mut(row_start, second_bytes.len() + 1)
    };
    for &first_byte in first_bytes {
        // The one above on the left, and the one on the left.
        let mut corner_cost = cost_row[0];
        let mut left_cost = corner_cost.wrapping_add(delete_cost);
        cost_row[0] = left_cost;
        for (cost_place, &second_byte) in cost_row[1..].iter_mut().zip(second_bytes) {
            let upper_cost = *cost_place;
            let same_cost = if first_byte == second_byte {
                corner_cost
            } else {
                corner_cost.wrapping_add(replace_cost)
            };
            left_cost = same_cost
                .min(upper_cost.wrapping_add(delete_cost))
                .min(left_cost.wrapping_add(insert_cost));
            *cost_place = left_cost;
            corner_cost = upper_cost;
        }
    }
    let whole_cost = cost_row[second_bytes.len()];
    // Safety: as above; nothing reads the row any more.
    unsafe { release_bytes(row_start.cast(), row_size) };
    Some(whole_cost)
}

/// [`measure_distance`] where each change costs 1 and the second string,
/// not empty, has 64 bytes at most: a column of the costs is two numbers,
/// with a bit where one is 1 more than the one above it, or 1 less (Myers,
/// "A fast bit-vector algorithm for approximate string matching", 1999).
fn measure_short(first_bytes: &[u8], second_bytes: &[u8]) -> i64 {
    // Up to 16 bytes are compared at once, with no table to clear.
    if let Some(short_block) = ShortBlock::create_block(second_bytes) {
        return count_changes(first_bytes, second_bytes.len(), |first_byte| {
            u64::from(short_block.find_byte_places(first_byte))
        });
    }
    // Where each byte is in the second string.
    let mut byte_places = [0u64; 256];
    for (byte_index, &second_byte) in second_bytes.iter().enumerate() {
        byte_places[usize::from(second_byte)] |= 1 << byte_index;
    }
    count_changes(first_bytes, second_bytes.len(), |first_byte| {
        byte_places[usize::from(first_byte)]
    })
}

/// The loop of [`measure_short`]: `find_places` gives a bit for each place
/// of the second string that has a byte.
#[inline(always)]
fn count_changes(
    first_bytes: &[u8],
    second_length: usize,
    find_places: impl Fn(u8) -> u64,
) -> i64 {
    let last_bit = second_length - 1;
    let (mut upper_places, mut lower_places) = (u64::MAX, 0u64);
    let mut whole_cost = second_length as i64;
    for &first_byte in first_bytes {
        let same_places = find_places(first_byte);
        let vertical_places = same_places | lower_places;
        let cross_places =
            ((same_places & upper_places).wrapping_add(upper_places) ^ upper_places) | same_places;
        let more_places = lower_places | !(cross_places | upper_places);
        let less_places = upper_places & cross_places;
        whole_cost += (more_places >> last_bit & 1) as i64;
        whole_cost -= (less_places >> last_bit & 1) as i64;
        let more_places = more_places << 1 | 1;
        upper_places = less_places << 1 | !(vertical_places | more_places);
        lower_places = more_places & vertical_places;
    }
    whole_cost
}

/// `soundex`: the first letter, and a digit for each of three sounds.
pub(crate) fn find_sound_code(text_bytes: &[u8]) -> [u8; 4] {
    /// The digit of each letter, 0 for one with no sound of its own.
    const LETTER_SOUNDS: &[u8; 26] = b"\x00123\x0012\x00\x0022455\x0012623\x001\x002\x002";
    let mut code_bytes = *b"0000";
    let mut code_length = 0;
    let mut last_sound = 0;
    for text_byte in text_bytes.iter().filter(|byte| byte.is_ascii_alphabetic()) {
        let upper_letter = text_byte.to_ascii_uppercase();
        let letter_sound = LETTER_SOUNDS[usize::from(upper_letter - b'A')];
        if code_length == 0 {
            code_bytes[0] = upper_letter;
            code_length = 1;
        } else if letter_sound != last_sound && letter_sound != 0 {
            code_bytes[code_length] = letter_sound;
            code_length += 1;
        }
        last_sound = letter_sound;
        if code_length == code_bytes.len() {
            break;
        }
    }
    code_bytes
}

/// The letters `metaphone` asks for, by a bit each.
const VOWEL_LETTERS: u32 = list_letters(b"AEIOU");
/// `C` and `G` are soft before these.
const SOFT_LETTERS: u32 = list_letters(b"EIY");
/// An `H` after one of these has no sound of its own.
const JOINED_LETTERS: u32 = list_letters(b"CGPST");
/// `GH` isn't an F three letters after these.
const SILENT_LETTERS: u32 = list_letters(b"BDH");

const fn list_letters(letter_bytes: &[u8]) -> u32 {
    let mut letter_bits = 0;
    let mut letter_index = 0;
    while letter_index < letter_bytes.len() {
        letter_bits |= 1 << (letter_bytes[letter_index] - b'A');
        letter_index += 1;
    }
    letter_bits
}

/// Whether a capital letter, or any other byte, is one of a list.
fn is_listed(letter_byte: u8, letter_bits: u32) -> bool {
    letter_byte.is_ascii_uppercase() && letter_bits >> (letter_byte - b'A') & 1 != 0
}

/// `metaphone`: how a word sounds in English, up to `most_count` sounds, or
/// all for 0.
pub(crate) fn spell_phones(text_bytes: &[u8], most_count: usize) -> GivenItem {
    // PHP stops at a zero byte.
    let text_length = text_bytes
        .iter()
        .position(|&text_byte| text_byte == 0)
        .unwrap_or(text_bytes.len());
    let text_bytes = &text_bytes[..text_length];
    let read_letter = |byte_index: usize| {
        text_bytes
            .get(byte_index)
            .copied()
            .unwrap_or(0)
            .to_ascii_uppercase()
    };
    let mut text_maker = TextMaker::create_maker();
    let Some(mut byte_index) = text_bytes.iter().position(u8::is_ascii_alphabetic) else {
        return text_maker.finish_text();
    };
    let mut phone_count = 0;
    let mut push_phone = |text_maker: &mut TextMaker<'_>, phone_byte: u8| {
        text_maker.push_byte(phone_byte);
        phone_count += 1;
        phone_count
    };
    let next_letter = read_letter(byte_index + 1);
    // The first sound, and how many letters it takes.
    let (first_phone, taken_count) = match read_letter(byte_index) {
        b'A' if next_letter == b'E' => (b'E', 2),
        b'G' | b'K' | b'P' if next_letter == b'N' => (b'N', 2),
        b'W' if next_letter == b'R' => (b'R', 2),
        b'W' if next_letter == b'H' || is_listed(next_letter, VOWEL_LETTERS) => (b'W', 2),
        b'X' => (b'S', 1),
        first_letter if is_listed(first_letter, VOWEL_LETTERS) => (first_letter, 1),
        _ => (0, 0),
    };
    let mut made_count = 0;
    if taken_count > 0 {
        made_count = push_phone(&mut text_maker, first_phone);
        byte_index += taken_count;
    }
    while byte_index < text_bytes.len() && (most_count == 0 || made_count < most_count) {
        let letter_index = byte_index;
        byte_index += 1;
        let current_letter = read_letter(letter_index);
        let look_back =
            |back_count: usize| letter_index.checked_sub(back_count).map_or(0, read_letter);
        let last_letter = look_back(1);
        if !current_letter.is_ascii_uppercase()
            || (current_letter == last_letter && current_letter != b'C')
        {
            continue;
        }
        let next_letter = read_letter(letter_index + 1);
        let second_letter = read_letter(letter_index + 2);
        let is_soft = is_listed(next_letter, SOFT_LETTERS);
        let is_before_vowel = is_listed(next_letter, VOWEL_LETTERS);
        // `SIO`, `TIA` and the like.
        let is_hushed = next_letter == b'I' && matches!(second_letter, b'O' | b'A');
        // The sound, and whether it is the next letter's too.
        let (phone_byte, takes_next) = match current_letter {
            b'B' if last_letter == b'M' => continue,
            b'C' if is_soft => match (next_letter, second_letter) {
                (b'I', b'A') => (b'X', false),
                _ if last_letter == b'S' => continue,
                _ => (b'S', false),
            },
            b'C' if next_letter == b'H' => (b'X', true),
            b'C' => (b'K', false),
            b'D' if next_letter == b'G' && is_listed(second_letter, SOFT_LETTERS) => (b'J', true),
            b'D' => (b'T', false),
            b'G' if next_letter == b'H' => {
                if is_listed(look_back(3), SILENT_LETTERS) || look_back(4) == b'H' {
                    continue;
                }
                (b'F', true)
            }
            b'G' if next_letter == b'N' => {
                let is_dropped = !second_letter.is_ascii_uppercase()
                    || (second_letter == b'E' && read_letter(letter_index + 3) == b'D');
                if is_dropped {
                    continue;
                }
                (b'K', false)
            }
            b'G' if is_soft && last_letter != b'G' => (b'J', false),
            b'G' => (b'K', false),
            b'H' if is_before_vowel && !is_listed(last_letter, JOINED_LETTERS) => (b'H', false),
            b'K' if last_letter != b'C' => (b'K', false),
            b'P' if next_letter == b'H' => (b'F', false),
            b'Q' => (b'K', false),
            b'S' | b'T' if is_hushed => (b'X', false),
            b'S' if next_letter == b'H' => (b'X', true),
            b'T' if next_letter == b'H' => (b'0', true),
            b'T' if next_letter == b'C' && second_letter == b'H' => continue,
            b'V' => (b'F', false),
            b'W' | b'Y' if is_before_vowel => (current_letter, false),
            b'X' => {
                push_phone(&mut text_maker, b'K');
                (b'S', false)
            }
            b'Z' => (b'S', false),
            b'B' | b'F' | b'J' | b'L' | b'M' | b'N' | b'P' | b'R' | b'S' | b'T' => {
                (current_letter, false)
            }
            _ => continue,
        };
        made_count = push_phone(&mut text_maker, phone_byte);
        byte_index += usize::from(takes_next);
    }
    text_maker.finish_text()
}

/// The Hebrew letters of ISO-8859-8.
fn is_hebrew(text_byte: u8) -> bool {
    matches!(text_byte, 224..=250)
}

fn is_blank(text_byte: u8) -> bool {
    matches!(text_byte, b' ' | b'\t')
}

fn is_line_end(text_byte: u8) -> bool {
    matches!(text_byte, b'\n' | b'\r')
}

/// `hebrev`: a text with Hebrew in the order it is read as one in the order
/// it is seen, in lines of `line_length` bytes at most, or as they are
/// for 0.
pub(crate) fn reorder_hebrew(text_bytes: &[u8], line_length: i64) -> GivenItem {
    let text_length = text_bytes.len();
    if text_length == 0 {
        return ItemValue::create_exact(0, |_| {}).ok_or_else(fail_text);
    }
    let turned_item = ItemValue::create_exact(text_length, |turned_bytes| {
        turn_hebrew(text_bytes, turned_bytes);
    })
    .ok_or_else(fail_text)?;
    let ValueView::TextBytes(turned_bytes) = turned_item.view_value() else {
        return Err(fail_text());
    };
    // The lines are in the order from the last one to the first.
    ItemValue::create_exact(text_length, |made_bytes| {
        let mut made_places = made_bytes.iter_mut();
        let mut line_end = text_length - 1;
        loop {
            let mut line_start = find_line_start(turned_bytes, line_end, line_length);
            let first_place = line_start;
            // A space where a line is parted becomes the line's end.
            let read_byte = |byte_index: usize| {
                let turned_byte = turned_bytes[byte_index];
                if byte_index == first_place && is_blank(turned_byte) {
                    b'\n'
                } else {
                    turned_byte
                }
            };
            while line_start <= line_end && is_line_end(read_byte(line_start)) {
                line_start += 1;
            }
            // The line, then the ends of lines before it.
            for byte_index in (line_start..=line_end).chain(first_place..line_start) {
                if let Some(made_place) = made_places.next() {
                    *made_place = read_byte(byte_index);
                }
            }
            if first_place == 0 {
                break;
            }
            line_end = first_place - 1;
        }
    })
    .ok_or_else(fail_text)
}

/// Where the line starts that ends at `line_end`.
fn find_line_start(turned_bytes: &[u8], line_end: usize, line_length: i64) -> usize {
    let mut line_start = line_end;
    let mut byte_count = 0;
    while line_start > 0 && (line_length == 0 || byte_count < line_length) {
        byte_count += 1;
        line_start -= 1;
        if is_line_end(turned_bytes[line_start]) {
            while line_start > 0 && is_line_end(turned_bytes[line_start - 1]) {
                line_start -= 1;
                byte_count += 1;
            }
            break;
        }
    }
    if line_length >= 0 && byte_count == line_length {
        // No word is parted when there is a space in the line.
        let word_end = turned_bytes[line_start..line_start + byte_count as usize]
            .iter()
            .position(|&turned_byte| is_blank(turned_byte) || is_line_end(turned_byte));
        line_start += word_end.unwrap_or(0);
    }
    line_start
}

/// Writes a text from its end on, with each part that isn't Hebrew the way
/// it was, and the brackets of the Hebrew ones turned round.
fn turn_hebrew(text_bytes: &[u8], turned_bytes: &mut [u8]) {
    let last_index = text_bytes.len() - 1;
    let mut left_count = text_bytes.len();
    let mut push_turned = |turned_byte: u8| {
        if let Some(next_count) = left_count.checked_sub(1) {
            turned_bytes[next_count] = turned_byte;
            left_count = next_count;
        }
    };
    let is_joined = |text_byte: u8| is_blank(text_byte) || text_byte.is_ascii_punctuation();
    let mut is_hebrew_part = is_hebrew(text_bytes[0]);
    let (mut part_start, mut part_end) = (0, 0);
    loop {
        if is_hebrew_part {
            while part_end < last_index {
                let next_byte = text_bytes[part_end + 1];
                if !(is_hebrew(next_byte) || is_joined(next_byte) || next_byte == b'\n') {
                    break;
                }
                part_end += 1;
            }
            for &text_byte in text_bytes.get(part_start..=part_end).unwrap_or_default() {
                push_turned(match text_byte {
                    b'(' => b')',
                    b')' => b'(',
                    b'[' => b']',
                    b']' => b'[',
                    b'{' => b'}',
                    b'}' => b'{',
                    b'<' => b'>',
                    b'>' => b'<',
                    b'\\' => b'/',
                    b'/' => b'\\',
                    _ => text_byte,
                });
            }
        } else {
            while part_end < last_index
                && !is_hebrew(text_bytes[part_end + 1])
                && text_bytes[part_end + 1] != b'\n'
            {
                part_end += 1;
            }
            while part_end > part_start
                && is_joined(text_bytes[part_end])
                && !matches!(text_bytes[part_end], b'/' | b'-')
            {
                part_end -= 1;
            }
            for &text_byte in text_bytes
                .get(part_start..=part_end)
                .unwrap_or_default()
                .iter()
                .rev()
            {
                push_turned(text_byte);
            }
        }
        is_hebrew_part = !is_hebrew_part;
        part_start = part_end + 1;
        if part_end >= last_index {
            return;
        }
    }
}

/// Where in a page `strip_tags` is.
#[derive(Clone, Copy)]
enum PagePlace {
    PlainText,
    /// Between `<` and `>`.
    InTag,
    /// Between `<?` and `?>`.
    InCode,
    /// After `<!`.
    InDeclaration,
    /// Between `<!--` and `-->`.
    InComment,
}

/// The bytes C's `isspace` tells.
fn is_space_byte(text_byte: u8) -> bool {
    matches!(text_byte, b' ' | b'\t'..=b'\r')
}

/// `strip_tags`.
pub(crate) fn strip_tags(
    part_reader: &PartReader<'_, '_>,
    notice_list: &NoticeList,
    give_notices: &mut dyn FnMut(&NoticeList),
) -> GivenItem {
    let text_bytes = part_reader.read_text(0);
    let tag_list = match part_reader.view_part(1) {
        ValueView::TextBytes(tag_bytes) => return strip_other_tags(text_bytes, Some(tag_bytes)),
        ValueView::ArrayItems(tag_list) => tag_list,
        _ => return strip_other_tags(text_bytes, None),
    };
    let mut text_maker = TextMaker::create_maker();
    let mut next_place = tag_list.find_next_place(0);
    let has_tags = next_place.is_some();
    while let Some(place_index) = next_place {
        next_place = tag_list.find_next_place(place_index + 1);
        let Some(tag_item) = tag_list.find_place_value(place_index) else {
            continue;
        };
        let mut value_buffer = ValueBuffer::default();
        let tag_name = convert_element(tag_item.view_value(), &mut value_buffer, notice_list)?;
        text_maker.push_byte(b'<');
        text_maker.push_bytes(tag_name);
        text_maker.push_byte(b'>');
        if notice_list.has_notices() {
            give_notices(notice_list);
        }
    }
    let tags_item = text_maker.finish_text()?;
    match tags_item.view_value() {
        ValueView::TextBytes(tag_bytes) if has_tags => {
            strip_other_tags(text_bytes, Some(tag_bytes))
        }
        _ => strip_other_tags(text_bytes, None),
    }
}

/// A page without its tags but those of a list such as `<a><b>`, as PHP's
/// `php_strip_tags_ex` goes through it: a byte at a time, with where it is.
fn strip_other_tags(text_bytes: &[u8], kept_tags: Option<&[u8]>) -> GivenItem {
    // PHP looks in the list up to a zero byte.
    let kept_tags = kept_tags.map(|tag_bytes| {
        let list_length = tag_bytes.iter().position(|&tag_byte| tag_byte == 0);
        &tag_bytes[..list_length.unwrap_or(tag_bytes.len())]
    });
    let plain_ends = ByteSet::create_set(b"\0<>");
    let mut text_maker = TextMaker::create_maker();
    // The tag it is in, when some are kept.
    let mut tag_maker = TextMaker::create_maker();
    let mut page_place = PagePlace::PlainText;
    // How many `<` are open in the tag, and how many brackets in the code.
    let mut tag_depth = 0usize;
    let mut bracket_depth = 0i64;
    // The quote it is in; 0 for none.
    let mut open_quote = 0;
    let mut last_mark = 0;
    let mut is_xml = false;
    let mut byte_index = 0;
    while let Some(&text_byte) = text_bytes.get(byte_index) {
        // The bytes before it, from the nearest on; zero before the start.
        let look_back = |back_count: usize| {
            byte_index
                .checked_sub(back_count)
                .map_or(0, |earlier_index| text_bytes[earlier_index])
        };
        let ends_before_space = || {
            text_bytes
                .get(byte_index + 1)
                .is_some_and(|&next_byte| is_space_byte(next_byte))
        };
        let is_quote = matches!(text_byte, b'"' | b'\'');
        match page_place {
            PagePlace::PlainText => match text_byte {
                0 => {}
                b'<' if ends_before_space() => text_maker.push_byte(b'<'),
                b'<' => {
                    last_mark = b'<';
                    page_place = PagePlace::InTag;
                    if kept_tags.is_some() {
                        tag_maker.push_byte(b'<');
                    }
                }
                b'>' if tag_depth > 0 => tag_depth -= 1,
                b'>' => text_maker.push_byte(b'>'),
                _ => {
                    let plain_bytes = &text_bytes[byte_index..];
                    let plain_length = plain_ends.count_start::<false>(plain_bytes);
                    text_maker.push_bytes(&plain_bytes[..plain_length]);
                    byte_index += plain_length;
                    continue;
                }
            },
            PagePlace::InTag => match text_byte {
                0 => {}
                b'<' if open_quote != 0 => {}
                b'<' if !ends_before_space() => tag_depth += 1,
                b'>' if tag_depth > 0 => tag_depth -= 1,
                b'>' if open_quote != 0 => {}
                b'>' => {
                    last_mark = b'>';
                    if !(is_xml && look_back(1) == b'-') {
                        is_xml = false;
                        page_place = PagePlace::PlainText;
                        if let Some(kept_tags) = kept_tags {
                            tag_maker.push_byte(b'>');
                            let tag_item = tag_maker.finish_text()?;
                            tag_maker = TextMaker::create_maker();
                            if let ValueView::TextBytes(tag_bytes) = tag_item.view_value()
                                && is_kept_tag(tag_bytes, kept_tags)?
                            {
                                text_maker.push_bytes(tag_bytes);
                            }
                        }
                    }
                }
                b'!' if look_back(1) == b'<' => {
                    last_mark = b'!';
                    page_place = PagePlace::InDeclaration;
                }
                b'?' if look_back(1) == b'<' => {
                    bracket_depth = 0;
                    page_place = PagePlace::InCode;
                }
                _ => {
                    if is_quote {
                        turn_quote(&mut open_quote, text_byte);
                    }
                    if kept_tags.is_some() {
                        tag_maker.push_byte(text_byte);
                    }
                }
            },
            PagePlace::InCode => match text_byte {
                b'(' | b')' if !matches!(last_mark, b'"' | b'\'') => {
                    last_mark = text_byte;
                    bracket_depth += if text_byte == b'(' { 1 } else { -1 };
                }
                b'>' if tag_depth > 0 => tag_depth -= 1,
                b'>' if open_quote == 0
                    && bracket_depth == 0
                    && last_mark != b'"'
                    && look_back(1) == b'?' =>
                {
                    page_place = PagePlace::PlainText;
                    tag_maker = TextMaker::create_maker();
                }
                _ if is_quote && look_back(1) != b'\\' => {
                    if last_mark == text_byte {
                        last_mark = 0;
                    } else if last_mark != b'\\' {
                        last_mark = text_byte;
                    }
                    turn_quote(&mut open_quote, text_byte);
                }
                // `<?xml` isn't PHP's code, unless the page starts with it.
                b'l' | b'L'
                    if byte_index > 4
                        && look_back(1).eq_ignore_ascii_case(&b'm')
                        && look_back(2).eq_ignore_ascii_case(&b'x')
                        && look_back(3) == b'?'
                        && look_back(4) == b'<' =>
                {
                    page_place = PagePlace::InTag;
                    is_xml = true;
                }
                _ => {}
            },
            PagePlace::InDeclaration => match text_byte {
                b'>' if tag_depth > 0 => tag_depth -= 1,
                b'>' if open_quote == 0 => {
                    page_place = PagePlace::PlainText;
                    tag_maker = TextMaker::create_maker();
                }
                _ if is_quote && look_back(1) != b'\\' => turn_quote(&mut open_quote, text_byte),
                b'-' if look_back(1) == b'-' && look_back(2) == b'!' => {
                    page_place = PagePlace::InComment;
                }
                b'E' | b'e'
                    if byte_index > 6
                        && text_bytes[byte_index - 6..byte_index]
                            .eq_ignore_ascii_case(b"doctyp") =>
                {
                    page_place = PagePlace::InTag;
                }
                _ => {}
            },
            PagePlace::InComment => {
                if text_byte == b'>'
                    && open_quote == 0
                    && look_back(1) == b'-'
                    && look_back(2) == b'-'
                {
                    page_place = PagePlace::PlainText;
                    tag_maker = TextMaker::create_maker();
                }
            }
        }
        byte_index += 1;
    }
    text_maker.finish_text()
}

/// Goes into a quote, or out of the one of the same kind.
fn turn_quote(open_quote: &mut u8, quote_byte: u8) {
    if *open_quote == 0 {
        *open_quote = quote_byte;
    } else if *open_quote == quote_byte {
        *open_quote = 0;
    }
}

/// Whether a tag, from its `<` to its `>`, is in the list, by its name:
/// without what is after a space, and without the `/` at either end.
fn is_kept_tag(tag_bytes: &[u8], kept_tags: &[u8]) -> Result<bool, FunctionFailure<'static>> {
    let mut name_maker = TextMaker::create_maker();
    let mut has_name = false;
    for (byte_index, &tag_byte) in tag_bytes.iter().enumerate() {
        match tag_byte {
            b'>' => break,
            b'<' => name_maker.push_byte(b'<'),
            _ if is_space_byte(tag_byte) => {
                if has_name {
                    break;
                }
            }
            _ => {
                has_name = true;
                let is_end_mark = tag_byte == b'/'
                    && (tag_bytes[byte_index - 1] == b'<'
                        || tag_bytes.get(byte_index + 1) == Some(&b'>'));
                if !is_end_mark {
                    name_maker.push_byte(tag_byte);
                }
            }
        }
    }
    name_maker.push_byte(b'>');
    let name_item = name_maker.finish_text()?;
    Ok(match name_item.view_value() {
        ValueView::TextBytes(name_bytes) => find_first::<true>(kept_tags, name_bytes).is_some(),
        _ => false,
    })
}
