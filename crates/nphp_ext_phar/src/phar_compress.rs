//! What php-src's phar does through the `zlib.inflate` and `zlib.deflate`
//! stream filters and `crc32()`, on the bundled zlib.

use std::ffi::{c_int, c_uint};

use nphp_zlib_sys as zlib;

/// Raw deflate data, as the `zlib.*` filters use by default (a phar's or
/// zip's compressed entry).
pub(crate) const RAW_WINDOW: c_int = -15;
/// A gzip or zlib header, found automatically (a gzipped archive).
pub(crate) const GZIP_WINDOW: c_int = 15 + 32;
/// A gzip header written (`Phar::compress(Phar::GZ)`).
pub(crate) const GZIP_WRITE_WINDOW: c_int = 15 + 16;

/// Inflates the whole input; `None` when it is broken or ends early.
pub(crate) fn inflate_bytes(input_bytes: &[u8], window_bits: c_int) -> Option<Vec<u8>> {
    let mut z_stream = zlib::z_stream::create_zeroed();
    // SAFETY: a zeroed stream.
    if unsafe { zlib::inflateInit2(&mut z_stream, window_bits) } != zlib::Z_OK {
        return None;
    }
    let mut output_bytes: Vec<u8> = Vec::with_capacity(input_bytes.len().saturating_mul(2).max(64));
    let mut input_offset = 0;
    let inflate_result = loop {
        let input_chunk = &input_bytes[input_offset..];
        let chunk_length = input_chunk.len().min(c_uint::MAX as usize);
        z_stream.next_in = input_chunk.as_ptr();
        z_stream.avail_in = chunk_length as c_uint;
        if output_bytes.capacity() - output_bytes.len() < 4096 {
            output_bytes.reserve(output_bytes.capacity().max(4096));
        }
        let spare_length = (output_bytes.capacity() - output_bytes.len()).min(c_uint::MAX as usize);
        // SAFETY: the spare capacity is writable for `spare_length` bytes.
        z_stream.next_out = unsafe { output_bytes.as_mut_ptr().add(output_bytes.len()) };
        z_stream.avail_out = spare_length as c_uint;
        // SAFETY: an initialized stream over live buffers.
        let status_code = unsafe { zlib::inflate(&mut z_stream, zlib::Z_NO_FLUSH) };
        let produced_length = spare_length - z_stream.avail_out as usize;
        // SAFETY: zlib wrote `produced_length` bytes.
        unsafe { output_bytes.set_len(output_bytes.len() + produced_length) };
        input_offset += chunk_length - z_stream.avail_in as usize;
        match status_code {
            zlib::Z_STREAM_END => break true,
            zlib::Z_OK => {}
            zlib::Z_BUF_ERROR if z_stream.avail_out == 0 => {}
            _ => break false,
        }
        if produced_length == 0 && input_offset >= input_bytes.len() && z_stream.avail_out > 0 {
            break false;
        }
    };
    // SAFETY: the stream was initialized.
    unsafe { zlib::inflateEnd(&mut z_stream) };
    inflate_result.then_some(output_bytes)
}

/// Deflates the whole input at zlib's default level.
pub(crate) fn deflate_bytes(input_bytes: &[u8], window_bits: c_int) -> Option<Vec<u8>> {
    let mut z_stream = zlib::z_stream::create_zeroed();
    // SAFETY: a zeroed stream.
    let init_code = unsafe {
        zlib::deflateInit2(
            &mut z_stream,
            zlib::Z_DEFAULT_COMPRESSION,
            zlib::Z_DEFLATED,
            window_bits,
            8,
            zlib::Z_DEFAULT_STRATEGY,
        )
    };
    if init_code != zlib::Z_OK {
        return None;
    }
    let mut output_bytes: Vec<u8> = Vec::with_capacity(input_bytes.len() / 2 + 64);
    let mut input_offset = 0;
    let deflate_result = loop {
        let input_chunk = &input_bytes[input_offset..];
        let chunk_length = input_chunk.len().min(c_uint::MAX as usize);
        z_stream.next_in = input_chunk.as_ptr();
        z_stream.avail_in = chunk_length as c_uint;
        if output_bytes.capacity() - output_bytes.len() < 4096 {
            output_bytes.reserve(output_bytes.capacity().max(4096));
        }
        let spare_length = (output_bytes.capacity() - output_bytes.len()).min(c_uint::MAX as usize);
        // SAFETY: the spare capacity is writable for `spare_length` bytes.
        z_stream.next_out = unsafe { output_bytes.as_mut_ptr().add(output_bytes.len()) };
        z_stream.avail_out = spare_length as c_uint;
        let is_last = chunk_length == input_chunk.len();
        let flush_mode = if is_last {
            zlib::Z_FINISH
        } else {
            zlib::Z_NO_FLUSH
        };
        // SAFETY: an initialized stream over live buffers.
        let status_code = unsafe { zlib::deflate(&mut z_stream, flush_mode) };
        let produced_length = spare_length - z_stream.avail_out as usize;
        // SAFETY: zlib wrote `produced_length` bytes.
        unsafe { output_bytes.set_len(output_bytes.len() + produced_length) };
        input_offset += chunk_length - z_stream.avail_in as usize;
        match status_code {
            zlib::Z_STREAM_END => break true,
            zlib::Z_OK | zlib::Z_BUF_ERROR => {}
            _ => break false,
        }
    };
    // SAFETY: the stream was initialized.
    unsafe { zlib::deflateEnd(&mut z_stream) };
    deflate_result.then_some(output_bytes)
}

/// The CRC32 of the bytes (php-src's `php_crc32_bulk_*()`).
pub(crate) fn compute_crc32(input_bytes: &[u8]) -> u32 {
    let mut crc_value: std::ffi::c_ulong = 0;
    for input_chunk in input_bytes.chunks(1 << 30) {
        // SAFETY: the chunk is readable for its length.
        crc_value =
            unsafe { zlib::crc32(crc_value, input_chunk.as_ptr(), input_chunk.len() as c_uint) };
    }
    crc_value as u32
}
