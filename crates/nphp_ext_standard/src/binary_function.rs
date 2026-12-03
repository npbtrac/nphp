//! `pack()`, `unpack()`, `str_getcsv()` and `sscanf()` (php-src's
//! `pack.c`, `php_fgetcsv()` and `scanf.c`).

use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpString,
    PhpValue, make_string_value,
};

/// One `pack()` code with its count (-1 for `*`).
struct PackCode {
    code_byte: u8,
    repeat_count: i64,
}

fn read_pack_codes(format_bytes: &[u8]) -> Vec<PackCode> {
    let mut code_items = Vec::new();
    let mut format_index = 0;
    while format_index < format_bytes.len() {
        let code_byte = format_bytes[format_index];
        format_index += 1;
        let mut repeat_count = 1;
        if format_index < format_bytes.len() {
            if format_bytes[format_index] == b'*' {
                repeat_count = -1;
                format_index += 1;
            } else if format_bytes[format_index].is_ascii_digit() {
                let digit_start = format_index;
                while format_index < format_bytes.len()
                    && format_bytes[format_index].is_ascii_digit()
                {
                    format_index += 1;
                }
                repeat_count = std::str::from_utf8(&format_bytes[digit_start..format_index])
                    .ok()
                    .and_then(|digit_text| digit_text.parse::<i64>().ok())
                    .unwrap_or(i64::from(i32::MAX))
                    .min(i64::from(i32::MAX));
            }
        }
        code_items.push(PackCode {
            code_byte,
            repeat_count,
        });
    }
    code_items
}

