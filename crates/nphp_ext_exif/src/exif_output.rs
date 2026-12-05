//! `exif_read_data()`'s section names and result array: php-src's
//! `exif_get_sectionlist()`, its parse of `$required_sections` and
//! `add_assoc_image_info()`.

use nphp_ext_api::{ArrayKey, PhpArray, PhpString, PhpValue};

use crate::cut_at_nul;
use crate::exif_reader::{
    EntryValue, SECTION_ANY_TAG, SECTION_APP12, SECTION_COMMENT, SECTION_COMPUTED, SECTION_COUNT,
    SECTION_EXIF, SECTION_FILE, SECTION_FPIX, SECTION_GPS, SECTION_IFD0, SECTION_INTEROP,
    SECTION_MAKERNOTE, SECTION_THUMBNAIL, SECTION_WINXP, TAG_FMT_DOUBLE, TAG_FMT_SINGLE,
    TAG_FMT_SLONG, TAG_FMT_SRATIONAL, TAG_FMT_SSHORT, TAG_FMT_STRING, TAG_FMT_ULONG,
    TAG_FMT_URATIONAL, TAG_FMT_USHORT, TagEntry, ValueWord, find_section_name,
};

/// The sections `$required_sections` names: php-src wraps it in commas,
/// turns spaces into commas and looks for ",NAME,".
pub(crate) fn parse_section_list(section_text: &[u8]) -> u32 {
    let mut wrapped_text = vec![b','];
    wrapped_text.extend(cut_at_nul(section_text).iter().map(|section_byte| {
        if *section_byte == b' ' {
            b','
        } else {
            *section_byte
        }
    }));
    wrapped_text.push(b',');
    let mut sections_needed = 0u32;
    for section_index in 0..SECTION_COUNT {
        let section_pattern = format!(",{},", find_section_name(section_index));
        if wrapped_text
            .windows(section_pattern.len())
            .any(|text_window| text_window == section_pattern.as_bytes())
        {
            sections_needed |= 1 << section_index;
        }
    }
    sections_needed
}

