//! The `zlib.deflate` and `zlib.inflate` stream filters, ported from
//! php-src's `ext/zlib/zlib_filter.c`: raw deflate by default, with the
//! `window`, `memory` and `level` parameters (or a level alone).

use std::ffi::c_int;
use std::rc::Rc;

use nphp_ext_api::php_stream::{
    BucketBrigade, FILTER_FATAL_ERROR, FILTER_FEED_ME, FILTER_FLAG_FLUSH_CLOSE,
    FILTER_FLAG_FLUSH_INC, FILTER_PASS_ON, FilterBucket, NativeFilter, NativeFilterEntry,
};
use nphp_ext_api::{ArrayKey, NativeContext, NativeContextShortcut, PhpArray, PhpValue};
use nphp_zlib_sys as zlib;

use crate::zlib_state::ZlibStream;

/// `zlib.*` (php-src's `php_zlib_filter_factory`).
pub(crate) const ZLIB_FILTER_ITEMS: &[NativeFilterEntry] = &[NativeFilterEntry {
    filter_pattern: "zlib.*",
    create_filter: create_zlib_filter,
}];

/// php-src's buffer size for each round, in and out.
const FILTER_BUFFER_SIZE: usize = 0x8000;

/// php-src's `php_zlib_filter_data`.
struct ZlibFilter {
    zlib_stream: ZlibStream,
    is_deflate: bool,
    /// `zlib.inflate`: the stream ended. `zlib.deflate`: no flush is
    /// pending.
    is_finished: bool,
    output_buffer: Vec<u8>,
}

impl ZlibFilter {
    /// One zlib call on `input_bytes`; what it wrote goes on the output
    /// brigade. Returns the outcome and whether it wrote anything.
    fn run_filter_step(
        &mut self,
        input_bytes: &[u8],
        flush_mode: c_int,
        output_brigade: &Rc<BucketBrigade>,
    ) -> (crate::zlib_state::StepOutcome, bool) {
        let step_outcome =
            self.zlib_stream
                .run_step(input_bytes, &mut self.output_buffer, flush_mode);
        let has_output = step_outcome.written_count > 0;
        if has_output {
            output_brigade.append_bucket(FilterBucket::create_bucket(
                self.output_buffer[..step_outcome.written_count].to_vec(),
            ));
        }
        (step_outcome, has_output)
    }

    /// php-src's `php_zlib_inflate_filter()`.
    fn run_inflate_filter(
        &mut self,
        native_context: &mut dyn NativeContext,
        input_brigade: &Rc<BucketBrigade>,
        output_brigade: &Rc<BucketBrigade>,
        consumed_total: &mut usize,
        filter_flags: i64,
    ) -> i64 {
        let mut exit_status = FILTER_FEED_ME;
        let flush_mode = if filter_flags & FILTER_FLAG_FLUSH_CLOSE != 0 {
            zlib::Z_FINISH
        } else {
            zlib::Z_SYNC_FLUSH
        };
        while let Some(input_bucket) = input_brigade.take_head_bucket() {
            let bucket_bytes = input_bucket.bucket_bytes.borrow().clone();
            let mut bucket_offset = 0;
            while bucket_offset < bucket_bytes.len() && !self.is_finished {
                let desired_end = (bucket_offset + FILTER_BUFFER_SIZE).min(bucket_bytes.len());
                let (step_outcome, has_output) = self.run_filter_step(
                    &bucket_bytes[bucket_offset..desired_end],
                    flush_mode,
                    output_brigade,
                );
                match step_outcome.step_status {
                    zlib::Z_STREAM_END => {
                        self.zlib_stream.end_stream();
                        self.is_finished = true;
                        exit_status = FILTER_PASS_ON;
                    }
                    zlib::Z_OK | zlib::Z_BUF_ERROR => {}
                    error_status => {
                        native_context.report_notice(&format!(
                            "zlib: {}",
                            zlib::describe_zlib_error(error_status)
                        ));
                        return FILTER_FATAL_ERROR;
                    }
                }
                bucket_offset += step_outcome.read_count;
                if has_output {
                    exit_status = FILTER_PASS_ON;
                }
                if step_outcome.read_count == 0 && !has_output && !self.is_finished {
                    // zlib can make no progress with this input: php-src
                    // would go round forever; nothing more can come of it.
                    break;
                }
            }
            *consumed_total += bucket_bytes.len();
        }
        if !self.is_finished && filter_flags & FILTER_FLAG_FLUSH_CLOSE != 0 {
            loop {
                let (step_outcome, has_output) =
                    self.run_filter_step(&[], zlib::Z_FINISH, output_brigade);
                if has_output {
                    exit_status = FILTER_PASS_ON;
                }
                if step_outcome.step_status != zlib::Z_OK {
                    break;
                }
            }
        }
        exit_status
    }

