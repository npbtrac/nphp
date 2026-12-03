//! php-src's conversion, counting, cutting and searching
//! (`php_iconv_string()`, `_php_iconv_strlen()`, `_php_iconv_substr()`,
//! `_php_iconv_strpos()`), ported step for step: they count characters by
//! converting to UCS-4 one character at a time, so the results (and the
//! errors) are the C library's.

use crate::iconv_converter::{
    IconvConverter, IconvError, UCS4_ENCODING, UCS4_UNIT_SIZE, check_ignore_suffix,
};

/// php-src's `smart_str`: text built by appending, which also remembers
/// whether anything was appended at all (`s != NULL`), as some functions
/// return false when nothing was.
#[derive(Debug, Default)]
pub(crate) struct GrowingText {
    pub(crate) text_bytes: Vec<u8>,
    pub(crate) is_started: bool,
}

impl GrowingText {
    /// `smart_str_appendl()`.
    pub(crate) fn append_bytes(&mut self, source_bytes: &[u8]) {
        self.is_started = true;
        self.text_bytes.extend_from_slice(source_bytes);
    }

    /// php-src's `_php_iconv_appendl()`: converts `source_bytes` with the
    /// converter and appends the result, growing the room as it goes; with
    /// `None` (a NULL source), appends the closing shift sequence. A chunk
    /// that fails isn't kept.
    pub(crate) fn append_converted(
        &mut self,
        source_bytes: Option<&[u8]>,
        text_converter: &mut IconvConverter,
    ) -> Result<(), IconvError> {
        let mut room_size = 128usize;
        match source_bytes {
            Some(mut remaining_bytes) => {
                while !remaining_bytes.is_empty() {
                    self.is_started = true;
                    let committed_length = self.text_bytes.len();
                    match text_converter.convert_into(
                        Some(&mut remaining_bytes),
                        &mut self.text_bytes,
                        room_size,
                    ) {
                        Ok(_) | Err(libc::E2BIG) => {}
                        Err(errno_value) => {
                            self.text_bytes.truncate(committed_length);
                            return Err(IconvError::map_conversion_errno(errno_value));
                        }
                    }
                    room_size <<= 1;
                }
            }
            None => loop {
                self.is_started = true;
                let committed_length = self.text_bytes.len();
                match text_converter.convert_into(None, &mut self.text_bytes, room_size) {
                    Ok(_) => break,
                    Err(libc::E2BIG) => {}
                    Err(errno_value) => {
                        self.text_bytes.truncate(committed_length);
                        return Err(IconvError::UnknownFailure(errno_value));
                    }
                }
                room_size <<= 1;
            },
        }
        Ok(())
    }

    /// `_php_iconv_appendc()`.
    pub(crate) fn append_converted_byte(
        &mut self,
        source_byte: u8,
        text_converter: &mut IconvConverter,
    ) -> Result<(), IconvError> {
        self.append_converted(Some(&[source_byte]), text_converter)
    }
}

/// php-src's `php_iconv_string()`: the whole text converted, skipping
/// unconvertible bytes itself for `//IGNORE` where the C library gets it
/// wrong.
pub(crate) fn convert_text(
    input_bytes: &[u8],
    target_charset: &[u8],
    source_charset: &[u8],
) -> Result<Vec<u8>, IconvError> {
    let ignore_illegal = check_ignore_suffix(target_charset);
    let mut text_converter = IconvConverter::open_converter(target_charset, source_charset)?;
    let mut remaining_bytes = input_bytes;
    let mut buffer_size = input_bytes.len() + 32;
    let mut output_bytes = Vec::new();
    let mut conversion_result: Result<usize, i32> = Ok(0);
    while !remaining_bytes.is_empty() {
        let room_size = buffer_size - output_bytes.len();
        conversion_result =
            text_converter.convert_into(Some(&mut remaining_bytes), &mut output_bytes, room_size);
        if let Err(errno_value) = conversion_result {
            if ignore_illegal && errno_value == libc::EILSEQ {
                if remaining_bytes.len() <= 1 {
                    conversion_result = Ok(0);
                } else {
                    remaining_bytes = &remaining_bytes[1..];
                    continue;
                }
            }
            if errno_value == libc::E2BIG && !remaining_bytes.is_empty() {
                // The output is longer than the room left: grow it.
                buffer_size += input_bytes.len();
                continue;
            }
        }
        break;
    }
    if conversion_result.is_ok() {
        // The closing shift sequence.
        loop {
            let room_size = buffer_size - output_bytes.len();
            conversion_result = text_converter.convert_into(None, &mut output_bytes, room_size);
            match conversion_result {
                Err(libc::E2BIG) => buffer_size += 16,
                _ => break,
            }
        }
    }
    match conversion_result {
        Ok(_) => Ok(output_bytes),
        Err(libc::E2BIG) => Err(IconvError::BufferTooBig),
        Err(errno_value) => Err(IconvError::map_conversion_errno(errno_value)),
    }
}