/// `exif_get_sectionlist()`: "IFD0, EXIF, ..." of the sections found.
pub(crate) fn make_section_list(sections_found: u32) -> String {
    (0..SECTION_COUNT)
        .filter(|section_index| sections_found & (1 << section_index) != 0)
        .map(find_section_name)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The array `exif_read_data()` returns: the sections in php-src's
/// order, each in a sub-array when asked (COMPUTED, THUMBNAIL and
/// COMMENT always).
pub(crate) fn make_result_array(
    section_lists: &[Vec<TagEntry>; SECTION_COUNT],
    as_arrays: bool,
) -> PhpValue {
    let mut result_array = PhpArray::create_empty();
    for (section_index, is_sub_array) in [
        (SECTION_FILE, as_arrays),
        (SECTION_COMPUTED, true),
        (SECTION_ANY_TAG, as_arrays),
        (SECTION_IFD0, as_arrays),
        (SECTION_THUMBNAIL, true),
        (SECTION_COMMENT, true),
        (SECTION_EXIF, as_arrays),
        (SECTION_GPS, as_arrays),
        (SECTION_INTEROP, as_arrays),
        (SECTION_FPIX, as_arrays),
        (SECTION_APP12, as_arrays),
        (SECTION_WINXP, as_arrays),
        (SECTION_MAKERNOTE, as_arrays),
    ] {
        let entry_items = &section_lists[section_index];
        if entry_items.is_empty() {
            continue;
        }
        if is_sub_array {
            let mut section_array = PhpArray::create_empty();
            add_section_items(&mut section_array, section_index, entry_items);
            result_array.set_value(
                make_name_key(find_section_name(section_index).as_bytes()),
                PhpValue::Array(section_array),
            );
        } else {
            add_section_items(&mut result_array, section_index, entry_items);
        }
    }
    PhpValue::Array(result_array)
}

/// `add_assoc_*()`'s key: a numeric name is an integer key.
fn make_name_key(name_bytes: &[u8]) -> ArrayKey {
    ArrayKey::create_from_string(PhpString::from(name_bytes))
}

/// `add_assoc_image_info()`'s loop over one section's entries.
fn add_section_items(target_array: &mut PhpArray, section_index: usize, entry_items: &[TagEntry]) {
    let mut comment_index = 0i64;
    for tag_entry in entry_items {
        let entry_key = make_name_key(&tag_entry.entry_name);
        if tag_entry.value_length == 0 {
            target_array.set_value(entry_key, PhpValue::Null);
            continue;
        }
        match tag_entry.format_code {
            TAG_FMT_STRING => {
                let text_bytes = match &tag_entry.entry_value {
                    EntryValue::ByteText(text_bytes) => cut_at_nul(text_bytes),
                    _ => &[],
                };
                let text_value = PhpValue::String(PhpString::from(text_bytes));
                if section_index == SECTION_COMMENT {
                    target_array.set_value(ArrayKey::Int(comment_index), text_value);
                    comment_index += 1;
                } else {
                    target_array.set_value(entry_key, text_value);
                }
            }
            TAG_FMT_URATIONAL | TAG_FMT_SRATIONAL | TAG_FMT_USHORT | TAG_FMT_SSHORT
            | TAG_FMT_SINGLE | TAG_FMT_DOUBLE | TAG_FMT_ULONG | TAG_FMT_SLONG => {
                // php-src reads the length as an `int`.
                let item_count = tag_entry.value_length as i32;
                let mut list_array = PhpArray::create_empty();
                for item_index in 0..item_count.max(0) {
                    let value_word = match &tag_entry.entry_value {
                        EntryValue::NumberWord(value_word) => *value_word,
                        EntryValue::NumberList(word_items) => {
                            word_items.get(item_index as usize).copied().unwrap_or(0)
                        }
                        _ => 0,
                    };
                    let item_value = convert_number_word(tag_entry.format_code, value_word);
                    if item_count == 1 {
                        target_array.set_value(entry_key.clone(), item_value);
                    } else {
                        list_array.set_value(ArrayKey::Int(i64::from(item_index)), item_value);
                    }
                }
                if item_count > 1 {
                    target_array.set_value(entry_key, PhpValue::Array(list_array));
                }
            }
            _ => {
                let byte_value = match &tag_entry.entry_value {
                    EntryValue::ByteText(text_bytes) => {
                        let value_length = (tag_entry.value_length as usize).min(text_bytes.len());
                        PhpString::from(&text_bytes[..value_length])
                    }
                    _ => PhpString::create_empty(),
                };
                target_array.set_value(entry_key, PhpValue::String(byte_value));
            }
        }
    }
}

/// One number of an entry as php-src adds it: `(int)` of the unsigned
/// formats, "%u/%u" and "%i/%i" for rationals, floats as doubles.
fn convert_number_word(format_code: u32, value_word: ValueWord) -> PhpValue {
    let low_word = value_word as u32;
    let high_word = (value_word >> 32) as u32;
    match format_code {
        TAG_FMT_USHORT | TAG_FMT_ULONG | TAG_FMT_SSHORT | TAG_FMT_SLONG => {
            PhpValue::Int(i64::from(low_word as i32))
        }
        TAG_FMT_URATIONAL => PhpValue::String(PhpString::from(format!("{low_word}/{high_word}"))),
        TAG_FMT_SRATIONAL => PhpValue::String(PhpString::from(format!(
            "{}/{}",
            low_word as i32, high_word as i32
        ))),
        TAG_FMT_SINGLE => PhpValue::Float(f64::from(f32::from_bits(low_word))),
        TAG_FMT_DOUBLE => PhpValue::Float(f64::from_bits(value_word)),
        _ => PhpValue::Null,
    }
}
