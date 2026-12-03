//! php-src's MIME header encoder and decoder (`_php_iconv_mime_encode()`
//! and `_php_iconv_mime_decode()`), ported step for step, quirks
//! included: the decoder's state numbers are php-src's.

use nphp_ext_standard::{decode_base64_bytes, encode_base64_bytes};

use crate::iconv_converter::{ASCII_ENCODING, IconvConverter, IconvError, cut_at_nul};
use crate::iconv_text::GrowingText;

/// `ICONV_MIME_DECODE_STRICT`.
pub(crate) const DECODE_STRICT_FLAG: i64 = 1;
/// `ICONV_MIME_DECODE_CONTINUE_ON_ERROR`.
pub(crate) const DECODE_CONTINUE_FLAG: i64 = 2;

/// php-src's `php_iconv_enc_scheme_t`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EncodingScheme {
    Base64Scheme,
    QuotedScheme,
}

/// What `iconv_mime_encode()` was asked for.
pub(crate) struct EncodeRequest<'request> {
    pub(crate) field_name: &'request [u8],
    pub(crate) field_value: &'request [u8],
    pub(crate) max_line_length: usize,
    pub(crate) line_break: &'request [u8],
    pub(crate) encoding_scheme: EncodingScheme,
    pub(crate) output_charset: &'request [u8],
    pub(crate) input_charset: &'request [u8],
}

