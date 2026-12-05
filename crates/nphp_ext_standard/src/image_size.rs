//! `getimagesize()`, `getimagesizefromstring()`,
//! `image_type_to_mime_type()` and `image_type_to_extension()`, ported
//! from php-src's `ext/standard/image.c` (PHP 8.5.13): the type is told
//! from the first bytes as `php_getimagetype()` does, and each format's
//! handler reads its header through [`ImageStream`], which keeps php-src's
//! stream rules (reads past the end come back short, seeks forward always
//! succeed, `feof()` turns true as a file or memory stream's does). AVIF
//! and HEIF go through [`crate::avif_info`], php-src's libavifinfo; SVG
//! (`IMAGETYPE_SVG`, which php-src's libxml extension registers) through
//! libxml2's reader when the `svg-image` feature is on.

use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeResult, PhpArray, PhpString,
    PhpValue, make_string_value,
};

pub const IMAGE_FILETYPE_UNKNOWN: i64 = 0;
pub const IMAGE_FILETYPE_GIF: i64 = 1;
pub const IMAGE_FILETYPE_JPEG: i64 = 2;
pub const IMAGE_FILETYPE_PNG: i64 = 3;
pub const IMAGE_FILETYPE_SWF: i64 = 4;
pub const IMAGE_FILETYPE_PSD: i64 = 5;
pub const IMAGE_FILETYPE_BMP: i64 = 6;
pub const IMAGE_FILETYPE_TIFF_II: i64 = 7;
pub const IMAGE_FILETYPE_TIFF_MM: i64 = 8;
pub const IMAGE_FILETYPE_JPC: i64 = 9;
pub const IMAGE_FILETYPE_JP2: i64 = 10;
pub const IMAGE_FILETYPE_JPX: i64 = 11;
pub const IMAGE_FILETYPE_JB2: i64 = 12;
pub const IMAGE_FILETYPE_SWC: i64 = 13;
pub const IMAGE_FILETYPE_IFF: i64 = 14;
pub const IMAGE_FILETYPE_WBMP: i64 = 15;
pub const IMAGE_FILETYPE_XBM: i64 = 16;
pub const IMAGE_FILETYPE_ICO: i64 = 17;
pub const IMAGE_FILETYPE_WEBP: i64 = 18;
pub const IMAGE_FILETYPE_AVIF: i64 = 19;
pub const IMAGE_FILETYPE_HEIF: i64 = 20;
/// The type php-src's libxml extension registers for SVG (the first
/// after `IMAGE_FILETYPE_FIXED_COUNT`).
pub const IMAGE_FILETYPE_SVG: i64 = 21;

/// The byte count of each TIFF tag format, php-src's
/// `php_tiff_bytes_per_format` (exif shares it).
pub const TIFF_BYTES_PER_FORMAT: [usize; 13] = [0, 1, 1, 2, 4, 8, 1, 1, 2, 4, 8, 4, 8];

const M_SOF0: u32 = 0xC0;
const M_SOF15: u32 = 0xCF;
const M_EOI: u32 = 0xD9;
const M_SOS: u32 = 0xDA;
const M_APP0: u32 = 0xE0;
const M_APP15: u32 = 0xEF;
const M_PSEUDO: u32 = 0xFFD8;

/// The bytes of an image read like a php-src stream (a plain file's, or
/// the memory stream `getimagesizefromstring()` opens).
pub struct ImageStream<'source> {
    source_bytes: &'source [u8],
    read_position: u64,
    is_memory_stream: bool,
    is_at_end: bool,
}

impl<'source> ImageStream<'source> {
    /// A stream over `source_bytes`; `is_memory_stream` tells the memory
    /// stream `getimagesizefromstring()` opens from a file.
    pub fn create_stream(source_bytes: &'source [u8], is_memory_stream: bool) -> Self {
        ImageStream {
            source_bytes,
            read_position: 0,
            is_memory_stream,
            is_at_end: false,
        }
    }

    /// `php_stream_read()`: copies up to `target_bytes.len()` bytes,
    /// returns how many.
    pub fn read_into(&mut self, target_bytes: &mut [u8]) -> usize {
        if target_bytes.is_empty() {
            return 0;
        }
        let source_length = self.source_bytes.len() as u64;
        if self.read_position >= source_length {
            self.is_at_end = true;
            return 0;
        }
        let start_index = self.read_position as usize;
        let copy_count = target_bytes
            .len()
            .min(self.source_bytes.len() - start_index);
        target_bytes[..copy_count]
            .copy_from_slice(&self.source_bytes[start_index..start_index + copy_count]);
        self.read_position += copy_count as u64;
        // php_stream_read() reads on until it has them all, for files and
        // memory streams alike, so a short read has seen the end.
        if copy_count < target_bytes.len() {
            self.is_at_end = true;
        }
        copy_count
    }

    /// Reads up to `byte_count` bytes into a new buffer.
    pub fn read_vector(&mut self, byte_count: usize) -> Vec<u8> {
        let available_count = (self.source_bytes.len() as u64).saturating_sub(self.read_position);
        let mut read_buffer = vec![0u8; byte_count.min(available_count as usize + 1)];
        let read_count = self.read_into(&mut read_buffer);
        read_buffer.truncate(read_count);
        read_buffer
    }

    /// `php_stream_getc()`: the next byte, or -1 at the end.
    pub fn read_char(&mut self) -> i32 {
        let mut single_byte = [0u8; 1];
        if self.read_into(&mut single_byte) == 1 {
            i32::from(single_byte[0])
        } else {
            -1
        }
    }

    /// `php_stream_seek()` from the current position: false when the
    /// position would fall before the start.
    pub fn seek_relative(&mut self, byte_offset: i64) -> bool {
        let new_position = self.read_position as i128 + i128::from(byte_offset);
        if new_position < 0 {
            return false;
        }
        self.read_position = new_position.min(i128::from(u64::MAX)) as u64;
        self.is_at_end = false;
        true
    }

    /// `php_stream_seek()` from the start.
    pub fn seek_absolute(&mut self, byte_offset: i64) -> bool {
        if byte_offset < 0 {
            return false;
        }
        self.read_position = byte_offset as u64;
        self.is_at_end = false;
        true
    }

    /// `php_stream_rewind()`.
    pub fn rewind_stream(&mut self) -> bool {
        self.seek_absolute(0)
    }

    /// `php_stream_tell()`.
    pub fn get_position(&self) -> u64 {
        self.read_position
    }

    /// `php_stream_eof()`.
    pub fn is_at_end(&self) -> bool {
        self.is_at_end
    }

    /// Whether the bytes are a memory stream's rather than a file's.
    pub fn is_memory_stream(&self) -> bool {
        self.is_memory_stream
    }