/// `pack(string $format, mixed ...$values): string`
pub fn run_pack(native_context: &mut dyn NativeContext) -> NativeResult {
    let format_text = native_context.read_string_argument(0);
    let argument_items: Vec<PhpValue> = match native_context.read_argument(1) {
        PhpValue::Array(argument_array) => argument_array
            .iterate_entry_items()
            .map(|(_, element_value)| element_value.resolve_reference())
            .collect(),
        _ => Vec::new(),
    };
    let mut code_items = read_pack_codes(format_text.get_byte_slice());
    let mut argument_index = 0usize;
    // First pass: check the arguments, as php-src does before packing.
    for pack_code in &mut code_items {
        match pack_code.code_byte {
            b'x' | b'X' | b'@' => {
                if pack_code.repeat_count < 0 {
                    native_context.report_warning(&format!(
                        "Type {}: '*' ignored",
                        pack_code.code_byte as char
                    ));
                    pack_code.repeat_count = 1;
                }
            }
            b'a' | b'A' | b'Z' | b'h' | b'H' => {
                let Some(argument_value) = argument_items.get(argument_index) else {
                    return Err(NativeError::create_value_error(format!(
                        "Type {}: not enough arguments",
                        pack_code.code_byte as char
                    )));
                };
                if pack_code.repeat_count < 0 {
                    let argument_text = native_context.convert_to_string(argument_value)?;
                    pack_code.repeat_count =
                        argument_text.get_length() as i64 + i64::from(pack_code.code_byte == b'Z');
                }
                argument_index += 1;
            }
            b'c' | b'C' | b's' | b'S' | b'i' | b'I' | b'l' | b'L' | b'n' | b'N' | b'v' | b'V'
            | b'q' | b'Q' | b'J' | b'P' | b'f' | b'g' | b'G' | b'd' | b'e' | b'E' => {
                if pack_code.repeat_count < 0 {
                    pack_code.repeat_count = argument_items.len() as i64 - argument_index as i64;
                }
                argument_index += pack_code.repeat_count as usize;
                if argument_index > argument_items.len() {
                    return Err(NativeError::create_value_error(format!(
                        "Type {}: too few arguments",
                        pack_code.code_byte as char
                    )));
                }
            }
            other_code => {
                return Err(NativeError::create_value_error(format!(
                    "Type {}: unknown format code",
                    other_code as char
                )));
            }
        }
    }
    if argument_index < argument_items.len() {
        native_context.report_warning(&format!(
            "{} arguments unused",
            argument_items.len() - argument_index
        ));
    }
    let mut output_bytes: Vec<u8> = Vec::new();
    let mut output_position = 0usize;
    let mut argument_index = 0usize;
    let ensure_length = |output_bytes: &mut Vec<u8>, needed_length: usize| {
        if output_bytes.len() < needed_length {
            output_bytes.resize(needed_length, 0);
        }
    };
    for pack_code in &code_items {
        let repeat_count = pack_code.repeat_count.max(0) as usize;
        match pack_code.code_byte {
            b'a' | b'A' | b'Z' => {
                let argument_text =
                    native_context.convert_to_string(&argument_items[argument_index])?;
                argument_index += 1;
                let copy_limit = if pack_code.code_byte == b'Z' {
                    repeat_count.saturating_sub(1)
                } else {
                    repeat_count
                };
                ensure_length(&mut output_bytes, output_position + repeat_count);
                let fill_byte = if pack_code.code_byte == b'A' { b' ' } else { 0 };
                for fill_index in 0..repeat_count {
                    output_bytes[output_position + fill_index] = fill_byte;
                }
                let copy_length = argument_text.get_length().min(copy_limit);
                output_bytes[output_position..output_position + copy_length]
                    .copy_from_slice(&argument_text.get_byte_slice()[..copy_length]);
                output_position += repeat_count;
            }
            b'h' | b'H' => {
                let argument_text =
                    native_context.convert_to_string(&argument_items[argument_index])?;
                argument_index += 1;
                let mut nibble_count = repeat_count;
                if nibble_count > argument_text.get_length() {
                    native_context.report_warning(&format!(
                        "Type {}: not enough characters in string",
                        pack_code.code_byte as char
                    ));
                    nibble_count = argument_text.get_length();
                }
                let byte_count = nibble_count.div_ceil(2);
                ensure_length(&mut output_bytes, output_position + byte_count);
                let mut nibble_shift = if pack_code.code_byte == b'h' { 0 } else { 4 };
                for (nibble_index, hex_byte) in argument_text.get_byte_slice()[..nibble_count]
                    .iter()
                    .enumerate()
                {
                    let nibble_value = match (*hex_byte as char).to_digit(16) {
                        Some(nibble_value) => nibble_value as u8,
                        None => {
                            native_context.report_warning(&format!(
                                "Type {}: illegal hex digit {}",
                                pack_code.code_byte as char, *hex_byte as char
                            ));
                            0
                        }
                    };
                    let target_index = output_position + nibble_index / 2;
                    if nibble_index % 2 == 0 {
                        output_bytes[target_index] = 0;
                    }
                    output_bytes[target_index] |= nibble_value << nibble_shift;
                    nibble_shift = (nibble_shift + 4) & 7;
                }
                output_position += byte_count;
            }
            b'x' => {
                ensure_length(&mut output_bytes, output_position + repeat_count);
                for fill_index in 0..repeat_count {
                    output_bytes[output_position + fill_index] = 0;
                }
                output_position += repeat_count;
            }
            b'X' => {
                if repeat_count > output_position {
                    native_context.report_warning("Type X: outside of string");
                    output_position = 0;
                } else {
                    output_position -= repeat_count;
                }
            }
            b'@' => {
                ensure_length(&mut output_bytes, repeat_count);
                if repeat_count > output_position {
                    output_bytes[output_position..repeat_count].fill(0);
                }
                output_position = repeat_count;
            }
            code_byte => {
                for _ in 0..repeat_count {
                    let argument_value = &argument_items[argument_index];
                    argument_index += 1;
                    let packed_bytes: Vec<u8> = match code_byte {
                        b'f' | b'g' | b'G' => {
                            let float_value =
                                native_context.convert_to_float(argument_value) as f32;
                            match code_byte {
                                b'G' => float_value.to_be_bytes().to_vec(),
                                _ => float_value.to_le_bytes().to_vec(),
                            }
                        }
                        b'd' | b'e' | b'E' => {
                            let float_value = native_context.convert_to_float(argument_value);
                            match code_byte {
                                b'E' => float_value.to_be_bytes().to_vec(),
                                _ => float_value.to_le_bytes().to_vec(),
                            }
                        }
                        _ => {
                            let int_value = native_context.convert_to_int(argument_value);
                            let little_bytes = int_value.to_le_bytes();
                            match code_byte {
                                b'c' | b'C' => little_bytes[..1].to_vec(),
                                b's' | b'S' | b'v' => little_bytes[..2].to_vec(),
                                b'n' => (int_value as u16).to_be_bytes().to_vec(),
                                b'i' | b'I' | b'l' | b'L' | b'V' => little_bytes[..4].to_vec(),
                                b'N' => (int_value as u32).to_be_bytes().to_vec(),
                                b'J' => int_value.to_be_bytes().to_vec(),
                                _ => little_bytes.to_vec(),
                            }
                        }
                    };
                    ensure_length(&mut output_bytes, output_position + packed_bytes.len());
                    output_bytes[output_position..output_position + packed_bytes.len()]
                        .copy_from_slice(&packed_bytes);
                    output_position += packed_bytes.len();
                }
            }
        }
    }
    Ok(make_string_value(&output_bytes))
}