/// php-src's `_php_iconv_mime_encode()`: "Name: =?charset?B?...?=", with
/// encoded words folded to fit the line length.
pub(crate) fn encode_mime_header(encode_request: &EncodeRequest) -> Result<Vec<u8>, IconvError> {
    let output_charset = cut_at_nul(encode_request.output_charset);
    let line_break = cut_at_nul(encode_request.line_break);
    let max_line_length = encode_request.max_line_length;
    let field_name = encode_request.field_name;
    if field_name.len() + 2 >= max_line_length || output_charset.len() + 12 >= max_line_length {
        // The field name is too long.
        return Err(IconvError::BufferTooBig);
    }
    let mut plain_converter =
        IconvConverter::open_converter(ASCII_ENCODING, encode_request.input_charset)?;
    let mut text_converter =
        IconvConverter::open_converter(output_charset, encode_request.input_charset)?;
    let mut result_text = GrowingText::default();
    let mut word_buffer = Vec::new();
    let mut remaining_count = max_line_length;
    let _ = result_text.append_converted(Some(field_name), &mut plain_converter);
    remaining_count = remaining_count.wrapping_sub(field_name.len());
    result_text.append_bytes(b": ");
    remaining_count = remaining_count.wrapping_sub(2);
    let mut remaining_bytes = encode_request.field_value;
    loop {
        let scheme_length = match encode_request.encoding_scheme {
            EncodingScheme::Base64Scheme => 4,
            EncodingScheme::QuotedScheme => 3,
        };
        let encoded_word_min_length = "=??X??=".len() + output_charset.len() + scheme_length;
        if remaining_count < encoded_word_min_length + line_break.len() + 1 {
            // The line break is written as it is (ASCII).
            result_text.append_bytes(line_break);
            result_text.append_bytes(b" ");
            remaining_count = max_line_length - 1;
        }
        result_text.append_bytes(b"=?");
        result_text.append_bytes(output_charset);
        result_text.append_bytes(b"?");
        remaining_count = remaining_count.wrapping_sub(3 + output_charset.len());
        match encode_request.encoding_scheme {
            EncodingScheme::Base64Scheme => {
                result_text.append_bytes(b"B?");
                remaining_count = remaining_count.wrapping_sub(2);
                let initial_bytes = remaining_bytes;
                let previous_length = remaining_bytes.len();
                let output_size = remaining_count.wrapping_sub(2) / 4 * 3;
                let mut reserved_size = 4usize;
                loop {
                    word_buffer.clear();
                    if output_size <= reserved_size {
                        return Err(IconvError::BufferTooBig);
                    }
                    match text_converter.convert_into(
                        Some(&mut remaining_bytes),
                        &mut word_buffer,
                        output_size - reserved_size,
                    ) {
                        Ok(_) => {}
                        Err(libc::E2BIG) => {
                            if previous_length == remaining_bytes.len() {
                                return Err(IconvError::BufferTooBig);
                            }
                        }
                        Err(errno_value) => {
                            return Err(IconvError::map_conversion_errno(errno_value));
                        }
                    }
                    let room_size = output_size - word_buffer.len();
                    match text_converter.convert_into(None, &mut word_buffer, room_size) {
                        Ok(_) => break,
                        Err(libc::E2BIG) => {}
                        Err(errno_value) => return Err(IconvError::UnknownFailure(errno_value)),
                    }
                    if let Err(errno_value) = text_converter.reset_state() {
                        return Err(IconvError::UnknownFailure(errno_value));
                    }
                    reserved_size += 4;
                    remaining_bytes = initial_bytes;
                }
                let encoded_bytes = encode_base64_bytes(&word_buffer);
                if remaining_count < encoded_bytes.len() {
                    // Something went wrong.
                    return Err(IconvError::UnknownFailure(0));
                }
                result_text.append_bytes(&encoded_bytes);
                remaining_count -= encoded_bytes.len();
                result_text.append_bytes(b"?=");
                remaining_count = remaining_count.wrapping_sub(2);
            }
            EncodingScheme::QuotedScheme => {
                result_text.append_bytes(b"Q?");
                remaining_count = remaining_count.wrapping_sub(2);
                let initial_bytes = remaining_bytes;
                let previous_length = remaining_bytes.len();
                let available_count = remaining_count.wrapping_sub(2);
                let mut output_size = available_count;
                while output_size > 0 {
                    word_buffer.clear();
                    match text_converter.convert_into(
                        Some(&mut remaining_bytes),
                        &mut word_buffer,
                        output_size,
                    ) {
                        Ok(_) => {}
                        Err(libc::E2BIG) => {
                            if previous_length == remaining_bytes.len() {
                                return Err(IconvError::UnknownFailure(libc::E2BIG));
                            }
                        }
                        Err(errno_value) => {
                            return Err(IconvError::map_conversion_errno(errno_value));
                        }
                    }
                    let room_size = output_size - word_buffer.len();
                    if let Err(errno_value) =
                        text_converter.convert_into(None, &mut word_buffer, room_size)
                        && errno_value != libc::E2BIG
                    {
                        return Err(IconvError::UnknownFailure(errno_value));
                    }
                    let required_count: usize = word_buffer
                        .iter()
                        .map(|word_byte| measure_quoted_width(*word_byte))
                        .sum();
                    if required_count <= available_count {
                        break;
                    }
                    output_size =
                        output_size.wrapping_sub((required_count - available_count).div_ceil(3));
                    remaining_bytes = initial_bytes;
                }
                for word_byte in &word_buffer {
                    if measure_quoted_width(*word_byte) == 1 {
                        result_text.append_bytes(&[*word_byte]);
                        remaining_count = remaining_count.wrapping_sub(1);
                    } else {
                        const HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";
                        result_text.append_bytes(&[
                            b'=',
                            HEX_DIGITS[usize::from(word_byte >> 4)],
                            HEX_DIGITS[usize::from(word_byte & 0x0f)],
                        ]);
                        remaining_count = remaining_count.wrapping_sub(3);
                    }
                }
                result_text.append_bytes(b"?=");
                remaining_count = remaining_count.wrapping_sub(2);
                if let Err(errno_value) = text_converter.reset_state() {
                    return Err(IconvError::UnknownFailure(errno_value));
                }
            }
        }
        if remaining_bytes.is_empty() {
            break;
        }
    }
    Ok(result_text.text_bytes)
}

/// php-src's `qp_table`: how many bytes a byte takes in a "Q" encoded
/// word (1 as it is, 3 as `=XX`).
fn measure_quoted_width(word_byte: u8) -> usize {
    match word_byte {
        b'=' | b'?' | b'_' => 3,
        0x21..=0x7e => 1,
        _ => 3,
    }
}

/// php-src's `_php_iconv_mime_decode()`: decodes the encoded words of one
/// header (and its folded lines) into `target_charset`. Also returns
/// where the header ended (php-src's `next_pos`).
pub(crate) fn decode_mime_header(
    header_bytes: &[u8],
    target_charset: &[u8],
    decode_mode: i64,
) -> (Result<GrowingText, IconvError>, usize) {
    let mut result_text = GrowingText::default();
    let mut next_position = 0usize;
    let decode_result = run_mime_decoder(
        header_bytes,
        target_charset,
        decode_mode,
        &mut result_text,
        &mut next_position,
    );
    (decode_result.map(|()| result_text), next_position)
}