    /// `php_stream_gets()` with no length: the next line with its
    /// newline, or `None` at the end.
    fn read_line(&mut self) -> Option<&'source [u8]> {
        let source_length = self.source_bytes.len() as u64;
        if self.read_position >= source_length {
            self.is_at_end = true;
            return None;
        }
        let start_index = self.read_position as usize;
        let rest_bytes = &self.source_bytes[start_index..];
        let line_length = match rest_bytes.iter().position(|line_byte| *line_byte == b'\n') {
            Some(newline_index) => newline_index + 1,
            None => rest_bytes.len(),
        };
        self.read_position += line_length as u64;
        Some(&rest_bytes[..line_length])
    }
}

/// php-src's `struct php_gfxinfo`.
#[derive(Default, Debug, Clone)]
pub struct GraphicInfo {
    pub image_width: u32,
    pub image_height: u32,
    pub bit_count: u32,
    pub channel_count: u32,
    pub width_unit: Option<Vec<u8>>,
    pub height_unit: Option<Vec<u8>>,
}

fn read_big_u32(source_bytes: &[u8]) -> u32 {
    u32::from_be_bytes([
        source_bytes[0],
        source_bytes[1],
        source_bytes[2],
        source_bytes[3],
    ])
}

/// Reads exactly `N` bytes, or `None`.
fn read_exact_array<const BYTE_COUNT: usize>(
    image_stream: &mut ImageStream,
) -> Option<[u8; BYTE_COUNT]> {
    let mut read_buffer = [0u8; BYTE_COUNT];
    (image_stream.read_into(&mut read_buffer) == BYTE_COUNT).then_some(read_buffer)
}

fn handle_gif(image_stream: &mut ImageStream) -> Option<GraphicInfo> {
    if !image_stream.seek_relative(3) {
        return None;
    }
    let dimension_bytes = read_exact_array::<5>(image_stream)?;
    Some(GraphicInfo {
        image_width: u32::from(dimension_bytes[0]) | (u32::from(dimension_bytes[1]) << 8),
        image_height: u32::from(dimension_bytes[2]) | (u32::from(dimension_bytes[3]) << 8),
        bit_count: if dimension_bytes[4] & 0x80 != 0 {
            u32::from(dimension_bytes[4] & 0x07) + 1
        } else {
            0
        },
        channel_count: 3,
        ..GraphicInfo::default()
    })
}

fn handle_psd(image_stream: &mut ImageStream) -> Option<GraphicInfo> {
    if !image_stream.seek_relative(11) {
        return None;
    }
    let dimension_bytes = read_exact_array::<8>(image_stream)?;
    Some(GraphicInfo {
        image_height: read_big_u32(&dimension_bytes[0..4]),
        image_width: read_big_u32(&dimension_bytes[4..8]),
        ..GraphicInfo::default()
    })
}

fn handle_bmp(image_stream: &mut ImageStream) -> Option<GraphicInfo> {
    if !image_stream.seek_relative(11) {
        return None;
    }
    let dimension_bytes = read_exact_array::<16>(image_stream)?;
    let header_size = u32::from_le_bytes([
        dimension_bytes[0],
        dimension_bytes[1],
        dimension_bytes[2],
        dimension_bytes[3],
    ]) as i32;
    if header_size == 12 {
        Some(GraphicInfo {
            image_width: u32::from(u16::from_le_bytes([dimension_bytes[4], dimension_bytes[5]])),
            image_height: u32::from(u16::from_le_bytes([dimension_bytes[6], dimension_bytes[7]])),
            bit_count: u32::from(dimension_bytes[11]),
            ..GraphicInfo::default()
        })
    } else if header_size > 12 && (header_size <= 64 || header_size == 108 || header_size == 124) {
        let raw_height = u32::from_le_bytes([
            dimension_bytes[8],
            dimension_bytes[9],
            dimension_bytes[10],
            dimension_bytes[11],
        ]);
        Some(GraphicInfo {
            image_width: u32::from_le_bytes([
                dimension_bytes[4],
                dimension_bytes[5],
                dimension_bytes[6],
                dimension_bytes[7],
            ]),
            // C's abs() of INT_MIN stays INT_MIN.
            image_height: (raw_height as i32).wrapping_abs() as u32,
            bit_count: u32::from(u16::from_le_bytes([
                dimension_bytes[14],
                dimension_bytes[15],
            ])),
            ..GraphicInfo::default()
        })
    } else {
        None
    }
}

/// php-src's `php_swf_get_bits()`.
fn read_swf_bits(buffer_bytes: &[u8], bit_position: u32, bit_count: u32) -> u64 {
    let mut bit_value: u64 = 0;
    for loop_index in bit_position..bit_position.saturating_add(bit_count) {
        let buffer_byte = buffer_bytes
            .get((loop_index / 8) as usize)
            .copied()
            .unwrap_or(0);
        let bit_flag = u64::from((buffer_byte >> (7 - (loop_index % 8))) & 0x01);
        let shift_count = bit_count - (loop_index - bit_position) - 1;
        bit_value = bit_value.wrapping_add(bit_flag.checked_shl(shift_count).unwrap_or(0));
    }
    bit_value
}

/// The width and height of a SWF rectangle (in twips, divided by 20).
fn read_swf_rectangle(buffer_bytes: &[u8]) -> (u32, u32) {
    let field_bits = read_swf_bits(buffer_bytes, 0, 5) as u32;
    let read_field =
        |field_index: u32| read_swf_bits(buffer_bytes, 5 + field_index * field_bits, field_bits);
    // C's unsigned long arithmetic, kept in an unsigned int.
    let image_width = (read_field(1).wrapping_sub(read_field(0)) / 20) as u32;
    let image_height = (read_field(3).wrapping_sub(read_field(2)) / 20) as u32;
    (image_width, image_height)
}

fn handle_swf(image_stream: &mut ImageStream) -> Option<GraphicInfo> {
    if !image_stream.seek_relative(5) {
        return None;
    }
    let rectangle_bytes = read_exact_array::<32>(image_stream)?;
    let (image_width, image_height) = read_swf_rectangle(&rectangle_bytes);
    Some(GraphicInfo {
        image_width,
        image_height,
        ..GraphicInfo::default()
    })
}