/// `unpack(string $format, string $string, int $offset = 0): array|false`
pub fn run_unpack(native_context: &mut dyn NativeContext) -> NativeResult {
    let format_text = native_context.read_string_argument(0);
    let input_text = native_context.read_string_argument(1);
    let start_offset = native_context.read_int_argument(2);
    if start_offset < 0 || start_offset as usize > input_text.get_length() {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "offset",
            "must be contained in argument #2 ($data)",
        ));
    }
    let input_bytes = &input_text.get_byte_slice()[start_offset as usize..];
    let input_length = input_bytes.len() as i64;
    let mut result_array = PhpArray::create_empty();
    let mut input_position: i64 = 0;
    for format_part in format_text
        .get_byte_slice()
        .split(|format_byte| *format_byte == b'/')
    {
        let Some(&type_byte) = format_part.first() else {
            continue;
        };
        let mut scan_index = 1;
        let mut repetitions: i64 = 1;
        if scan_index < format_part.len() {
            if format_part[scan_index].is_ascii_digit() {
                let digit_start = scan_index;
                while scan_index < format_part.len() && format_part[scan_index].is_ascii_digit() {
                    scan_index += 1;
                }
                let parsed_count = std::str::from_utf8(&format_part[digit_start..scan_index])
                    .ok()
                    .and_then(|digit_text| digit_text.parse::<i64>().ok());
                match parsed_count {
                    Some(parsed_count) if parsed_count <= i64::from(i32::MAX) => {
                        repetitions = parsed_count
                    }
                    _ => {
                        native_context.report_warning(&format!(
                            "Type {}: integer overflow",
                            type_byte as char
                        ));
                        return Ok(PhpValue::Bool(false));
                    }
                }
            } else if format_part[scan_index] == b'*' {
                repetitions = -1;
                scan_index += 1;
            }
        }
        let name_bytes = &format_part[scan_index..format_part.len().min(scan_index + 200)];
        let argument_count = repetitions;
        let mut item_size: i64 = match type_byte {
            b'X' => {
                if repetitions < 0 {
                    native_context.report_warning("Type X: '*' ignored");
                    repetitions = 1;
                }
                -1
            }
            b'@' => 0,
            b'a' | b'A' | b'Z' => {
                let item_size = repetitions;
                repetitions = 1;
                item_size
            }
            b'h' | b'H' => {
                let item_size = if repetitions > 0 {
                    (repetitions + 1) / 2
                } else {
                    repetitions
                };
                repetitions = 1;
                item_size
            }
            b'c' | b'C' | b'x' => 1,
            b's' | b'S' | b'n' | b'v' => 2,
            b'i' | b'I' | b'l' | b'L' | b'N' | b'V' | b'f' | b'g' | b'G' => 4,
            b'q' | b'Q' | b'J' | b'P' | b'd' | b'e' | b'E' => 8,
            other_byte => {
                return Err(NativeError::create_value_error(format!(
                    "Invalid format type {}",
                    other_byte as char
                )));
            }
        };
        let mut repeat_index: i64 = 0;
        while repeat_index != repetitions {
            if input_position + item_size.max(0) > input_length {
                if repetitions < 0 {
                    break;
                }
                let remaining_count = input_length - input_position;
                native_context.report_warning(&format!(
                    "Type {}: not enough input values, need {} values but only {} {} provided",
                    type_byte as char,
                    item_size,
                    remaining_count,
                    if remaining_count == 1 { "was" } else { "were" }
                ));
                return Ok(PhpValue::Bool(false));
            }
            let array_key = if name_bytes.is_empty() {
                ArrayKey::Int(repeat_index + 1)
            } else if repetitions == 1 {
                ArrayKey::create_from_string(PhpString::from(name_bytes))
            } else {
                let mut key_bytes = name_bytes.to_vec();
                key_bytes.extend_from_slice((repeat_index + 1).to_string().as_bytes());
                ArrayKey::create_from_string(PhpString::from(key_bytes))
            };
            let position = input_position as usize;
            let remaining_bytes = &input_bytes[position.min(input_bytes.len())..];
            let read_array =
                |byte_count: usize| -> Vec<u8> { remaining_bytes[..byte_count].to_vec() };
            let unpacked_value = match type_byte {
                b'a' | b'A' | b'Z' => {
                    let mut text_length = remaining_bytes.len();
                    if item_size >= 0 && text_length as i64 > item_size {
                        text_length = item_size as usize;
                    }
                    item_size = text_length as i64;
                    let mut text_slice = &remaining_bytes[..text_length];
                    match type_byte {
                        b'A' => {
                            while let Some(last_byte) = text_slice.last() {
                                if matches!(last_byte, 0 | b' ' | b'\t' | b'\r' | b'\n') {
                                    text_slice = &text_slice[..text_slice.len() - 1];
                                } else {
                                    break;
                                }
                            }
                        }
                        b'Z' => {
                            if let Some(nul_index) =
                                text_slice.iter().position(|text_byte| *text_byte == 0)
                            {
                                text_slice = &text_slice[..nul_index];
                            }
                        }
                        _ => {}
                    }
                    Some(make_string_value(text_slice))
                }
                b'h' | b'H' => {
                    let mut nibble_count = remaining_bytes.len() as i64 * 2;
                    if item_size >= 0 && nibble_count > item_size * 2 {
                        nibble_count = item_size * 2;
                    }
                    if nibble_count > 0 && argument_count > 0 {
                        nibble_count -= argument_count % 2;
                    }
                    let mut nibble_shift = if type_byte == b'h' { 0 } else { 4 };
                    let mut hex_text = String::with_capacity(nibble_count.max(0) as usize);
                    for nibble_index in 0..nibble_count.max(0) as usize {
                        let nibble_value =
                            (remaining_bytes[nibble_index / 2] >> nibble_shift) & 0xf;
                        hex_text.push(
                            std::char::from_digit(u32::from(nibble_value), 16).unwrap_or('0'),
                        );
                        nibble_shift = (nibble_shift + 4) & 7;
                    }
                    Some(PhpValue::from(hex_text.as_str()))
                }
                b'c' => Some(PhpValue::Int(i64::from(remaining_bytes[0] as i8))),
                b'C' => Some(PhpValue::Int(i64::from(remaining_bytes[0]))),
                b's' => Some(PhpValue::Int(i64::from(i16::from_le_bytes([
                    remaining_bytes[0],
                    remaining_bytes[1],
                ])))),
                b'S' | b'v' => Some(PhpValue::Int(i64::from(u16::from_le_bytes([
                    remaining_bytes[0],
                    remaining_bytes[1],
                ])))),
                b'n' => Some(PhpValue::Int(i64::from(u16::from_be_bytes([
                    remaining_bytes[0],
                    remaining_bytes[1],
                ])))),
                b'i' | b'l' => Some(PhpValue::Int(i64::from(i32::from_le_bytes(
                    read_array(4).try_into().unwrap_or_default(),
                )))),
                b'I' | b'L' | b'V' => Some(PhpValue::Int(i64::from(u32::from_le_bytes(
                    read_array(4).try_into().unwrap_or_default(),
                )))),
                b'N' => Some(PhpValue::Int(i64::from(u32::from_be_bytes(
                    read_array(4).try_into().unwrap_or_default(),
                )))),
                b'q' | b'Q' | b'P' => Some(PhpValue::Int(i64::from_le_bytes(
                    read_array(8).try_into().unwrap_or_default(),
                ))),
                b'J' => Some(PhpValue::Int(i64::from_be_bytes(
                    read_array(8).try_into().unwrap_or_default(),
                ))),
                b'f' | b'g' => Some(PhpValue::Float(f64::from(f32::from_le_bytes(
                    read_array(4).try_into().unwrap_or_default(),
                )))),
                b'G' => Some(PhpValue::Float(f64::from(f32::from_be_bytes(
                    read_array(4).try_into().unwrap_or_default(),
                )))),
                b'd' | b'e' => Some(PhpValue::Float(f64::from_le_bytes(
                    read_array(8).try_into().unwrap_or_default(),
                ))),
                b'E' => Some(PhpValue::Float(f64::from_be_bytes(
                    read_array(8).try_into().unwrap_or_default(),
                ))),
                b'x' => None,
                b'X' => {
                    if input_position < -item_size {
                        input_position = -item_size;
                        repeat_index = repetitions - 1;
                        if repetitions >= 0 {
                            native_context.report_warning("Type X: outside of string");
                        }
                    }
                    None
                }
                b'@' => {
                    if repetitions <= input_length {
                        input_position = repetitions;
                    } else {
                        native_context.report_warning("Type @: outside of string");
                    }
                    repeat_index = repetitions - 1;
                    None
                }
                _ => None,
            };
            if let Some(unpacked_value) = unpacked_value {
                result_array.set_value(array_key, unpacked_value);
            }
            input_position += item_size;
            if input_position < 0 {
                if item_size != -1 {
                    native_context
                        .report_warning(&format!("Type {}: outside of string", type_byte as char));
                }
                input_position = 0;
            }
            repeat_index += 1;
        }
    }
    Ok(PhpValue::Array(result_array))
}