/// php-src's scanner, with `scan_position` (php-src's `p1`) as a signed index into the header (it
/// steps back one byte at times) and `left_count` (`str_left`) counted as php-src counts
/// it. A byte past the end reads as NUL, as php-src's C string does.
fn run_mime_decoder(
    header_bytes: &[u8],
    target_charset: &[u8],
    decode_mode: i64,
    result_text: &mut GrowingText,
    next_position: &mut usize,
) -> Result<(), IconvError> {
    let is_strict = decode_mode & DECODE_STRICT_FLAG != 0;
    let can_continue = decode_mode & DECODE_CONTINUE_FLAG != 0;
    let read_header_byte = |byte_position: isize| -> u8 {
        header_bytes
            .get(byte_position as usize)
            .copied()
            .unwrap_or(0)
    };
    let mut plain_converter = IconvConverter::open_converter(target_charset, ASCII_ENCODING)?;
    let mut word_converter: Option<IconvConverter> = None;
    let mut scan_state = 0u32;
    let mut charset_start: Option<isize> = None;
    let mut encoded_text_start: isize = 0;
    let mut encoded_text_length = 0usize;
    let mut encoded_word_start: Option<isize> = None;
    let mut spaces_start: Option<isize> = None;
    let mut encoding_scheme = EncodingScheme::Base64Scheme;
    // php-src's `err`, which a failed pass-through below leaves set while
    // the scan carries on.
    let mut pending_error: Option<IconvError> = None;
    // php-src's `_php_iconv_appendl(pretval, encoded_word, p1 + 1 -
    // encoded_word, cd_pl)`; a NULL `encoded_word` appends the closing
    // shift sequence instead.
    let slice_from = |start_position: Option<isize>, end_position: isize| -> Option<&[u8]> {
        start_position.map(|start_position| {
            let start_index = start_position.max(0) as usize;
            let end_index = (end_position.max(0) as usize).min(header_bytes.len());
            header_bytes
                .get(start_index..end_index.max(start_index))
                .unwrap_or(&[])
        })
    };
    let mut scan_position: isize = 0;
    let mut left_count = header_bytes.len();
    while left_count > 0 {
        let mut is_end = false;
        let current_byte = read_header_byte(scan_position);
        // Whether php-src's `continue` skipped the rest of this round.
        'scan_round: {
            match scan_state {
                // Expecting any character.
                0 => match current_byte {
                    b'\r' => scan_state = 7,
                    b'\n' => scan_state = 8,
                    b'=' => {
                        encoded_word_start = Some(scan_position);
                        scan_state = 1;
                    }
                    b' ' | b'\t' => {
                        spaces_start = Some(scan_position);
                        scan_state = 11;
                    }
                    _ => {
                        pending_error = None;
                        if let Err(append_error) =
                            result_text.append_converted_byte(current_byte, &mut plain_converter)
                            && !can_continue
                        {
                            return Err(append_error);
                        }
                        encoded_word_start = None;
                        if is_strict {
                            scan_state = 12;
                        }
                    }
                },
                // Expecting a delimiter.
                1 => {
                    if current_byte != b'?' {
                        if current_byte == b'\r' || current_byte == b'\n' {
                            scan_position -= 1;
                        }
                        pending_error = None;
                        result_text.append_converted(
                            slice_from(encoded_word_start, scan_position + 1),
                            &mut plain_converter,
                        )?;
                        encoded_word_start = None;
                        scan_state = if is_strict { 12 } else { 0 };
                        break 'scan_round;
                    }
                    charset_start = Some(scan_position + 1);
                    scan_state = 2;
                }
                // Expecting a charset name.
                2 => {
                    match current_byte {
                        // The encoding scheme follows.
                        b'?' => scan_state = 3,
                        // A language follows.
                        b'*' => scan_state = 10,
                        // Not an encoded word.
                        b'\r' | b'\n' => {
                            scan_position -= 1;
                            let _ = result_text.append_converted_byte(b'=', &mut plain_converter);
                            let _ = result_text.append_converted_byte(b'?', &mut plain_converter);
                            pending_error = None;
                            result_text.append_converted(
                                slice_from(charset_start, scan_position + 1),
                                &mut plain_converter,
                            )?;
                            charset_start = None;
                            scan_state = if is_strict { 12 } else { 0 };
                            break 'scan_round;
                        }
                        _ => {}
                    }
                    if scan_state != 2 {
                        let Some(charset_position) = charset_start else {
                            return Err(IconvError::MalformedText);
                        };
                        let charset_length = (scan_position - charset_position) as usize;
                        if charset_length > 79 {
                            if can_continue {
                                pending_error = None;
                                result_text.append_converted(
                                    slice_from(encoded_word_start, scan_position + 1),
                                    &mut plain_converter,
                                )?;
                                encoded_word_start = None;
                                scan_state = if is_strict { 12 } else { 0 };
                                break 'scan_round;
                            }
                            return Err(IconvError::MalformedText);
                        }
                        let charset_name =
                            slice_from(Some(charset_position), scan_position).unwrap_or(&[]);
                        word_converter = None;
                        match IconvConverter::open_converter(target_charset, charset_name) {
                            Ok(text_converter) => word_converter = Some(text_converter),
                            Err(open_error) => {
                                if !can_continue {
                                    return Err(open_error);
                                }
                                // A charset iconv doesn't know: keep the
                                // encoded word as it is, skipping to its
                                // end.
                                let mut question_count = 2;
                                while question_count > 0 && left_count > 1 {
                                    scan_position += 1;
                                    if read_header_byte(scan_position) == b'?' {
                                        question_count -= 1;
                                    }
                                    left_count -= 1;
                                }
                                // And its closing "=", if it's there.
                                if read_header_byte(scan_position + 1) == b'=' {
                                    scan_position += 1;
                                    if left_count > 1 {
                                        left_count -= 1;
                                    }
                                }
                                pending_error = None;
                                result_text.append_converted(
                                    slice_from(encoded_word_start, scan_position + 1),
                                    &mut plain_converter,
                                )?;
                                scan_state = 12;
                                break 'scan_round;
                            }
                        }
                    }
                }
                // Expecting an encoding scheme.
                3 => match current_byte {
                    b'b' | b'B' => {
                        encoding_scheme = EncodingScheme::Base64Scheme;
                        scan_state = 4;
                    }
                    b'q' | b'Q' => {
                        encoding_scheme = EncodingScheme::QuotedScheme;
                        scan_state = 4;
                    }
                    _ => {
                        if !can_continue {
                            return Err(IconvError::MalformedText);
                        }
                        pending_error = None;
                        result_text.append_converted(
                            slice_from(encoded_word_start, scan_position + 1),
                            &mut plain_converter,
                        )?;
                        encoded_word_start = None;
                        scan_state = if is_strict { 12 } else { 0 };
                    }
                },
                // Expecting a delimiter.
                4 => {
                    if current_byte != b'?' {
                        if !can_continue {
                            return Err(IconvError::MalformedText);
                        }
                        // Pass the whole chunk through.
                        pending_error = None;
                        result_text.append_converted(
                            slice_from(encoded_word_start, scan_position + 1),
                            &mut plain_converter,
                        )?;
                        encoded_word_start = None;
                        scan_state = if is_strict { 12 } else { 0 };
                        break 'scan_round;
                    }
                    encoded_text_start = scan_position + 1;
                    scan_state = 5;
                }
                // Expecting an encoded portion.
                5 => {
                    if current_byte == b'?' {
                        encoded_text_length = (scan_position - encoded_text_start) as usize;
                        scan_state = 6;
                    }
                }
                // Expecting a "\n".
                7 => {
                    if current_byte == b'\n' {
                        scan_state = 8;
                    } else {
                        // A bare CR.
                        let _ = result_text.append_converted_byte(b'\r', &mut plain_converter);
                        let _ =
                            result_text.append_converted_byte(current_byte, &mut plain_converter);
                        scan_state = 0;
                    }
                }
                // Whether the next line continues a folded header.
                8 => {
                    if current_byte != b' ' && current_byte != b'\t' {
                        scan_position -= 1;
                        // Leave the loop.
                        left_count = 1;
                        break 'scan_round;
                    }
                    if encoded_word_start.is_none() {
                        let _ = result_text.append_converted_byte(b' ', &mut plain_converter);
                    }
                    spaces_start = None;
                    scan_state = 11;
                }
                // Expecting the "=" that ends an encoded word.
                6 | 9 => {
                    if scan_state == 6 {
                        if current_byte != b'=' {
                            if !can_continue {
                                return Err(IconvError::MalformedText);
                            }
                            // Pass the whole chunk through.
                            pending_error = None;
                            result_text.append_converted(
                                slice_from(encoded_word_start, scan_position + 1),
                                &mut plain_converter,
                            )?;
                            encoded_word_start = None;
                            scan_state = if is_strict { 12 } else { 0 };
                            break 'scan_round;
                        }
                        scan_state = 9;
                        if left_count == 1 {
                            is_end = true;
                        } else {
                            break 'scan_round;
                        }
                    }
                    // State 9: what comes after an encoded word.
                    let is_separator = matches!(current_byte, b'\r' | b'\n' | b' ' | b'\t');
                    if !is_separator && !is_end && is_strict {
                        // RFC 2047 wants white space after an encoded word;
                        // in strict mode, pass the chunk through.
                        pending_error = None;
                        result_text.append_converted(
                            slice_from(encoded_word_start, scan_position + 1),
                            &mut plain_converter,
                        )?;
                        scan_state = 12;
                        break 'scan_round;
                    }
                    let encoded_text = slice_from(
                        Some(encoded_text_start),
                        encoded_text_start + encoded_text_length as isize,
                    )
                    .unwrap_or(&[]);
                    let decoded_text = match encoding_scheme {
                        EncodingScheme::Base64Scheme => decode_base64_bytes(encoded_text, false),
                        EncodingScheme::QuotedScheme => decode_quoted_printable(encoded_text),
                    };
                    let Some(decoded_text) = decoded_text else {
                        if !can_continue {
                            return Err(IconvError::UnknownFailure(0));
                        }
                        pending_error = None;
                        result_text.append_converted(
                            slice_from(encoded_word_start, scan_position + 1),
                            &mut plain_converter,
                        )?;
                        encoded_word_start = None;
                        scan_state = if is_strict { 12 } else { 0 };
                        break 'scan_round;
                    };
                    // php-src converts with the closed `(iconv_t)-1` when
                    // the charset couldn't be opened: EBADF.
                    let mut append_result = Err(IconvError::UnknownFailure(libc::EBADF));
                    if let Some(text_converter) = word_converter.as_mut() {
                        append_result =
                            result_text.append_converted(Some(&decoded_text), text_converter);
                        if append_result.is_ok() {
                            append_result = result_text.append_converted(None, text_converter);
                        }
                    }
                    if append_result.is_err() {
                        if !can_continue {
                            return append_result;
                        }
                        // Pass the whole chunk through.
                        let pass_result = result_text.append_converted(
                            slice_from(encoded_word_start, scan_position),
                            &mut plain_converter,
                        );
                        encoded_word_start = None;
                        pending_error = pass_result.err();
                        if pending_error.is_some() {
                            break 'scan_round;
                        }
                    } else {
                        pending_error = None;
                    }
                    if is_end {
                        // The end of the string.
                        scan_state = 0;
                        break 'scan_round;
                    }
                    match current_byte {
                        b'\r' => scan_state = 7,
                        b'\n' => scan_state = 8,
                        b'=' => scan_state = 1,
                        b' ' | b'\t' => {
                            spaces_start = Some(scan_position);
                            scan_state = 11;
                        }
                        _ => {
                            let _ = result_text
                                .append_converted_byte(current_byte, &mut plain_converter);
                            scan_state = 12;
                        }
                    }
                }
                // A language: ignored.
                10 => {
                    if current_byte == b'?' {
                        scan_state = 3;
                    }
                }
                // Expecting white space.
                11 => match current_byte {
                    b'\r' => scan_state = 7,
                    b'\n' => scan_state = 8,
                    b'=' => {
                        if spaces_start.is_some() && encoded_word_start.is_none() {
                            let _ = result_text.append_converted(
                                slice_from(spaces_start, scan_position),
                                &mut plain_converter,
                            );
                            spaces_start = None;
                        }
                        encoded_word_start = Some(scan_position);
                        scan_state = 1;
                    }
                    b' ' | b'\t' => {}
                    _ => {
                        if spaces_start.is_some() {
                            let _ = result_text.append_converted(
                                slice_from(spaces_start, scan_position),
                                &mut plain_converter,
                            );
                            spaces_start = None;
                        }
                        let _ =
                            result_text.append_converted_byte(current_byte, &mut plain_converter);
                        encoded_word_start = None;
                        scan_state = if is_strict { 12 } else { 0 };
                    }
                },
                // Expecting a word that isn't encoded.
                12 => match current_byte {
                    b'\r' => scan_state = 7,
                    b'\n' => scan_state = 8,
                    b' ' | b'\t' => {
                        spaces_start = Some(scan_position);
                        scan_state = 11;
                    }
                    b'=' if !is_strict => {
                        encoded_word_start = Some(scan_position);
                        scan_state = 1;
                    }
                    _ => {
                        let _ =
                            result_text.append_converted_byte(current_byte, &mut plain_converter);
                    }
                },
                _ => {}
            }
        }
        left_count -= 1;
        scan_position += 1;
    }
    match scan_state {
        0 | 8 | 11 | 12 => {}
        _ => {
            if !can_continue {
                return Err(IconvError::MalformedText);
            }
            if scan_state == 1 {
                let _ = result_text.append_converted_byte(b'=', &mut plain_converter);
            }
            pending_error = None;
        }
    }
    *next_position = scan_position.max(0) as usize;
    match pending_error {
        Some(pending_error) => Err(pending_error),
        None => Ok(()),
    }
}