/// zlib's `uncompress()` into a buffer of `output_capacity` bytes: its
/// status (`Z_OK` is 0, `Z_BUF_ERROR` -5) and the bytes written.
fn uncompress_zlib(input_bytes: &[u8], output_capacity: usize) -> (i32, Vec<u8>) {
    use nphp_zlib_sys as zlib_sys;
    let mut output_bytes = vec![0u8; output_capacity];
    let mut zlib_stream = zlib_sys::z_stream::create_zeroed();
    // SAFETY: the stream is zeroed; input and output outlive the calls,
    // and inflateEnd() frees what inflateInit2() allocated.
    unsafe {
        if zlib_sys::inflateInit2(&mut zlib_stream, 15) != 0 {
            return (-4, Vec::new());
        }
        // zlib's uncompress2(): feed and drain at most UINT_MAX at a time.
        let mut input_left = input_bytes.len();
        let mut output_left = output_capacity;
        zlib_stream.next_in = input_bytes.as_ptr();
        zlib_stream.next_out = output_bytes.as_mut_ptr();
        let chunk_limit = u32::MAX as usize;
        let mut inflate_status;
        loop {
            if zlib_stream.avail_out == 0 {
                zlib_stream.avail_out = output_left.min(chunk_limit) as u32;
                output_left -= zlib_stream.avail_out as usize;
            }
            if zlib_stream.avail_in == 0 {
                zlib_stream.avail_in = input_left.min(chunk_limit) as u32;
                input_left -= zlib_stream.avail_in as usize;
            }
            inflate_status = zlib_sys::inflate(&mut zlib_stream, 0);
            if inflate_status != 0 {
                break;
            }
        }
        let written_count = zlib_stream.total_out as usize;
        let space_left = output_left + zlib_stream.avail_out as usize;
        zlib_sys::inflateEnd(&mut zlib_stream);
        output_bytes.truncate(written_count);
        let final_status = match inflate_status {
            1 => 0,
            2 => -3,
            -5 if space_left != 0 => -3,
            other_status => other_status,
        };
        (final_status, output_bytes)
    }
}

/// php-src's `php_handle_swc()`: a zlib-compressed SWF.
fn handle_swc(image_stream: &mut ImageStream) -> Option<GraphicInfo> {
    if !image_stream.seek_relative(5) {
        return None;
    }
    let compressed_head = read_exact_array::<64>(image_stream)?;
    let mut rectangle_bytes = vec![0u8; 65];
    let (mut zlib_status, first_output) = uncompress_zlib(&compressed_head, 64);
    rectangle_bytes[..first_output.len()].copy_from_slice(&first_output);
    if zlib_status != 0 {
        // Read the rest of the file and try buffers 2, 4, ... 2^15 times
        // as large as it.
        if !image_stream.seek_absolute(8) {
            return None;
        }
        let rest_bytes = image_stream.read_vector(usize::MAX);
        let mut size_factor: usize = 1;
        loop {
            size_factor <<= 1;
            let Some(buffer_capacity) = rest_bytes.len().checked_mul(size_factor) else {
                zlib_status = -4;
                break;
            };
            // php-src's fallible realloc: past memory_limit, its error.
            if !nphp_ext_api::nphp_runtime::allocation_counter::reserve_memory_room(buffer_capacity)
            {
                return None;
            }
            let (retry_status, retry_output) = uncompress_zlib(&rest_bytes, buffer_capacity);
            zlib_status = retry_status;
            if zlib_status == 0 {
                let copy_count = first_output.len().min(retry_output.len());
                rectangle_bytes[..copy_count].copy_from_slice(&retry_output[..copy_count]);
            }
            if !(zlib_status == -5 && size_factor < (1 << 15)) {
                break;
            }
        }
    }
    if zlib_status != 0 {
        return None;
    }
    let (image_width, image_height) = read_swf_rectangle(&rectangle_bytes);
    Some(GraphicInfo {
        image_width,
        image_height,
        ..GraphicInfo::default()
    })
}

fn handle_png(image_stream: &mut ImageStream) -> Option<GraphicInfo> {
    if !image_stream.seek_relative(8) {
        return None;
    }
    let dimension_bytes = read_exact_array::<9>(image_stream)?;
    Some(GraphicInfo {
        image_width: read_big_u32(&dimension_bytes[0..4]),
        image_height: read_big_u32(&dimension_bytes[4..8]),
        bit_count: u32::from(dimension_bytes[8]),
        ..GraphicInfo::default()
    })
}

/// php-src's `php_read2()`: 0 when the bytes aren't there.
fn read_big_u16(image_stream: &mut ImageStream) -> u32 {
    match read_exact_array::<2>(image_stream) {
        Some(value_bytes) => u32::from(u16::from_be_bytes(value_bytes)),
        None => 0,
    }
}

/// php-src's `php_read4()`.
fn read_big_u32_value(image_stream: &mut ImageStream) -> u32 {
    match read_exact_array::<4>(image_stream) {
        Some(value_bytes) => u32::from_be_bytes(value_bytes),
        None => 0,
    }
}

/// php-src's `php_next_marker()`.
fn find_next_marker(
    native_context: &mut dyn NativeContext,
    image_stream: &mut ImageStream,
    is_ff_read: bool,
) -> u32 {
    if !is_ff_read {
        let mut extraneous_count: usize = 0;
        loop {
            let marker_char = image_stream.read_char();
            if marker_char == 0xFF {
                break;
            }
            if marker_char < 0 {
                return M_EOI;
            }
            extraneous_count += 1;
        }
        if extraneous_count != 0 {
            native_context.report_warning(&format!(
                "Corrupt JPEG data: {extraneous_count} extraneous bytes before marker"
            ));
        }
    }
    let mut ff_count = 1;
    let mut marker_char;
    loop {
        marker_char = image_stream.read_char();
        if marker_char < 0 {
            return M_EOI;
        }
        ff_count += 1;
        if marker_char != 0xFF {
            break;
        }
    }
    if ff_count < 2 {
        return M_EOI;
    }
    marker_char as u32
}

/// php-src's `php_skip_variable()`.
fn skip_variable_block(image_stream: &mut ImageStream) -> bool {
    let block_length = i64::from(read_big_u16(image_stream));
    if block_length < 2 {
        return false;
    }
    image_stream.seek_relative(block_length - 2);
    true
}

/// php-src's `php_read_APP()`.
fn read_app_marker(
    image_stream: &mut ImageStream,
    marker_code: u32,
    info_array: &mut PhpArray,
) -> bool {
    let block_length = read_big_u16(image_stream) as usize;
    if block_length < 2 {
        return false;
    }
    let data_length = block_length - 2;
    let marker_bytes = image_stream.read_vector(data_length);
    if marker_bytes.len() != data_length {
        return false;
    }
    let marker_name = format!("APP{}", marker_code - M_APP0);
    let marker_key = ArrayKey::String(PhpString::from(marker_name.as_str()));
    if info_array.get_value(&marker_key).is_none() {
        info_array.set_value(marker_key, make_string_value(&marker_bytes));
    }
    true
}

fn is_sof_marker(marker_code: u32) -> bool {
    (M_SOF0..=M_SOF15).contains(&marker_code) && !matches!(marker_code, 0xC4 | 0xC8 | 0xCC)
}

