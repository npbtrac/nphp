//! `iptcparse()` and `iptcembed()`, ported from php-src's
//! `ext/standard/iptc.c` (PHP 8.5.13).

use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpString,
    PhpValue, make_string_value,
};

const M_EOI: i32 = 0xD9;
const M_SOS: i32 = 0xDA;
const M_APP0: i32 = 0xE0;
const M_APP1: i32 = 0xE1;
const M_APP13: i32 = 0xED;
const END_OF_FILE: i32 = -1;

/// `iptcparse(string $iptc_block): array|false`
pub fn run_iptcparse(native_context: &mut dyn NativeContext) -> NativeResult {
    let block_text = native_context.read_string_argument(0);
    let block_bytes = block_text.get_byte_slice();
    let block_length = block_bytes.len();
    // php-src reads the string's terminating NUL past its end.
    let read_byte = |byte_index: usize| block_bytes.get(byte_index).copied().unwrap_or(0);
    let mut byte_index = 0usize;
    while byte_index < block_length {
        if read_byte(byte_index) == 0x1c && matches!(read_byte(byte_index + 1), 0x01 | 0x02) {
            break;
        }
        byte_index += 1;
    }
    let mut tag_array: Option<PhpArray> = None;
    while byte_index < block_length {
        let marker_byte = read_byte(byte_index);
        byte_index += 1;
        if marker_byte != 0x1c {
            break;
        }
        if byte_index + 4 >= block_length {
            break;
        }
        let dataset_number = read_byte(byte_index);
        let record_number = read_byte(byte_index + 1);
        byte_index += 2;
        let value_length = if read_byte(byte_index) & 0x80 != 0 {
            if byte_index + 6 >= block_length {
                break;
            }
            let long_length = (u64::from(read_byte(byte_index + 2)) << 24)
                + (u64::from(read_byte(byte_index + 3)) << 16)
                + (u64::from(read_byte(byte_index + 4)) << 8)
                + u64::from(read_byte(byte_index + 5));
            byte_index += 6;
            long_length as usize
        } else {
            let short_length =
                (usize::from(read_byte(byte_index)) << 8) | usize::from(read_byte(byte_index + 1));
            byte_index += 2;
            short_length
        };
        if value_length > block_length || byte_index + value_length > block_length {
            break;
        }
        let tag_key = ArrayKey::String(PhpString::from(
            format!("{dataset_number}#{record_number:03}").as_str(),
        ));
        let result_array = tag_array.get_or_insert_with(PhpArray::create_empty);
        let mut value_list = match result_array.get_value(&tag_key) {
            Some(PhpValue::Array(existing_list)) => existing_list.clone(),
            _ => PhpArray::create_empty(),
        };
        let _ = value_list.push_value(make_string_value(
            &block_bytes[byte_index..byte_index + value_length],
        ));
        result_array.set_value(tag_key, PhpValue::Array(value_list));
        byte_index += value_length;
    }
    Ok(match tag_array {
        Some(result_array) => PhpValue::Array(result_array),
        None => PhpValue::Bool(false),
    })
}

/// The state of one `iptcembed()`: the file being read, where the bytes
/// go (the output when spooling, a buffer of php-src's size), and the
/// position.
struct EmbedState<'source> {
    source_bytes: &'source [u8],
    read_index: usize,
    spool_mode: i64,
    /// The returned string (php-src's `spoolbuf`), with its capacity.
    spool_buffer: Option<(Vec<u8>, usize)>,
}

impl EmbedState<'_> {
    /// php-src's `php_iptc_put1()`.
    fn put_byte(&mut self, native_context: &mut dyn NativeContext, put_byte: u8) -> i32 {
        if self.spool_mode > 0 {
            native_context.write_output_now(&[put_byte]);
        }
        if let Some((buffer_bytes, buffer_capacity)) = &mut self.spool_buffer {
            if buffer_bytes.len() >= *buffer_capacity {
                return END_OF_FILE;
            }
            buffer_bytes.push(put_byte);
        }
        i32::from(put_byte)
    }

    /// php-src's `php_iptc_get1()`; `is_spooled` false is its call with
    /// no spooling and no buffer.
    fn get_byte(&mut self, native_context: &mut dyn NativeContext, is_spooled: bool) -> i32 {
        let Some(read_byte) = self.source_bytes.get(self.read_index).copied() else {
            return END_OF_FILE;
        };
        self.read_index += 1;
        if !is_spooled {
            return i32::from(read_byte);
        }
        if self.spool_mode > 0 {
            native_context.write_output_now(&[read_byte]);
        }
        if let Some((buffer_bytes, buffer_capacity)) = &mut self.spool_buffer {
            if buffer_bytes.len() >= *buffer_capacity {
                return END_OF_FILE;
            }
            buffer_bytes.push(read_byte);
        }
        i32::from(read_byte)
    }

    /// php-src's `php_iptc_read_remaining()`.
    fn read_remaining(&mut self, native_context: &mut dyn NativeContext) {
        while self.get_byte(native_context, true) != END_OF_FILE {}
    }

    /// php-src's `php_iptc_skip_variable()`.
    fn skip_variable(&mut self, native_context: &mut dyn NativeContext, is_spooled: bool) {
        let high_byte = self.get_byte(native_context, is_spooled);
        if high_byte == END_OF_FILE {
            return;
        }
        let low_byte = self.get_byte(native_context, is_spooled);
        if low_byte == END_OF_FILE {
            return;
        }
        let mut remaining_count = ((high_byte as u32) << 8)
            .wrapping_add(low_byte as u32)
            .wrapping_sub(2);
        while remaining_count != 0 {
            remaining_count -= 1;
            if self.get_byte(native_context, is_spooled) == END_OF_FILE {
                return;
            }
        }
    }

    /// php-src's `php_iptc_next_marker()`.
    fn find_next_marker(&mut self, native_context: &mut dyn NativeContext) -> i32 {
        let mut marker_char = self.get_byte(native_context, true);
        if marker_char == END_OF_FILE {
            return M_EOI;
        }
        while marker_char != 0xff {
            marker_char = self.get_byte(native_context, true);
            if marker_char == END_OF_FILE {
                return M_EOI;
            }
        }
        loop {
            marker_char = self.get_byte(native_context, false);
            if marker_char == END_OF_FILE {
                return M_EOI;
            }
            if marker_char == 0xff {
                self.put_byte(native_context, 0xff);
            } else {
                return marker_char;
            }
        }
    }
}