/// php-src's `_php_iconv_strlen()`: how many characters the text has.
pub(crate) fn count_characters(
    text_bytes: &[u8],
    charset_name: &[u8],
) -> Result<usize, IconvError> {
    let mut text_converter = IconvConverter::open_converter(UCS4_ENCODING, charset_name)?;
    let mut errno_value = 0;
    let mut remaining_bytes = text_bytes;
    let mut character_count = 0;
    let mut unit_buffer = Vec::with_capacity(UCS4_UNIT_SIZE * 2);
    let mut has_more = !text_bytes.is_empty();
    while has_more {
        unit_buffer.clear();
        has_more = !remaining_bytes.is_empty();
        let input_bytes = has_more.then_some(&mut remaining_bytes);
        if let Err(call_errno) =
            text_converter.convert_into(input_bytes, &mut unit_buffer, UCS4_UNIT_SIZE * 2)
        {
            errno_value = call_errno;
        }
        if unit_buffer.is_empty() {
            break;
        }
        character_count += unit_buffer.len() / UCS4_UNIT_SIZE;
    }
    match errno_value {
        0 | libc::E2BIG => Ok(character_count),
        _ => Err(IconvError::map_conversion_errno(errno_value)),
    }
}

/// php-src's `_php_iconv_substr()`: `cut_length` characters from
/// `start_offset`, both counted as `substr()` does. The result's
/// `is_started` is false when nothing was appended (PHP returns false
/// then).
pub(crate) fn extract_characters(
    text_bytes: &[u8],
    mut start_offset: i64,
    mut cut_length: i64,
    charset_name: &[u8],
) -> Result<GrowingText, IconvError> {
    let mut result_text = GrowingText::default();
    let total_length = count_characters(text_bytes, charset_name)? as i64;
    if start_offset < 0 {
        start_offset += total_length;
        if start_offset < 0 {
            start_offset = 0;
        }
    } else if start_offset > total_length {
        start_offset = total_length;
    }
    if cut_length < 0 {
        cut_length += total_length - start_offset;
        if cut_length < 0 {
            cut_length = 0;
        }
    } else if cut_length > total_length {
        cut_length = total_length;
    }
    if start_offset + cut_length > total_length {
        cut_length = total_length - start_offset;
    }
    if cut_length == 0 {
        result_text.append_bytes(b"");
        return Ok(result_text);
    }
    let mut reading_converter = IconvConverter::open_converter(UCS4_ENCODING, charset_name)?;
    let mut writing_converter: Option<IconvConverter> = None;
    let mut errno_value = 0;
    let mut open_error = None;
    let mut remaining_bytes = text_bytes;
    let mut unit_buffer = Vec::with_capacity(UCS4_UNIT_SIZE);
    let mut has_more = !text_bytes.is_empty() && cut_length > 0;
    let mut character_index: i64 = 0;
    while has_more {
        unit_buffer.clear();
        has_more = !remaining_bytes.is_empty() && cut_length > 0;
        let input_bytes = has_more.then_some(&mut remaining_bytes);
        if let Err(call_errno) =
            reading_converter.convert_into(input_bytes, &mut unit_buffer, UCS4_UNIT_SIZE)
        {
            errno_value = call_errno;
        }
        if unit_buffer.is_empty() {
            break;
        }
        if character_index >= start_offset {
            if writing_converter.is_none() {
                match IconvConverter::open_converter(charset_name, UCS4_ENCODING) {
                    Ok(text_converter) => writing_converter = Some(text_converter),
                    Err(conversion_error) => {
                        // `iconv_open()` left `errno` at EINVAL for an
                        // unknown conversion, which php-src then reads.
                        if conversion_error == IconvError::WrongCharset {
                            errno_value = libc::EINVAL;
                        }
                        open_error = Some(conversion_error);
                        break;
                    }
                }
            }
            if let Some(text_converter) = writing_converter.as_mut() {
                // php-src appends all 4 bytes of the unit buffer.
                let mut unit_bytes = [0u8; UCS4_UNIT_SIZE];
                unit_bytes[..unit_buffer.len()].copy_from_slice(&unit_buffer);
                if let Err(append_error) =
                    result_text.append_converted(Some(&unit_bytes), text_converter)
                {
                    match append_error {
                        IconvError::IncompleteCharacter => errno_value = libc::EINVAL,
                        IconvError::IllegalSequence => errno_value = libc::EILSEQ,
                        IconvError::UnknownFailure(call_errno) => errno_value = call_errno,
                        _ => {}
                    }
                    break;
                }
            }
            cut_length -= 1;
        }
        character_index += 1;
    }
    match errno_value {
        libc::EINVAL => return Err(IconvError::IncompleteCharacter),
        libc::EILSEQ => return Err(IconvError::IllegalSequence),
        _ => {}
    }
    if let Some(conversion_error) = open_error {
        return Err(conversion_error);
    }
    if let Some(text_converter) = writing_converter.as_mut() {
        let _ = result_text.append_converted(None, text_converter);
    }
    Ok(result_text)
}