/// php-src's `php_handle_jpeg()`.
fn handle_jpeg(
    native_context: &mut dyn NativeContext,
    image_stream: &mut ImageStream,
    mut info_array: Option<&mut PhpArray>,
) -> Option<GraphicInfo> {
    let mut graphic_info: Option<GraphicInfo> = None;
    let mut is_ff_read = true;
    let _ = M_PSEUDO;
    loop {
        let marker_code = find_next_marker(native_context, image_stream, is_ff_read);
        is_ff_read = false;
        if is_sof_marker(marker_code) {
            if graphic_info.is_none() {
                let block_length = read_big_u16(image_stream);
                let bit_count = image_stream.read_char() as u32;
                let image_height = read_big_u16(image_stream);
                let image_width = read_big_u16(image_stream);
                let channel_count = image_stream.read_char() as u32;
                graphic_info = Some(GraphicInfo {
                    image_width,
                    image_height,
                    bit_count,
                    channel_count,
                    ..GraphicInfo::default()
                });
                if info_array.is_none() || block_length < 8 {
                    return graphic_info;
                }
                if !image_stream.seek_relative(i64::from(block_length) - 8) {
                    return graphic_info;
                }
            } else if !skip_variable_block(image_stream) {
                return graphic_info;
            }
            continue;
        }
        match marker_code {
            M_APP0..=M_APP15 => {
                let keeps_going = match info_array.as_deref_mut() {
                    Some(info_array) => read_app_marker(image_stream, marker_code, info_array),
                    None => skip_variable_block(image_stream),
                };
                if !keeps_going {
                    return graphic_info;
                }
            }
            M_SOS | M_EOI => return graphic_info,
            _ => {
                if !skip_variable_block(image_stream) {
                    return graphic_info;
                }
            }
        }
    }
}

/// php-src's `php_handle_jpc()`.
fn handle_jpc(
    native_context: &mut dyn NativeContext,
    image_stream: &mut ImageStream,
) -> Option<GraphicInfo> {
    let first_marker = image_stream.read_char();
    if first_marker as u8 != 0x51 {
        native_context
            .report_warning("JPEG2000 codestream corrupt(Expected SIZ marker not found after SOC)");
        return None;
    }
    read_big_u16(image_stream);
    read_big_u16(image_stream);
    let image_width = read_big_u32_value(image_stream);
    let image_height = read_big_u32_value(image_stream);
    if !image_stream.seek_relative(24) {
        return None;
    }
    let channel_count = read_big_u16(image_stream);
    if (channel_count == 0 && image_stream.is_at_end()) || channel_count > 256 {
        return None;
    }
    let mut highest_depth: i32 = 0;
    for _ in 0..channel_count {
        let bit_depth = image_stream.read_char() + 1;
        if bit_depth > highest_depth {
            highest_depth = bit_depth;
        }
        image_stream.read_char();
        image_stream.read_char();
    }
    Some(GraphicInfo {
        image_width,
        image_height,
        bit_count: highest_depth as u32,
        channel_count,
        ..GraphicInfo::default()
    })
}

/// php-src's `php_handle_jp2()`.
fn handle_jp2(
    native_context: &mut dyn NativeContext,
    image_stream: &mut ImageStream,
) -> Option<GraphicInfo> {
    let mut graphic_info = None;
    loop {
        let box_length = read_big_u32_value(image_stream);
        let Some(box_type) = read_exact_array::<4>(image_stream) else {
            break;
        };
        if box_length == 1 {
            return None;
        }
        if &box_type == b"jp2c" {
            image_stream.seek_relative(3);
            graphic_info = handle_jpc(native_context, image_stream);
            break;
        }
        if (box_length as i32) <= 0 {
            break;
        }
        if !image_stream.seek_relative(i64::from(box_length) - 8) {
            break;
        }
    }
    if graphic_info.is_none() {
        native_context.report_warning("JP2 file has no codestreams at root level");
    }
    graphic_info
}

/// php-src's `php_ifd_get16u()`.
pub fn read_ifd_u16(value_bytes: &[u8], is_motorola: bool) -> u32 {
    if is_motorola {
        (u32::from(value_bytes[0]) << 8) | u32::from(value_bytes[1])
    } else {
        (u32::from(value_bytes[1]) << 8) | u32::from(value_bytes[0])
    }
}

/// php-src's `php_ifd_get32s()`.
pub fn read_ifd_i32(value_bytes: &[u8], is_motorola: bool) -> i32 {
    let byte_array = [
        value_bytes[0],
        value_bytes[1],
        value_bytes[2],
        value_bytes[3],
    ];
    if is_motorola {
        i32::from_be_bytes(byte_array)
    } else {
        i32::from_le_bytes(byte_array)
    }
}

/// php-src's `php_handle_tiff()` (the width and height of the first IFD).
fn handle_tiff(image_stream: &mut ImageStream, is_motorola: bool) -> Option<GraphicInfo> {
    let ifd_pointer = read_exact_array::<4>(image_stream)?;
    let ifd_address = read_ifd_i32(&ifd_pointer, is_motorola) as u32 as u64;
    // php-src's size_t arithmetic, seen as a signed offset.
    if !image_stream.seek_relative(ifd_address.wrapping_sub(8) as i64) {
        return None;
    }
    let count_bytes = read_exact_array::<2>(image_stream)?;
    let entry_count = read_ifd_u16(&count_bytes, is_motorola) as usize;
    let directory_size = 2 + 12 * entry_count + 4;
    let entry_bytes = image_stream.read_vector(directory_size - 2);
    if entry_bytes.len() != directory_size - 2 {
        return None;
    }
    let mut image_width: u64 = 0;
    let mut image_height: u64 = 0;
    for entry_index in 0..entry_count {
        let directory_entry = &entry_bytes[entry_index * 12..entry_index * 12 + 12];
        let entry_tag = read_ifd_u16(&directory_entry[0..2], is_motorola);
        let entry_type = read_ifd_u16(&directory_entry[2..4], is_motorola);
        // size_t values, as php-src keeps them.
        let entry_value: u64 = match entry_type {
            1 | 6 => u64::from(directory_entry[8]),
            3 => u64::from(read_ifd_u16(&directory_entry[8..10], is_motorola)),
            8 => read_ifd_u16(&directory_entry[8..10], is_motorola) as u16 as i16 as i64 as u64,
            4 => u64::from(read_ifd_i32(&directory_entry[8..12], is_motorola) as u32),
            9 => read_ifd_i32(&directory_entry[8..12], is_motorola) as i64 as u64,
            _ => continue,
        };
        match entry_tag {
            0x0100 | 0xA002 => image_width = entry_value,
            0x0101 | 0xA003 => image_height = entry_value,
            _ => {}
        }
    }
    if image_width != 0 && image_height != 0 {
        return Some(GraphicInfo {
            image_width: image_width as u32,
            image_height: image_height as u32,
            ..GraphicInfo::default()
        });
    }
    None
}