    /// php-src's `php_zlib_deflate_filter()`.
    fn run_deflate_filter(
        &mut self,
        input_brigade: &Rc<BucketBrigade>,
        output_brigade: &Rc<BucketBrigade>,
        consumed_total: &mut usize,
        filter_flags: i64,
    ) -> i64 {
        let mut exit_status = FILTER_FEED_ME;
        let flush_mode = if filter_flags & FILTER_FLAG_FLUSH_CLOSE != 0 {
            zlib::Z_FULL_FLUSH
        } else if filter_flags & FILTER_FLAG_FLUSH_INC != 0 {
            zlib::Z_SYNC_FLUSH
        } else {
            zlib::Z_NO_FLUSH
        };
        while let Some(input_bucket) = input_brigade.take_head_bucket() {
            let bucket_bytes = input_bucket.bucket_bytes.borrow().clone();
            let mut bucket_offset = 0;
            while bucket_offset < bucket_bytes.len() {
                let desired_end = (bucket_offset + FILTER_BUFFER_SIZE).min(bucket_bytes.len());
                self.is_finished = flush_mode != zlib::Z_NO_FLUSH;
                let (step_outcome, has_output) = self.run_filter_step(
                    &bucket_bytes[bucket_offset..desired_end],
                    flush_mode,
                    output_brigade,
                );
                if step_outcome.step_status != zlib::Z_OK {
                    return FILTER_FATAL_ERROR;
                }
                bucket_offset += step_outcome.read_count;
                if has_output {
                    exit_status = FILTER_PASS_ON;
                }
            }
            *consumed_total += bucket_bytes.len();
        }
        if filter_flags & FILTER_FLAG_FLUSH_CLOSE != 0
            || (filter_flags & FILTER_FLAG_FLUSH_INC != 0 && !self.is_finished)
        {
            let finish_mode = if filter_flags & FILTER_FLAG_FLUSH_CLOSE != 0 {
                zlib::Z_FINISH
            } else {
                zlib::Z_SYNC_FLUSH
            };
            loop {
                let (step_outcome, has_output) =
                    self.run_filter_step(&[], finish_mode, output_brigade);
                self.is_finished = true;
                if has_output {
                    exit_status = FILTER_PASS_ON;
                }
                if step_outcome.step_status != zlib::Z_OK {
                    break;
                }
            }
        }
        exit_status
    }
}

impl NativeFilter for ZlibFilter {
    fn run_native_filter(
        &mut self,
        native_context: &mut dyn NativeContext,
        input_brigade: &Rc<BucketBrigade>,
        output_brigade: &Rc<BucketBrigade>,
        consumed_total: &mut usize,
        filter_flags: i64,
    ) -> i64 {
        if self.is_deflate {
            self.run_deflate_filter(input_brigade, output_brigade, consumed_total, filter_flags)
        } else {
            self.run_inflate_filter(
                native_context,
                input_brigade,
                output_brigade,
                consumed_total,
                filter_flags,
            )
        }
    }
}

/// The parameter table of an array or object (php-src's `HASH_OF()`).
fn read_parameter_table(filter_params: &PhpValue) -> Option<PhpArray> {
    match filter_params {
        PhpValue::Array(parameter_array) => Some(parameter_array.clone()),
        PhpValue::Object(parameter_object) => Some(parameter_object.get_property_table()),
        _ => None,
    }
}