/// Where trailing line-end characters start (php-src's
/// `php_fgetcsv_lookup_trailing_spaces()`).
fn find_line_end(source_bytes: &[u8]) -> usize {
    match source_bytes {
        [.., b'\r', b'\n'] => source_bytes.len() - 2,
        [.., b'\n'] | [.., b'\r'] => source_bytes.len() - 1,
        _ => source_bytes.len(),
    }
}

/// php-src's `php_fgetcsv()` on one string (no further lines to read).
/// `None` for a blank line.
pub fn parse_csv_line(
    source_bytes: &[u8],
    delimiter_byte: u8,
    enclosure_byte: u8,
    escape_byte: Option<u8>,
) -> Option<Vec<Vec<u8>>> {
    parse_csv_record(
        source_bytes.to_vec(),
        delimiter_byte,
        enclosure_byte,
        escape_byte,
        &mut || None,
    )
}

/// php-src's `php_fgetcsv()`: the fields of `first_line`. A field still
/// enclosed at the end of a line goes on with the next line, which
/// `fetch_next_line` reads (`fgetcsv()`; `str_getcsv()` has none). `None`
/// for a blank line.
pub fn parse_csv_record(
    first_line: Vec<u8>,
    delimiter_byte: u8,
    enclosure_byte: u8,
    escape_byte: Option<u8>,
    fetch_next_line: &mut dyn FnMut() -> Option<Vec<u8>>,
) -> Option<Vec<Vec<u8>>> {
    let mut line_bytes = first_line;
    let mut line_end = find_line_end(&line_bytes);
    let mut scan_index = 0usize;
    let mut field_items = Vec::new();
    let mut is_first_field = true;
    // php-src reads past the end of the line into its NUL terminator.
    let read_byte = |line_bytes: &[u8], byte_index: usize| -> u8 {
        line_bytes.get(byte_index).copied().unwrap_or(0)
    };
    loop {
        let mut field_bytes = Vec::new();
        let mut step_length = usize::from(scan_index < line_end);
        if step_length == 1 {
            let mut probe_index = scan_index;
            while read_byte(&line_bytes, probe_index) != delimiter_byte
                && is_c_space(read_byte(&line_bytes, probe_index))
            {
                probe_index += 1;
            }
            if probe_index < line_end && line_bytes[probe_index] == enclosure_byte {
                scan_index = probe_index;
            }
        }
        if is_first_field && scan_index == line_end {
            return None;
        }
        is_first_field = false;
        if step_length != 0 && read_byte(&line_bytes, scan_index) == enclosure_byte {
            // An enclosed field (php-src's "2A").
            let mut quote_state = 0u8;
            scan_index += 1;
            let mut hunk_start = scan_index;
            loop {
                if step_length == 0 {
                    if quote_state == 2 {
                        field_bytes.extend_from_slice(&line_bytes[hunk_start..scan_index - 1]);
                        hunk_start = scan_index;
                        break;
                    }
                    if quote_state == 1 {
                        field_bytes.extend_from_slice(&line_bytes[hunk_start..scan_index]);
                        hunk_start = scan_index;
                    }
                    if hunk_start != line_end {
                        let copy_end = scan_index.min(line_bytes.len());
                        field_bytes
                            .extend_from_slice(&line_bytes[hunk_start.min(copy_end)..copy_end]);
                        hunk_start = scan_index;
                    }
                    // The line end is part of the field.
                    field_bytes.extend_from_slice(&line_bytes[line_end..]);
                    match fetch_next_line() {
                        Some(next_line) => {
                            line_bytes = next_line;
                            line_end = find_line_end(&line_bytes);
                            scan_index = 0;
                            hunk_start = 0;
                            quote_state = 0;
                        }
                        None => {
                            // An unterminated enclosure: the field keeps
                            // the rest.
                            if scan_index > line_end {
                                if hunk_start == scan_index {
                                    hunk_start -= 1;
                                }
                                scan_index -= 1;
                            }
                            break;
                        }
                    }
                } else {
                    let current_byte = read_byte(&line_bytes, scan_index);
                    match quote_state {
                        1 => {
                            scan_index += 1;
                            quote_state = 0;
                        }
                        2 => {
                            if current_byte != enclosure_byte {
                                field_bytes
                                    .extend_from_slice(&line_bytes[hunk_start..scan_index - 1]);
                                hunk_start = scan_index;
                                break;
                            }
                            field_bytes.extend_from_slice(&line_bytes[hunk_start..scan_index]);
                            scan_index += 1;
                            hunk_start = scan_index;
                            quote_state = 0;
                        }
                        _ => {
                            if current_byte == enclosure_byte {
                                quote_state = 2;
                            } else if Some(current_byte) == escape_byte {
                                quote_state = 1;
                            }
                            scan_index += 1;
                        }
                    }
                }
                step_length = usize::from(scan_index < line_end);
            }
            // The rest up to the delimiter belongs to the field too.
            while step_length != 0 && read_byte(&line_bytes, scan_index) != delimiter_byte {
                scan_index += 1;
                step_length = usize::from(scan_index < line_end);
            }
            let copy_end = scan_index.min(line_bytes.len());
            field_bytes.extend_from_slice(&line_bytes[hunk_start.min(copy_end)..copy_end]);
            scan_index += step_length;
        } else {
            // A plain field (php-src's "2B").
            let hunk_start = scan_index;
            while step_length != 0 && read_byte(&line_bytes, scan_index) != delimiter_byte {
                scan_index += 1;
                step_length = usize::from(scan_index < line_end);
            }
            field_bytes
                .extend_from_slice(&line_bytes[hunk_start..scan_index.min(line_bytes.len())]);
            let trimmed_length = find_line_end(&field_bytes);
            field_bytes.truncate(trimmed_length);
            if read_byte(&line_bytes, scan_index) == delimiter_byte {
                scan_index += 1;
            }
        }
        field_items.push(field_bytes);
        if step_length == 0 {
            break;
        }
    }
    Some(field_items)
}