/// php-src's `php_handle_iff()`.
fn handle_iff(image_stream: &mut ImageStream) -> Option<GraphicInfo> {
    let header_bytes = read_exact_array::<8>(image_stream)?;
    if &header_bytes[4..8] != b"ILBM" && &header_bytes[4..8] != b"PBM " {
        return None;
    }
    loop {
        let chunk_header = read_exact_array::<8>(image_stream)?;
        let chunk_id = read_ifd_i32(&chunk_header[0..4], true);
        let mut chunk_size = read_ifd_i32(&chunk_header[4..8], true);
        if chunk_size < 0 {
            return None;
        }
        if chunk_size & 1 == 1 {
            if chunk_size == i32::MAX {
                return None;
            }
            chunk_size += 1;
        }
        if chunk_id == 0x424d4844 {
            if chunk_size < 9 {
                return None;
            }
            let header_bytes = read_exact_array::<9>(image_stream)?;
            let image_width = read_ifd_u16(&header_bytes[0..2], true) as u16 as i16;
            let image_height = read_ifd_u16(&header_bytes[2..4], true) as u16 as i16;
            let bit_count = i16::from(header_bytes[8]);
            if image_width > 0 && image_height > 0 && bit_count > 0 && bit_count < 33 {
                return Some(GraphicInfo {
                    image_width: image_width as u32,
                    image_height: image_height as u32,
                    bit_count: bit_count as u32,
                    ..GraphicInfo::default()
                });
            }
        } else if !image_stream.seek_relative(i64::from(chunk_size)) {
            return None;
        }
    }
}

/// php-src's `php_get_wbmp()`: the size of a WBMP image, or `None`.
fn read_wbmp_size(image_stream: &mut ImageStream) -> Option<(u32, u32)> {
    if !image_stream.rewind_stream() {
        return None;
    }
    if image_stream.read_char() != 0 {
        return None;
    }
    loop {
        let header_char = image_stream.read_char();
        if header_char < 0 {
            return None;
        }
        if header_char & 0x80 == 0 {
            break;
        }
    }
    let mut read_dimension = || -> Option<i32> {
        let mut dimension_value: i32 = 0;
        loop {
            let dimension_char = image_stream.read_char();
            if dimension_char < 0 {
                return None;
            }
            dimension_value = (dimension_value << 7) | (dimension_char & 0x7f);
            if dimension_value > 2048 {
                return None;
            }
            if dimension_char & 0x80 == 0 {
                return Some(dimension_value);
            }
        }
    };
    let image_width = read_dimension()?;
    let image_height = read_dimension()?;
    if image_height == 0 || image_width == 0 {
        return None;
    }
    Some((image_width as u32, image_height as u32))
}