/// `iptcembed(string $iptc_data, string $filename, int $spool = 0): string|bool`
pub fn run_iptcembed(native_context: &mut dyn NativeContext) -> NativeResult {
    let iptc_text = native_context.read_string_argument(0);
    let path_text = native_context.read_string_argument(1);
    let spool_mode = native_context.read_int_argument(2);
    if path_text.get_byte_slice().contains(&0) {
        return Err(NativeError::create_value_error(
            "iptcembed(): Argument #2 ($filename) must not contain any null bytes",
        ));
    }
    let mut iptc_bytes = iptc_text.get_byte_slice().to_vec();
    if iptc_bytes.len() >= usize::MAX - 29 - 1025 {
        return Err(NativeError::create_value_error(
            "iptcembed(): Argument #1 ($iptc_data) is too large",
        ));
    }
    use std::os::unix::ffi::OsStrExt;
    let source_path = std::path::Path::new(std::ffi::OsStr::from_bytes(path_text.get_byte_slice()));
    let source_bytes = match native_context
        .get_file_access()
        .read_file_bytes(source_path)
    {
        Ok(source_bytes) => source_bytes,
        Err(_) => {
            native_context.report_warning(&format!(
                "Unable to open {}",
                path_text.convert_to_lossy_text()
            ));
            return Ok(PhpValue::Bool(false));
        }
    };
    let spool_buffer = (spool_mode < 2).then(|| {
        let buffer_capacity = iptc_bytes.len() + 29 + 1024 + 1 + source_bytes.len();
        (Vec::with_capacity(buffer_capacity), buffer_capacity)
    });
    let mut embed_state = EmbedState {
        source_bytes: &source_bytes,
        read_index: 0,
        spool_mode,
        spool_buffer,
    };
    if embed_state.get_byte(native_context, true) != 0xFF
        || embed_state.get_byte(native_context, true) != 0xD8
    {
        return Ok(PhpValue::Bool(false));
    }
    let mut has_written = false;
    loop {
        let marker_code = embed_state.find_next_marker(native_context);
        if marker_code == M_EOI {
            break;
        }
        if marker_code != M_APP13 && embed_state.put_byte(native_context, marker_code as u8) < 0 {
            return Ok(PhpValue::Bool(false));
        }
        match marker_code {
            M_APP13 => {
                // The new APP13 replaces the old one.
                embed_state.skip_variable(native_context, false);
                embed_state.get_byte(native_context, false);
                embed_state.read_remaining(native_context);
                break;
            }
            M_APP0 | M_APP1 => {
                if has_written {
                    continue;
                }
                has_written = true;
                embed_state.skip_variable(native_context, true);
                if iptc_bytes.len() & 1 != 0 {
                    // php-src reads the string's terminating NUL.
                    iptc_bytes.push(0);
                }
                let mut photoshop_header = *b"\xFF\xED\0\0Photoshop 3.0\x008BIM\x04\x04\0\0\0\0";
                let header_length = iptc_bytes.len() + 28;
                photoshop_header[2] = (header_length >> 8) as u8;
                photoshop_header[3] = (header_length & 0xff) as u8;
                for header_byte in photoshop_header {
                    if embed_state.put_byte(native_context, header_byte) < 0 {
                        return Ok(PhpValue::Bool(false));
                    }
                }
                let length_bytes = [
                    (iptc_bytes.len() >> 8) as u8,
                    (iptc_bytes.len() & 0xff) as u8,
                ];
                for length_byte in length_bytes {
                    if embed_state.put_byte(native_context, length_byte) < 0 {
                        return Ok(PhpValue::Bool(false));
                    }
                }
                for iptc_byte in iptc_bytes.iter().copied() {
                    if embed_state.put_byte(native_context, iptc_byte) < 0 {
                        return Ok(PhpValue::Bool(false));
                    }
                }
            }
            M_SOS => {
                embed_state.read_remaining(native_context);
                break;
            }
            _ => embed_state.skip_variable(native_context, true),
        }
    }
    Ok(match embed_state.spool_buffer {
        Some((buffer_bytes, _)) => make_string_value(&buffer_bytes),
        None => PhpValue::Bool(true),
    })
}