/// php-src's `_php_iconv_strpos()`: the character position of the first
/// (or, with `is_reverse`, last) `needle_bytes` at or after
/// `start_offset`, `None` when there is none.
pub(crate) fn find_text_position(
    haystack_bytes: &[u8],
    needle_bytes: &[u8],
    start_offset: usize,
    charset_name: &[u8],
    is_reverse: bool,
) -> Result<Option<usize>, IconvError> {
    let needle_units = convert_text(needle_bytes, UCS4_ENCODING, charset_name)?;
    let mut text_converter = IconvConverter::open_converter(UCS4_ENCODING, charset_name)?;
    let read_needle_unit = |unit_start: usize| -> Option<&[u8]> {
        needle_units.get(unit_start..unit_start + UCS4_UNIT_SIZE)
    };
    let mut found_position = None;
    let mut conversion_error = None;
    // The needle position matched so far (php-src's `ndl_buf_p`).
    let mut needle_position = 0usize;
    let mut match_start: Option<usize> = None;
    let mut remaining_bytes = haystack_bytes;
    let mut unit_buffer = Vec::with_capacity(UCS4_UNIT_SIZE);
    let mut has_more = !haystack_bytes.is_empty();
    let mut character_index = 0usize;
    while has_more {
        unit_buffer.clear();
        has_more = !remaining_bytes.is_empty();
        let input_bytes = has_more.then_some(&mut remaining_bytes);
        let call_result =
            text_converter.convert_into(input_bytes, &mut unit_buffer, UCS4_UNIT_SIZE);
        if unit_buffer.is_empty() {
            break;
        }
        match call_result {
            Err(libc::E2BIG) | Ok(_) => {}
            Err(errno_value) => {
                conversion_error = Some(IconvError::map_conversion_errno(errno_value));
            }
        }
        if character_index >= start_offset {
            let mut unit_bytes = [0u8; UCS4_UNIT_SIZE];
            unit_bytes[..unit_buffer.len()].copy_from_slice(&unit_buffer);
            if read_needle_unit(needle_position) == Some(&unit_bytes[..]) {
                if match_start.is_none() {
                    match_start = Some(character_index);
                }
                needle_position += UCS4_UNIT_SIZE;
                if needle_position >= needle_units.len() {
                    found_position = match_start;
                    if is_reverse {
                        // Searching backward: look for a later match.
                        needle_position = 0;
                        match_start = None;
                    } else {
                        break;
                    }
                }
            } else {
                // Fall back to the longest border of the matched part.
                let mut border_end = 0usize;
                let mut scan_position = UCS4_UNIT_SIZE;
                let matched_length = needle_position;
                while scan_position < matched_length {
                    if needle_units.get(scan_position..scan_position + UCS4_UNIT_SIZE)
                        == needle_units.get(border_end..border_end + UCS4_UNIT_SIZE)
                    {
                        border_end += UCS4_UNIT_SIZE;
                    } else {
                        scan_position -= border_end;
                        border_end = 0;
                    }
                    scan_position += UCS4_UNIT_SIZE;
                }
                if read_needle_unit(border_end) == Some(&unit_bytes[..]) {
                    match_start = Some(
                        match_start
                            .unwrap_or(usize::MAX)
                            .wrapping_add((matched_length - border_end) / UCS4_UNIT_SIZE),
                    );
                    needle_position = border_end + UCS4_UNIT_SIZE;
                } else {
                    match_start = None;
                    needle_position = 0;
                }
            }
        }
        character_index += 1;
    }
    if let Some(conversion_error) = conversion_error {
        return Err(conversion_error);
    }
    if start_offset > character_index {
        return Err(IconvError::OffsetOutside);
    }
    Ok(found_position)
}