/// php-src's `php_quot_print_decode()` with `replace_us_by_ws`: "=XX"
/// escapes and soft line breaks, "_" as a space; `None` for a broken
/// escape. It stops at a NUL byte, as php-src does.
pub(crate) fn decode_quoted_printable(encoded_bytes: &[u8]) -> Option<Vec<u8>> {
    // php-src's `hexval_tbl`: a hex digit's value, 16 for CR and LF, 32
    // for space and tab, 64 for anything else.
    fn read_hex_value(encoded_byte: u8) -> u32 {
        match encoded_byte {
            b'0'..=b'9' => u32::from(encoded_byte - b'0'),
            b'A'..=b'F' => u32::from(encoded_byte - b'A' + 10),
            b'a'..=b'f' => u32::from(encoded_byte - b'a' + 10),
            b'\r' | b'\n' => 16,
            b' ' | b'\t' => 32,
            _ => 64,
        }
    }
    let read_encoded_byte =
        |byte_position: usize| encoded_bytes.get(byte_position).copied().unwrap_or(0);
    let mut decoded_bytes = Vec::with_capacity(encoded_bytes.len());
    let mut remaining_count = encoded_bytes.len();
    let mut byte_position = 0usize;
    while remaining_count > 0 && read_encoded_byte(byte_position) != 0 {
        let encoded_byte = read_encoded_byte(byte_position);
        if encoded_byte != b'=' {
            decoded_bytes.push(if encoded_byte == b'_' {
                b' '
            } else {
                encoded_byte
            });
            remaining_count -= 1;
            byte_position += 1;
            continue;
        }
        remaining_count -= 1;
        byte_position += 1;
        if remaining_count == 0 || read_encoded_byte(byte_position) == 0 {
            break;
        }
        let mut high_value = read_hex_value(read_encoded_byte(byte_position));
        if high_value < 16 {
            // The next byte must be a hex digit too.
            remaining_count -= 1;
            if remaining_count == 0 {
                return None;
            }
            byte_position += 1;
            let low_value = read_hex_value(read_encoded_byte(byte_position));
            if low_value >= 16 {
                return None;
            }
            decoded_bytes.push(((high_value << 4) | low_value) as u8);
            remaining_count -= 1;
            byte_position += 1;
        } else if high_value < 64 {
            // A soft line break.
            while high_value == 32 {
                remaining_count -= 1;
                if remaining_count == 0 {
                    return None;
                }
                byte_position += 1;
                high_value = read_hex_value(read_encoded_byte(byte_position));
                if high_value == 64 {
                    return None;
                }
            }
            if read_encoded_byte(byte_position) == b'\r'
                && remaining_count >= 2
                && read_encoded_byte(byte_position + 1) == b'\n'
            {
                remaining_count -= 1;
                byte_position += 1;
            }
            remaining_count -= 1;
            byte_position += 1;
        } else {
            return None;
        }
    }
    Some(decoded_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_quoted_printable_like_php() {
        assert_eq!(
            decode_quoted_printable(b"caf=E9_ok").as_deref(),
            Some(&b"caf\xe9 ok"[..])
        );
        assert_eq!(
            decode_quoted_printable(b"soft= \r\nbreak").as_deref(),
            Some(&b"softbreak"[..])
        );
        assert_eq!(
            decode_quoted_printable(b"stop\0here").as_deref(),
            Some(&b"stop"[..])
        );
        assert_eq!(decode_quoted_printable(b"bad=G1"), None);
        assert_eq!(decode_quoted_printable(b"short=A"), None);
    }

    #[test]
    fn measure_quoted_width_like_php_table() {
        assert_eq!(measure_quoted_width(b'a'), 1);
        for wide_byte in [b' ', b'=', b'?', b'_', 0x7f, 0x80, b'\n'] {
            assert_eq!(measure_quoted_width(wide_byte), 3);
        }
    }
}