/// glibc's `sscanf(line, "#define %s %d", name, &value)` for an XBM
/// line: the name and value when both convert.
fn scan_xbm_define(line_bytes: &[u8]) -> Option<(&[u8], i32)> {
    let rest_bytes = line_bytes.strip_prefix(b"#define")?;
    let is_space =
        |scan_byte: &u8| matches!(scan_byte, b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r');
    let name_start = rest_bytes
        .iter()
        .position(|scan_byte| !is_space(scan_byte))?;
    let name_bytes = &rest_bytes[name_start..];
    let name_length = name_bytes
        .iter()
        .position(is_space)
        .unwrap_or(name_bytes.len());
    let define_name = &name_bytes[..name_length];
    let value_bytes = &name_bytes[name_length..];
    let number_start = value_bytes
        .iter()
        .position(|scan_byte| !is_space(scan_byte))?;
    let number_bytes = &value_bytes[number_start..];
    let (is_negative, digit_bytes) = match number_bytes.first() {
        Some(b'-') => (true, &number_bytes[1..]),
        Some(b'+') => (false, &number_bytes[1..]),
        _ => (false, number_bytes),
    };
    let digit_count = digit_bytes
        .iter()
        .take_while(|digit_byte| digit_byte.is_ascii_digit())
        .count();
    if digit_count == 0 {
        return None;
    }
    // glibc reads a long (saturating) and stores its low 32 bits.
    let mut long_value: i64 = 0;
    let mut is_overflow = false;
    for digit_byte in &digit_bytes[..digit_count] {
        match long_value
            .checked_mul(10)
            .and_then(|scaled_value| scaled_value.checked_add(i64::from(digit_byte - b'0')))
        {
            Some(next_value) => long_value = next_value,
            None => is_overflow = true,
        }
    }
    let long_value = match (is_overflow, is_negative) {
        (true, false) => i64::MAX,
        (true, true) => i64::MIN,
        (false, false) => long_value,
        (false, true) => long_value.wrapping_neg(),
    };
    Some((define_name, long_value as i32))
}

/// php-src's `php_get_xbm()`.
fn read_xbm_size(image_stream: &mut ImageStream) -> Option<(u32, u32)> {
    if !image_stream.rewind_stream() {
        return None;
    }
    let mut image_width: u32 = 0;
    let mut image_height: u32 = 0;
    while let Some(line_bytes) = image_stream.read_line() {
        let Some((define_name, define_value)) = scan_xbm_define(line_bytes) else {
            continue;
        };
        let type_name = match define_name.iter().rposition(|name_byte| *name_byte == b'_') {
            Some(underscore_index) => &define_name[underscore_index + 1..],
            None => define_name,
        };
        if type_name == b"width" {
            image_width = define_value as u32;
            if image_height != 0 {
                break;
            }
        }
        if type_name == b"height" {
            image_height = define_value as u32;
            if image_width != 0 {
                break;
            }
        }
    }
    (image_width != 0 && image_height != 0).then_some((image_width, image_height))
}

fn handle_ico(image_stream: &mut ImageStream) -> Option<GraphicInfo> {
    let count_bytes = read_exact_array::<2>(image_stream)?;
    let mut icon_count = i32::from(u16::from_le_bytes(count_bytes));
    if !(1..=255).contains(&icon_count) {
        return None;
    }
    let mut graphic_info = GraphicInfo::default();
    while icon_count > 0 {
        let Some(entry_bytes) = read_exact_array::<16>(image_stream) else {
            break;
        };
        let entry_bits = u32::from(u16::from_le_bytes([entry_bytes[6], entry_bytes[7]]));
        if entry_bits >= graphic_info.bit_count {
            graphic_info.image_width = u32::from(entry_bytes[0]);
            graphic_info.image_height = u32::from(entry_bytes[1]);
            graphic_info.bit_count = entry_bits;
        }
        icon_count -= 1;
    }
    if graphic_info.image_width == 0 {
        graphic_info.image_width = 256;
    }
    if graphic_info.image_height == 0 {
        graphic_info.image_height = 256;
    }
    Some(graphic_info)
}

fn handle_webp(image_stream: &mut ImageStream) -> Option<GraphicInfo> {
    let chunk_bytes = read_exact_array::<18>(image_stream)?;
    if &chunk_bytes[..3] != b"VP8" {
        return None;
    }
    let chunk_byte = |byte_index: usize| u32::from(chunk_bytes[byte_index]);
    let (image_width, image_height) = match chunk_bytes[3] {
        b' ' => (
            chunk_byte(14) + ((chunk_byte(15) & 0x3F) << 8),
            chunk_byte(16) + ((chunk_byte(17) & 0x3F) << 8),
        ),
        b'L' => (
            chunk_byte(9) + ((chunk_byte(10) & 0x3F) << 8) + 1,
            (chunk_byte(10) >> 6) + (chunk_byte(11) << 2) + ((chunk_byte(12) & 0xF) << 10) + 1,
        ),
        b'X' => (
            chunk_byte(12) + (chunk_byte(13) << 8) + (chunk_byte(14) << 16) + 1,
            chunk_byte(15) + (chunk_byte(16) << 8) + (chunk_byte(17) << 16) + 1,
        ),
        _ => return None,
    };
    Some(GraphicInfo {
        image_width,
        image_height,
        bit_count: 8,
        ..GraphicInfo::default()
    })
}

fn handle_avif(image_stream: &mut ImageStream) -> Option<GraphicInfo> {
    let avif_features = crate::avif_info::read_avif_features(image_stream)?;
    Some(GraphicInfo {
        image_width: avif_features.image_width,
        image_height: avif_features.image_height,
        bit_count: avif_features.bit_depth,
        channel_count: avif_features.channel_count,
        ..GraphicInfo::default()
    })
}

/// php-src's `php_image_type_to_mime_type()`.
pub fn find_image_mime_type(image_type: i64) -> &'static str {
    match image_type {
        IMAGE_FILETYPE_GIF => "image/gif",
        IMAGE_FILETYPE_JPEG => "image/jpeg",
        IMAGE_FILETYPE_PNG => "image/png",
        IMAGE_FILETYPE_SWF | IMAGE_FILETYPE_SWC => "application/x-shockwave-flash",
        IMAGE_FILETYPE_PSD => "image/psd",
        IMAGE_FILETYPE_BMP => "image/bmp",
        IMAGE_FILETYPE_TIFF_II | IMAGE_FILETYPE_TIFF_MM => "image/tiff",
        IMAGE_FILETYPE_IFF => "image/iff",
        IMAGE_FILETYPE_WBMP => "image/vnd.wap.wbmp",
        IMAGE_FILETYPE_JPC => "application/octet-stream",
        IMAGE_FILETYPE_JP2 => "image/jp2",
        IMAGE_FILETYPE_XBM => "image/xbm",
        IMAGE_FILETYPE_ICO => "image/vnd.microsoft.icon",
        IMAGE_FILETYPE_WEBP => "image/webp",
        IMAGE_FILETYPE_AVIF => "image/avif",
        IMAGE_FILETYPE_HEIF => "image/heif",
        #[cfg(feature = "svg-image")]
        IMAGE_FILETYPE_SVG => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

/// php-src's `php_getimagetype()`: the `IMAGETYPE_*` of the stream's
/// first bytes (the notices name `input_label`). `filetype_bytes`, when
/// given, gets the first bytes read (exif uses them).
pub fn find_image_type(
    native_context: &mut dyn NativeContext,
    image_stream: &mut ImageStream,
    input_label: &[u8],
) -> i64 {
    let report_read_error = |native_context: &mut dyn NativeContext| {
        let label_end = input_label
            .iter()
            .position(|label_byte| *label_byte == 0)
            .unwrap_or(input_label.len());
        native_context.report_notice(&format!(
            "Error reading from {}!",
            String::from_utf8_lossy(&input_label[..label_end])
        ));
    };
    let mut filetype_bytes = [0u8; 12];
    if image_stream.read_into(&mut filetype_bytes[..3]) != 3 {
        report_read_error(native_context);
        return IMAGE_FILETYPE_UNKNOWN;
    }
    let first_three = &filetype_bytes[..3];
    if first_three == b"GIF" {
        return IMAGE_FILETYPE_GIF;
    } else if first_three == b"\xff\xd8\xff" {
        return IMAGE_FILETYPE_JPEG;
    } else if first_three == b"\x89PN" {
        if image_stream.read_into(&mut filetype_bytes[3..8]) != 5 {
            report_read_error(native_context);
            return IMAGE_FILETYPE_UNKNOWN;
        }
        if &filetype_bytes[..8] == b"\x89PNG\r\n\x1a\n" {
            return IMAGE_FILETYPE_PNG;
        }
        native_context.report_warning("PNG file corrupted by ASCII conversion");
        return IMAGE_FILETYPE_UNKNOWN;
    } else if first_three == b"FWS" {
        return IMAGE_FILETYPE_SWF;
    } else if first_three == b"CWS" {
        return IMAGE_FILETYPE_SWC;
    } else if first_three == b"8BP" {
        return IMAGE_FILETYPE_PSD;
    } else if &first_three[..2] == b"BM" {
        return IMAGE_FILETYPE_BMP;
    } else if first_three == b"\xff\x4f\xff" {
        return IMAGE_FILETYPE_JPC;
    } else if first_three == b"RIF" {
        if image_stream.read_into(&mut filetype_bytes[3..12]) != 9 {
            report_read_error(native_context);
            return IMAGE_FILETYPE_UNKNOWN;
        }
        if &filetype_bytes[8..12] == b"WEBP" {
            return IMAGE_FILETYPE_WEBP;
        }
        return IMAGE_FILETYPE_UNKNOWN;
    }
    if image_stream.read_into(&mut filetype_bytes[3..4]) != 1 {
        report_read_error(native_context);
        return IMAGE_FILETYPE_UNKNOWN;
    }
    match &filetype_bytes[..4] {
        b"II\x2a\x00" => return IMAGE_FILETYPE_TIFF_II,
        b"MM\x00\x2a" => return IMAGE_FILETYPE_TIFF_MM,
        b"FORM" => return IMAGE_FILETYPE_IFF,
        b"\x00\x00\x01\x00" => return IMAGE_FILETYPE_ICO,
        _ => {}
    }
    let has_twelve_bytes = image_stream.read_into(&mut filetype_bytes[4..12]) == 8;
    if has_twelve_bytes && &filetype_bytes == b"\x00\x00\x00\x0cjP  \r\n\x87\n" {
        return IMAGE_FILETYPE_JP2;
    }
    if image_stream.rewind_stream() && crate::avif_info::is_avif_image(image_stream) {
        return IMAGE_FILETYPE_AVIF;
    }
    if has_twelve_bytes
        && &filetype_bytes[4..8] == b"ftyp"
        && matches!(&filetype_bytes[8..12], b"mif1" | b"heic" | b"heix")
    {
        return IMAGE_FILETYPE_HEIF;
    }
    if read_wbmp_size(image_stream).is_some() {
        return IMAGE_FILETYPE_WBMP;
    }
    if !has_twelve_bytes {
        report_read_error(native_context);
        return IMAGE_FILETYPE_UNKNOWN;
    }
    if read_xbm_size(image_stream).is_some() {
        return IMAGE_FILETYPE_XBM;
    }
    #[cfg(feature = "svg-image")]
    if read_svg_size(image_stream).is_some() {
        return IMAGE_FILETYPE_SVG;
    }
    IMAGE_FILETYPE_UNKNOWN
}

/// php-src's `php_libxml_parse_dimension()`: the position of the unit
/// in `[0-9]+[a-zA-Z]*`, or `None`.
#[cfg(feature = "svg-image")]
fn find_dimension_unit(dimension_text: &[u8]) -> Option<usize> {
    if !dimension_text.first()?.is_ascii_digit() {
        return None;
    }
    let digit_count = dimension_text
        .iter()
        .take_while(|dimension_byte| dimension_byte.is_ascii_digit())
        .count();
    dimension_text[digit_count..]
        .iter()
        .all(u8::is_ascii_alphabetic)
        .then_some(digit_count)
}

/// php-src's `php_libxml_svg_image_handle()`: an SVG root element with
/// a width and height.
#[cfg(feature = "svg-image")]
fn read_svg_size(image_stream: &mut ImageStream) -> Option<GraphicInfo> {
    use nphp_libxml2_sys as libxml2_sys;
    if !image_stream.rewind_stream() || image_stream.read_char() != i32::from(b'<') {
        return None;
    }
    if !image_stream.rewind_stream() {
        return None;
    }
    let document_bytes = image_stream.read_vector(usize::MAX);
    let byte_count = i32::try_from(document_bytes.len()).ok()?;
    // SAFETY: the reader parses the buffer, which outlives it; every
    // string it returns is copied or freed before the reader is.
    unsafe {
        let text_reader = libxml2_sys::xmlReaderForMemory(
            document_bytes.as_ptr().cast(),
            byte_count,
            std::ptr::null(),
            std::ptr::null(),
            libxml2_sys::XML_PARSE_NOWARNING
                | libxml2_sys::XML_PARSE_NOERROR
                | libxml2_sys::XML_PARSE_NONET,
        );
        if text_reader.is_null() {
            return None;
        }
        let mut graphic_info = None;
        while libxml2_sys::xmlTextReaderRead(text_reader) == 1 {
            if libxml2_sys::xmlTextReaderNodeType(text_reader) != 1 {
                continue;
            }
            let local_name =
                libxml2_sys::read_xml_bytes(libxml2_sys::xmlTextReaderConstLocalName(text_reader));
            if !local_name.eq_ignore_ascii_case(b"svg") {
                break;
            }
            let width_text = libxml2_sys::take_xml_string(libxml2_sys::xmlTextReaderGetAttribute(
                text_reader,
                c"width".as_ptr().cast(),
            ));
            let height_text = libxml2_sys::take_xml_string(libxml2_sys::xmlTextReaderGetAttribute(
                text_reader,
                c"height".as_ptr().cast(),
            ));
            let (Some(width_text), Some(height_text)) = (width_text, height_text) else {
                break;
            };
            let (Some(width_unit_index), Some(height_unit_index)) = (
                find_dimension_unit(&width_text),
                find_dimension_unit(&height_text),
            ) else {
                break;
            };
            let parse_number = |digit_bytes: &[u8]| -> u32 {
                // ZEND_STRTOL, saturating, then kept in an unsigned int.
                let mut long_value: i64 = 0;
                for digit_byte in digit_bytes {
                    long_value = long_value
                        .saturating_mul(10)
                        .saturating_add(i64::from(digit_byte - b'0'));
                }
                long_value as u32
            };
            let unit_of = |dimension_text: &[u8], unit_index: usize| {
                (unit_index < dimension_text.len()).then(|| dimension_text[unit_index..].to_vec())
            };
            graphic_info = Some(GraphicInfo {
                image_width: parse_number(&width_text[..width_unit_index]),
                image_height: parse_number(&height_text[..height_unit_index]),
                width_unit: unit_of(&width_text, width_unit_index),
                height_unit: unit_of(&height_text, height_unit_index),
                ..GraphicInfo::default()
            });
            break;
        }
        libxml2_sys::xmlFreeTextReader(text_reader);
        graphic_info
    }
}

/// php-src's `php_getimagesize_from_stream()`: the result array, or
/// false.
fn measure_image_stream(
    native_context: &mut dyn NativeContext,
    image_stream: &mut ImageStream,
    input_label: &[u8],
    info_array: Option<&mut PhpArray>,
) -> PhpValue {
    let image_type = find_image_type(native_context, image_stream, input_label);
    let graphic_info = match image_type {
        IMAGE_FILETYPE_GIF => handle_gif(image_stream),
        IMAGE_FILETYPE_JPEG => handle_jpeg(native_context, image_stream, info_array),
        IMAGE_FILETYPE_PNG => handle_png(image_stream),
        IMAGE_FILETYPE_SWF => handle_swf(image_stream),
        IMAGE_FILETYPE_SWC => handle_swc(image_stream),
        IMAGE_FILETYPE_PSD => handle_psd(image_stream),
        IMAGE_FILETYPE_BMP => handle_bmp(image_stream),
        IMAGE_FILETYPE_TIFF_II => handle_tiff(image_stream, false),
        IMAGE_FILETYPE_TIFF_MM => handle_tiff(image_stream, true),
        IMAGE_FILETYPE_JPC => handle_jpc(native_context, image_stream),
        IMAGE_FILETYPE_JP2 => handle_jp2(native_context, image_stream),
        IMAGE_FILETYPE_IFF => handle_iff(image_stream),
        IMAGE_FILETYPE_WBMP => {
            read_wbmp_size(image_stream).map(|(image_width, image_height)| GraphicInfo {
                image_width,
                image_height,
                ..GraphicInfo::default()
            })
        }
        IMAGE_FILETYPE_XBM => {
            read_xbm_size(image_stream).map(|(image_width, image_height)| GraphicInfo {
                image_width,
                image_height,
                ..GraphicInfo::default()
            })
        }
        IMAGE_FILETYPE_ICO => handle_ico(image_stream),
        IMAGE_FILETYPE_WEBP => handle_webp(image_stream),
        IMAGE_FILETYPE_AVIF => handle_avif(image_stream),
        IMAGE_FILETYPE_HEIF => {
            if image_stream.rewind_stream() {
                handle_avif(image_stream)
            } else {
                None
            }
        }
        #[cfg(feature = "svg-image")]
        IMAGE_FILETYPE_SVG => read_svg_size(image_stream),
        _ => None,
    };
    let Some(graphic_info) = graphic_info else {
        return PhpValue::Bool(false);
    };
    let mut size_array = PhpArray::create_empty();
    size_array.set_value(
        ArrayKey::Int(0),
        PhpValue::Int(i64::from(graphic_info.image_width)),
    );
    size_array.set_value(
        ArrayKey::Int(1),
        PhpValue::Int(i64::from(graphic_info.image_height)),
    );
    size_array.set_value(ArrayKey::Int(2), PhpValue::Int(image_type));
    let is_pixel_unit = |unit_text: &Option<Vec<u8>>| {
        unit_text
            .as_deref()
            .is_none_or(|unit_bytes| unit_bytes == b"px")
    };
    if is_pixel_unit(&graphic_info.width_unit) && is_pixel_unit(&graphic_info.height_unit) {
        // `%d` of the unsigned fields.
        size_array.set_value(
            ArrayKey::Int(3),
            PhpValue::from(
                format!(
                    "width=\"{}\" height=\"{}\"",
                    graphic_info.image_width as i32, graphic_info.image_height as i32
                )
                .as_str(),
            ),
        );
    }
    let mut set_named_value = |field_name: &str, field_value: PhpValue| {
        size_array.set_value(ArrayKey::String(PhpString::from(field_name)), field_value);
    };
    if graphic_info.bit_count != 0 {
        set_named_value("bits", PhpValue::Int(i64::from(graphic_info.bit_count)));
    }
    if graphic_info.channel_count != 0 {
        set_named_value(
            "channels",
            PhpValue::Int(i64::from(graphic_info.channel_count)),
        );
    }
    set_named_value("mime", PhpValue::from(find_image_mime_type(image_type)));
    let unit_value = |unit_text: &Option<Vec<u8>>| match unit_text {
        Some(unit_bytes) => make_string_value(unit_bytes),
        None => PhpValue::from("px"),
    };
    set_named_value("width_unit", unit_value(&graphic_info.width_unit));
    set_named_value("height_unit", unit_value(&graphic_info.height_unit));
    PhpValue::Array(size_array)
}

/// The shared end of both functions: measures the bytes and fills
/// `$image_info`.
fn finish_measure(
    native_context: &mut dyn NativeContext,
    image_bytes: &[u8],
    is_memory_stream: bool,
    input_label: &[u8],
) -> NativeResult {
    let wants_info = native_context.get_argument_count() >= 2;
    let mut info_array = PhpArray::create_empty();
    let mut image_stream = ImageStream::create_stream(image_bytes, is_memory_stream);
    let size_value = measure_image_stream(
        native_context,
        &mut image_stream,
        input_label,
        wants_info.then_some(&mut info_array),
    );
    if wants_info {
        native_context.write_reference_argument(1, PhpValue::Array(info_array));
    }
    Ok(size_value)
}

/// Reads a whole file or stream, as `getimagesize()` opens it: `None`
/// after the open warning.
pub fn read_image_source(
    native_context: &mut dyn NativeContext,
    path_text: &PhpString,
) -> Result<Option<(Vec<u8>, bool)>, NativeError> {
    // php-src reads the image through a stream: a URL (`https://`) or
    // any other wrapper's path opens as one (copied into a temporary
    // stream when it can't seek).
    if nphp_ext_api::php_stream::needs_stream_open(native_context, path_text.get_byte_slice()) {
        let open_flag = nphp_ext_api::php_stream::StreamOpenFlag {
            report_errors: true,
            ..Default::default()
        };
        let Some(resource_handle) = nphp_ext_api::php_stream::open_stream(
            native_context,
            path_text.get_byte_slice(),
            b"rb",
            open_flag,
            None,
        )?
        else {
            return Ok(None);
        };
        let image_bytes =
            match nphp_ext_api::php_stream::PhpStream::find_resource_stream(&resource_handle) {
                Some(php_stream) => php_stream.read_remaining(native_context, None),
                None => Vec::new(),
            };
        nphp_ext_api::php_stream::close_stream_resource(native_context, &resource_handle);
        return Ok(Some((image_bytes, true)));
    }
    use std::os::unix::ffi::OsStrExt;
    match native_context
        .get_file_access()
        .read_file_bytes(std::path::Path::new(std::ffi::OsStr::from_bytes(
            path_text.get_byte_slice(),
        ))) {
        Ok(image_bytes) => Ok(Some((image_bytes, false))),
        Err(io_error) => {
            let function_name = native_context.get_function_name();
            native_context.report_diagnostic(
                nphp_ext_api::DiagnosticLevel::Warning,
                format!(
                    "{function_name}({}): Failed to open stream: {}",
                    path_text.convert_to_lossy_text(),
                    crate::file_function::describe_io_error(&io_error)
                ),
            );
            Ok(None)
        }
    }
}

/// `getimagesize(string $filename, &$image_info = null): array|false`
pub fn run_getimagesize(native_context: &mut dyn NativeContext) -> NativeResult {
    let path_text = native_context.read_string_argument(0);
    if path_text.get_byte_slice().contains(&0) {
        return Err(NativeError::create_value_error(
            "getimagesize(): Argument #1 ($filename) must not contain any null bytes",
        ));
    }
    if native_context.get_argument_count() >= 2 {
        native_context.write_reference_argument(1, PhpValue::Array(PhpArray::create_empty()));
    }
    if path_text.is_empty() {
        return Err(NativeError::create_value_error("Path must not be empty"));
    }
    let Some((image_bytes, is_memory_stream)) = read_image_source(native_context, &path_text)?
    else {
        return Ok(PhpValue::Bool(false));
    };
    finish_measure(
        native_context,
        &image_bytes,
        is_memory_stream,
        path_text.get_byte_slice(),
    )
}

/// `getimagesizefromstring(string $string, &$image_info = null): array|false`
pub fn run_getimagesizefromstring(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_text = native_context.read_string_argument(0);
    finish_measure(
        native_context,
        image_text.get_byte_slice(),
        true,
        image_text.get_byte_slice(),
    )
}

/// `image_type_to_mime_type(int $image_type): string`
pub fn run_image_type_to_mime_type(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_type = native_context.read_int_argument(0);
    Ok(PhpValue::from(find_image_mime_type(image_type)))
}

/// `image_type_to_extension(int $image_type, bool $include_dot = true): string|false`
pub fn run_image_type_to_extension(native_context: &mut dyn NativeContext) -> NativeResult {
    let image_type = native_context.read_int_argument(0);
    let include_dot = native_context.read_bool_argument(1);
    let extension_text = match image_type {
        IMAGE_FILETYPE_GIF => ".gif",
        IMAGE_FILETYPE_JPEG => ".jpeg",
        IMAGE_FILETYPE_PNG => ".png",
        IMAGE_FILETYPE_SWF | IMAGE_FILETYPE_SWC => ".swf",
        IMAGE_FILETYPE_PSD => ".psd",
        IMAGE_FILETYPE_BMP | IMAGE_FILETYPE_WBMP => ".bmp",
        IMAGE_FILETYPE_TIFF_II | IMAGE_FILETYPE_TIFF_MM => ".tiff",
        IMAGE_FILETYPE_IFF => ".iff",
        IMAGE_FILETYPE_JPC => ".jpc",
        IMAGE_FILETYPE_JP2 => ".jp2",
        IMAGE_FILETYPE_JPX => ".jpx",
        IMAGE_FILETYPE_JB2 => ".jb2",
        IMAGE_FILETYPE_XBM => ".xbm",
        IMAGE_FILETYPE_ICO => ".ico",
        IMAGE_FILETYPE_WEBP => ".webp",
        IMAGE_FILETYPE_AVIF => ".avif",
        IMAGE_FILETYPE_HEIF => ".heif",
        #[cfg(feature = "svg-image")]
        IMAGE_FILETYPE_SVG => ".svg",
        _ => return Ok(PhpValue::Bool(false)),
    };
    Ok(PhpValue::from(if include_dot {
        extension_text
    } else {
        &extension_text[1..]
    }))
}
