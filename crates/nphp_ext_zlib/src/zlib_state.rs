//! A safe owner of one zlib `z_stream`: opened with `deflateInit2()` or
//! `inflateInit2()`, ended (`deflateEnd()` / `inflateEnd()`) when dropped.
//!
//! zlib keeps a pointer to the `z_stream` in its state, so the stream
//! lives in a `Box` and never moves. Input and output are given per call
//! as slices; zlib keeps no pointer into them between calls.

use std::ffi::{c_int, c_uint};

use nphp_zlib_sys as zlib;

/// What one `deflate()` or `inflate()` call did.
#[derive(Debug, Clone, Copy)]
pub(crate) struct StepOutcome {
    pub(crate) step_status: c_int,
    pub(crate) read_count: usize,
    pub(crate) written_count: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StreamDirection {
    Deflate,
    Inflate,
}

pub(crate) struct ZlibStream {
    stream_box: Box<zlib::z_stream>,
    stream_direction: StreamDirection,
    /// Initialized and not ended yet.
    is_active: bool,
}

impl ZlibStream {
    /// `deflateInit2()`: `Err` with zlib's status when it fails.
    pub(crate) fn open_deflate(
        compression_level: c_int,
        window_bits: c_int,
        memory_level: c_int,
        compression_strategy: c_int,
    ) -> Result<ZlibStream, c_int> {
        let mut stream_box = Box::new(zlib::z_stream::create_zeroed());
        // SAFETY: the stream is zeroed and boxed, so it never moves.
        let init_status = unsafe {
            zlib::deflateInit2(
                &mut *stream_box,
                compression_level,
                zlib::Z_DEFLATED,
                window_bits,
                memory_level,
                compression_strategy,
            )
        };
        if init_status != zlib::Z_OK {
            return Err(init_status);
        }
        Ok(ZlibStream {
            stream_box,
            stream_direction: StreamDirection::Deflate,
            is_active: true,
        })
    }

    /// `inflateInit2()`: `Err` with zlib's status when it fails.
    pub(crate) fn open_inflate(window_bits: c_int) -> Result<ZlibStream, c_int> {
        let mut stream_box = Box::new(zlib::z_stream::create_zeroed());
        // SAFETY: the stream is zeroed and boxed, so it never moves.
        let init_status = unsafe { zlib::inflateInit2(&mut *stream_box, window_bits) };
        if init_status != zlib::Z_OK {
            return Err(init_status);
        }
        Ok(ZlibStream {
            stream_box,
            stream_direction: StreamDirection::Inflate,
            is_active: true,
        })
    }

    /// One `deflate()` or `inflate()` call over `input_bytes` into
    /// `output_bytes` (at most 4 GB of each, as zlib's `uInt` counts).
    /// An ended stream gives `Z_STREAM_ERROR`, as zlib does.
    pub(crate) fn run_step(
        &mut self,
        input_bytes: &[u8],
        output_bytes: &mut [u8],
        flush_mode: c_int,
    ) -> StepOutcome {
        if !self.is_active {
            return StepOutcome {
                step_status: zlib::Z_STREAM_ERROR,
                read_count: 0,
                written_count: 0,
            };
        }
        let input_count = input_bytes.len().min(c_uint::MAX as usize) as c_uint;
        let output_count = output_bytes.len().min(c_uint::MAX as usize) as c_uint;
        let stream_ref = &mut *self.stream_box;
        stream_ref.next_in = input_bytes.as_ptr();
        stream_ref.avail_in = input_count;
        stream_ref.next_out = output_bytes.as_mut_ptr();
        stream_ref.avail_out = output_count;
        // SAFETY: the stream is initialized; zlib reads at most `avail_in`
        // bytes from `next_in` and writes at most `avail_out` at `next_out`,
        // both within the slices, which outlive the call.
        let step_status = unsafe {
            match self.stream_direction {
                StreamDirection::Deflate => zlib::deflate(stream_ref, flush_mode),
                StreamDirection::Inflate => zlib::inflate(stream_ref, flush_mode),
            }
        };
        let read_count = (input_count - stream_ref.avail_in) as usize;
        let written_count = (output_count - stream_ref.avail_out) as usize;
        // zlib keeps no pointer into the slices.
        stream_ref.next_in = std::ptr::null();
        stream_ref.avail_in = 0;
        stream_ref.next_out = std::ptr::null_mut();
        stream_ref.avail_out = 0;
        StepOutcome {
            step_status,
            read_count,
            written_count,
        }
    }

    /// `deflateSetDictionary()` / `inflateSetDictionary()`.
    pub(crate) fn set_dictionary(&mut self, dictionary_bytes: &[u8]) -> c_int {
        if !self.is_active {
            return zlib::Z_STREAM_ERROR;
        }
        let dictionary_length = dictionary_bytes.len().min(c_uint::MAX as usize) as c_uint;
        // SAFETY: the stream is initialized; zlib reads the dictionary
        // within its length during the call only.
        unsafe {
            match self.stream_direction {
                StreamDirection::Deflate => zlib::deflateSetDictionary(
                    &mut *self.stream_box,
                    dictionary_bytes.as_ptr(),
                    dictionary_length,
                ),
                StreamDirection::Inflate => zlib::inflateSetDictionary(
                    &mut *self.stream_box,
                    dictionary_bytes.as_ptr(),
                    dictionary_length,
                ),
            }
        }
    }

    /// `deflateReset()` / `inflateReset()`.
    pub(crate) fn reset_stream(&mut self) {
        if !self.is_active {
            return;
        }
        // SAFETY: the stream is initialized.
        unsafe {
            match self.stream_direction {
                StreamDirection::Deflate => zlib::deflateReset(&mut *self.stream_box),
                StreamDirection::Inflate => zlib::inflateReset(&mut *self.stream_box),
            };
        }
    }

    /// `deflateEnd()` / `inflateEnd()`; later steps fail.
    pub(crate) fn end_stream(&mut self) {
        if !self.is_active {
            return;
        }
        self.is_active = false;
        // SAFETY: the stream is initialized and ended only here.
        unsafe {
            match self.stream_direction {
                StreamDirection::Deflate => zlib::deflateEnd(&mut *self.stream_box),
                StreamDirection::Inflate => zlib::inflateEnd(&mut *self.stream_box),
            };
        }
    }

    // `uLong` is 32 bits on some systems.
    #[allow(clippy::unnecessary_cast)]
    pub(crate) fn get_total_in(&self) -> u64 {
        self.stream_box.total_in as u64
    }

    // `uLong` is 32 bits on some systems.
    #[allow(clippy::unnecessary_cast)]
    pub(crate) fn get_total_out(&self) -> u64 {
        self.stream_box.total_out as u64
    }
}

impl Drop for ZlibStream {
    fn drop(&mut self) {
        self.end_stream();
    }
}