fn read_int_parameter(
    native_context: &mut dyn NativeContext,
    parameter_table: &PhpArray,
    parameter_name: &str,
) -> Option<i64> {
    let parameter_value = parameter_table
        .get_value(&ArrayKey::from(parameter_name))?
        .resolve_reference();
    Some(native_context.convert_to_int(&parameter_value))
}

/// php-src's `php_zlib_filter_create()`.
fn create_zlib_filter(
    native_context: &mut dyn NativeContext,
    filter_name: &[u8],
    filter_params: Option<&PhpValue>,
) -> Option<Box<dyn NativeFilter>> {
    let filter_params = filter_params.map(PhpValue::resolve_reference);
    let open_result = if filter_name.eq_ignore_ascii_case(b"zlib.inflate") {
        let mut window_bits = -zlib::MAX_WBITS;
        if let Some(parameter_table) = filter_params.as_ref().and_then(read_parameter_table)
            && let Some(window_value) =
                read_int_parameter(native_context, &parameter_table, "window")
        {
            if window_value < i64::from(-zlib::MAX_WBITS)
                || window_value > i64::from(zlib::MAX_WBITS + 32)
            {
                native_context.report_warning(&format!(
                    "Invalid parameter given for window size ({window_value})"
                ));
            } else {
                window_bits = window_value as c_int;
            }
        }
        ZlibStream::open_inflate(window_bits).map(|zlib_stream| (zlib_stream, false))
    } else if filter_name.eq_ignore_ascii_case(b"zlib.deflate") {
        let mut compression_level = zlib::Z_DEFAULT_COMPRESSION;
        let mut window_bits = -zlib::MAX_WBITS;
        let mut memory_level = zlib::MAX_MEM_LEVEL;
        let mut level_value = None;
        match &filter_params {
            None => {}
            Some(PhpValue::Array(_) | PhpValue::Object(_)) => {
                let parameter_table = filter_params
                    .as_ref()
                    .and_then(read_parameter_table)
                    .unwrap_or_default();
                if let Some(memory_value) =
                    read_int_parameter(native_context, &parameter_table, "memory")
                {
                    if !(1..=i64::from(zlib::MAX_MEM_LEVEL)).contains(&memory_value) {
                        native_context.report_warning(&format!(
                            "Invalid parameter given for memory level ({memory_value})"
                        ));
                    } else {
                        memory_level = memory_value as c_int;
                    }
                }
                if let Some(window_value) =
                    read_int_parameter(native_context, &parameter_table, "window")
                {
                    if window_value < i64::from(-zlib::MAX_WBITS)
                        || window_value > i64::from(zlib::MAX_WBITS + 16)
                    {
                        native_context.report_warning(&format!(
                            "Invalid parameter given for window size ({window_value})"
                        ));
                    } else {
                        window_bits = window_value as c_int;
                    }
                }
                level_value = read_int_parameter(native_context, &parameter_table, "level");
            }
            Some(scalar_value @ (PhpValue::String(_) | PhpValue::Float(_) | PhpValue::Int(_))) => {
                level_value = Some(native_context.convert_to_int(scalar_value));
            }
            Some(_) => native_context.report_warning("Invalid filter parameter, ignored"),
        }
        if let Some(level_value) = level_value {
            if !(-1..=9).contains(&level_value) {
                native_context.report_warning(&format!(
                    "Invalid compression level specified. ({level_value})"
                ));
            } else {
                compression_level = level_value as c_int;
            }
        }
        ZlibStream::open_deflate(
            compression_level,
            window_bits,
            memory_level,
            zlib::Z_DEFAULT_STRATEGY,
        )
        .map(|zlib_stream| (zlib_stream, true))
    } else {
        Err(zlib::Z_DATA_ERROR)
    };
    let (zlib_stream, is_deflate) = open_result.ok()?;
    Some(Box::new(ZlibFilter {
        zlib_stream,
        is_deflate,
        // php-src starts a deflate filter "finished" (no flush pending).
        is_finished: is_deflate,
        output_buffer: vec![0; FILTER_BUFFER_SIZE],
    }))
}