/// C's `isspace()` in the "C" locale.
fn is_c_space(byte_value: u8) -> bool {
    matches!(byte_value, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// php-src's `php_fputcsv()`: one CSV line. A field with the delimiter,
/// the enclosure, the escape character or white space is enclosed, its
/// enclosures doubled (not after the escape character).
pub fn format_csv_line(
    field_items: &[Vec<u8>],
    delimiter_byte: u8,
    enclosure_byte: u8,
    escape_byte: Option<u8>,
    line_ending: &[u8],
) -> Vec<u8> {
    let mut line_bytes = Vec::new();
    for (field_index, field_bytes) in field_items.iter().enumerate() {
        let needs_enclosure = field_bytes.iter().any(|byte_value| {
            *byte_value == delimiter_byte
                || *byte_value == enclosure_byte
                || Some(*byte_value) == escape_byte
                || matches!(byte_value, b'\n' | b'\r' | b'\t' | b' ')
        });
        if needs_enclosure {
            line_bytes.push(enclosure_byte);
            let mut is_escaped = false;
            for byte_value in field_bytes {
                if Some(*byte_value) == escape_byte {
                    is_escaped = true;
                } else if !is_escaped && *byte_value == enclosure_byte {
                    line_bytes.push(enclosure_byte);
                } else {
                    is_escaped = false;
                }
                line_bytes.push(*byte_value);
            }
            line_bytes.push(enclosure_byte);
        } else {
            line_bytes.extend_from_slice(field_bytes);
        }
        if field_index + 1 != field_items.len() {
            line_bytes.push(delimiter_byte);
        }
    }
    line_bytes.extend_from_slice(line_ending);
    line_bytes
}

/// The escape character argument of the CSV functions: one byte, none
/// for `""`, or `\` with a deprecation when it isn't passed.
pub fn read_csv_escape(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
) -> Result<Option<u8>, NativeError> {
    if !native_context.is_argument_passed(parameter_index) {
        native_context.report_deprecation(
            "the $escape parameter must be provided as its default value will change",
        );
        return Ok(Some(b'\\'));
    }
    let escape_text = native_context.read_string_argument(parameter_index);
    match escape_text.get_byte_slice() {
        [] => Ok(None),
        [escape_byte] => Ok(Some(*escape_byte)),
        _ => Err(native_context.create_argument_error(
            "ValueError",
            parameter_index + 1,
            "escape",
            "must be empty or a single character",
        )),
    }
}

/// A single-character argument (`$separator`, `$enclosure`).
pub fn read_single_character(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    parameter_name: &str,
) -> Result<u8, NativeError> {
    let character_text = native_context.read_string_argument(parameter_index);
    match character_text.get_byte_slice() {
        [character_byte] => Ok(*character_byte),
        _ => Err(native_context.create_argument_error(
            "ValueError",
            parameter_index + 1,
            parameter_name,
            "must be a single character",
        )),
    }
}

/// `str_getcsv(string $string, string $separator = ",", string $enclosure = "\"", string $escape = "\\"): array`
pub fn run_str_getcsv(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let delimiter_byte = read_single_character(native_context, 1, "separator")?;
    let enclosure_byte = read_single_character(native_context, 2, "enclosure")?;
    let escape_byte = read_csv_escape(native_context, 3)?;
    let field_items = parse_csv_line(
        source_text.get_byte_slice(),
        delimiter_byte,
        enclosure_byte,
        escape_byte,
    )
    .unwrap_or_default();
    if field_items.is_empty() {
        return Ok(PhpValue::Array(PhpArray::create_list(vec![PhpValue::Null])));
    }
    Ok(PhpValue::Array(PhpArray::create_list(
        field_items
            .iter()
            .map(|field_bytes| make_string_value(field_bytes))
            .collect(),
    )))
}

/// One `sscanf()` conversion's value.
enum ScanValue {
    Converted(PhpValue),
}

/// `sscanf(string $string, string $format, mixed &...$vars): array|int|null`
pub fn run_sscanf(native_context: &mut dyn NativeContext) -> NativeResult {
    let input_text = native_context.read_string_argument(0);
    let format_text = native_context.read_string_argument(1);
    scan_formatted(
        native_context,
        input_text.get_byte_slice(),
        format_text.get_byte_slice(),
        2,
    )
}

/// php-src's `php_sscanf_internal()`: `input_bytes` read by
/// `format_bytes`, into the variables of the variadic parameter at
/// `variable_parameter_index` when some were passed (`sscanf()`, `fscanf()`,
/// `SplFileObject::fscanf()`).
pub fn scan_formatted(
    native_context: &mut dyn NativeContext,
    input_bytes: &[u8],
    format_bytes: &[u8],
    variable_parameter_index: usize,
) -> NativeResult {
    let mut converted_items: Vec<Option<ScanValue>> = Vec::new();
    let mut input_index = 0usize;
    let mut format_index = 0usize;
    let mut has_failed = false;
    let mut has_any_input = false;
    let mut next_variable = 0usize;
    let assign_item = |converted_items: &mut Vec<Option<ScanValue>>,
                       variable_index: usize,
                       scan_value: ScanValue| {
        if converted_items.len() <= variable_index {
            converted_items.resize_with(variable_index + 1, || None);
        }
        converted_items[variable_index] = Some(scan_value);
    };
    // First count the conversions, so unassigned ones are null.
    let mut conversion_count = 0usize;
    {
        let mut count_index = 0;
        while count_index < format_bytes.len() {
            if format_bytes[count_index] == b'%' {
                count_index += 1;
                if format_bytes.get(count_index) == Some(&b'%') {
                    count_index += 1;
                    continue;
                }
                if format_bytes.get(count_index) == Some(&b'*') {
                    count_index += 1;
                    continue;
                }
                conversion_count += 1;
            }
            count_index += 1;
        }
    }
    while format_index < format_bytes.len() && !has_failed {
        let format_byte = format_bytes[format_index];
        if format_byte.is_ascii_whitespace() {
            while input_index < input_bytes.len() && input_bytes[input_index].is_ascii_whitespace()
            {
                input_index += 1;
            }
            format_index += 1;
            continue;
        }
        if format_byte != b'%' {
            if input_index >= input_bytes.len() || input_bytes[input_index] != format_byte {
                break;
            }
            input_index += 1;
            format_index += 1;
            continue;
        }
        format_index += 1;
        if format_bytes.get(format_index) == Some(&b'%') {
            if input_bytes.get(input_index) != Some(&b'%') {
                break;
            }
            input_index += 1;
            format_index += 1;
            continue;
        }
        let is_suppressed = format_bytes.get(format_index) == Some(&b'*');
        if is_suppressed {
            format_index += 1;
        }
        let mut variable_index = next_variable;
        let digit_start = format_index;
        while format_bytes
            .get(format_index)
            .is_some_and(u8::is_ascii_digit)
        {
            format_index += 1;
        }
        let mut field_width: Option<usize> =
            std::str::from_utf8(&format_bytes[digit_start..format_index])
                .ok()
                .and_then(|width_text| width_text.parse().ok());
        if format_bytes.get(format_index) == Some(&b'$') {
            variable_index = field_width.unwrap_or(1).saturating_sub(1);
            format_index += 1;
            let width_start = format_index;
            while format_bytes
                .get(format_index)
                .is_some_and(u8::is_ascii_digit)
            {
                format_index += 1;
            }
            field_width = std::str::from_utf8(&format_bytes[width_start..format_index])
                .ok()
                .and_then(|width_text| width_text.parse().ok());
        }
        while matches!(format_bytes.get(format_index), Some(b'h' | b'l' | b'L')) {
            format_index += 1;
        }
        let Some(&conversion_byte) = format_bytes.get(format_index) else {
            break;
        };
        format_index += 1;
        if !is_suppressed && conversion_byte != b'%' {
            next_variable = variable_index + 1;
        }
        if conversion_byte == b'n' {
            if !is_suppressed {
                assign_item(
                    &mut converted_items,
                    variable_index,
                    ScanValue::Converted(PhpValue::Int(input_index as i64)),
                );
            }
            continue;
        }
        if conversion_byte != b'c' && conversion_byte != b'[' {
            while input_index < input_bytes.len() && input_bytes[input_index].is_ascii_whitespace()
            {
                input_index += 1;
            }
        }
        if input_index >= input_bytes.len() {
            break;
        }
        has_any_input = true;
        let width_limit = field_width.filter(|width_value| *width_value > 0);
        let available_end = width_limit.map_or(input_bytes.len(), |width_value| {
            (input_index + width_value).min(input_bytes.len())
        });
        let converted_value = match conversion_byte {
            b'c' => {
                let char_count = width_limit.unwrap_or(1);
                let end_index = (input_index + char_count).min(input_bytes.len());
                let value = make_string_value(&input_bytes[input_index..end_index]);
                input_index = end_index;
                Some(value)
            }
            b's' => {
                let start_index = input_index;
                while input_index < available_end && !input_bytes[input_index].is_ascii_whitespace()
                {
                    input_index += 1;
                }
                Some(make_string_value(&input_bytes[start_index..input_index]))
            }
            b'[' => {
                let mut is_negated = false;
                if format_bytes.get(format_index) == Some(&b'^') {
                    is_negated = true;
                    format_index += 1;
                }
                let set_start = format_index;
                if format_bytes.get(format_index) == Some(&b']') {
                    format_index += 1;
                }
                while format_index < format_bytes.len() && format_bytes[format_index] != b']' {
                    format_index += 1;
                }
                let set_bytes = format_bytes[set_start..format_index].to_vec();
                format_index += 1;
                let mut set_mask = [false; 256];
                let mut set_index = 0;
                while set_index < set_bytes.len() {
                    if set_index + 2 < set_bytes.len() && set_bytes[set_index + 1] == b'-' {
                        for range_byte in set_bytes[set_index].min(set_bytes[set_index + 2])
                            ..=set_bytes[set_index].max(set_bytes[set_index + 2])
                        {
                            set_mask[range_byte as usize] = true;
                        }
                        set_index += 3;
                    } else {
                        set_mask[set_bytes[set_index] as usize] = true;
                        set_index += 1;
                    }
                }
                let start_index = input_index;
                while input_index < available_end
                    && set_mask[input_bytes[input_index] as usize] != is_negated
                {
                    input_index += 1;
                }
                if input_index == start_index {
                    has_failed = true;
                    None
                } else {
                    Some(make_string_value(&input_bytes[start_index..input_index]))
                }
            }
            b'd' | b'i' | b'u' | b'x' | b'X' | b'o' => {
                let number_base = match conversion_byte {
                    b'x' | b'X' => 16,
                    b'o' => 8,
                    b'i' => 0,
                    _ => 10,
                };
                let start_index = input_index;
                if input_index < available_end && matches!(input_bytes[input_index], b'+' | b'-') {
                    input_index += 1;
                }
                let mut actual_base = number_base;
                if actual_base == 0 {
                    actual_base = if input_bytes.get(input_index) == Some(&b'0') {
                        if matches!(input_bytes.get(input_index + 1), Some(b'x' | b'X')) {
                            16
                        } else {
                            8
                        }
                    } else {
                        10
                    };
                }
                if actual_base == 16
                    && input_bytes.get(input_index) == Some(&b'0')
                    && matches!(input_bytes.get(input_index + 1), Some(b'x' | b'X'))
                    && input_index + 2 < available_end
                {
                    input_index += 2;
                }
                let digit_start = input_index;
                while input_index < available_end
                    && (input_bytes[input_index] as char).is_digit(actual_base)
                {
                    input_index += 1;
                }
                if input_index == digit_start {
                    input_index = start_index;
                    has_failed = true;
                    None
                } else {
                    let parsed_value = crate::type_function::parse_int_with_base(
                        &input_bytes[start_index..input_index],
                        i64::from(actual_base),
                    );
                    Some(if conversion_byte == b'u' && parsed_value < 0 {
                        PhpValue::from((parsed_value as u64).to_string().as_str())
                    } else {
                        PhpValue::Int(parsed_value)
                    })
                }
            }
            b'f' | b'e' | b'E' | b'g' => {
                let start_index = input_index;
                let (float_value, consumed_length) =
                    nphp_ext_api::nphp_runtime::numeric_string::parse_float_prefix(
                        &input_bytes[input_index..available_end],
                    );
                if consumed_length == 0 {
                    has_failed = true;
                    None
                } else {
                    input_index = start_index + consumed_length;
                    Some(PhpValue::Float(float_value))
                }
            }
            other_byte => {
                return Err(NativeError::create_value_error(format!(
                    "Bad scan conversion character \"{}\"",
                    other_byte as char
                )));
            }
        };
        if let Some(converted_value) = converted_value
            && !is_suppressed
        {
            assign_item(
                &mut converted_items,
                variable_index,
                ScanValue::Converted(converted_value),
            );
        }
    }
    let variable_count = match native_context.read_argument(variable_parameter_index) {
        PhpValue::Array(variable_array) => variable_array.get_length(),
        _ => 0,
    };
    if variable_count > 0 {
        if variable_count != conversion_count {
            return Err(NativeError::create_value_error(
                "Different numbers of variable names and field specifiers",
            ));
        }
        let mut assigned_count = 0;
        if let PhpValue::Array(variable_array) =
            native_context.read_argument(variable_parameter_index)
        {
            for (variable_index, (_, variable_value)) in
                variable_array.iterate_entry_items().enumerate()
            {
                if let (
                    PhpValue::Reference(variable_reference),
                    Some(Some(ScanValue::Converted(converted_value))),
                ) = (variable_value, converted_items.get(variable_index))
                {
                    variable_reference.set_value(converted_value.clone());
                    assigned_count += 1;
                }
            }
        }
        if !has_any_input && input_index >= input_bytes.len() && assigned_count == 0 {
            return Ok(PhpValue::Int(-1));
        }
        return Ok(PhpValue::Int(assigned_count));
    }
    if !has_any_input && input_bytes.is_empty() {
        return Ok(PhpValue::Null);
    }
    let mut result_items = Vec::with_capacity(conversion_count);
    for conversion_index in 0..conversion_count {
        result_items.push(match converted_items.get(conversion_index) {
            Some(Some(ScanValue::Converted(converted_value))) => converted_value.clone(),
            _ => PhpValue::Null,
        });
    }
    Ok(PhpValue::Array(PhpArray::create_list(result_items)))
}
