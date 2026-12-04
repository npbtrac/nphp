//! The `convert.iconv.<from>.<to>` (or `<from>/<to>`) stream filters,
//! ported from php-src's `ext/iconv/iconv.c` (`php_iconv_stream_filter_*`):
//! each bucket converted with `iconv(3)`, a character cut at the end of a
//! bucket kept for the next one, and the closing shift sequence written
//! when the stream flushes.

use std::rc::Rc;

use nphp_ext_api::php_stream::{
    BucketBrigade, FILTER_FATAL_ERROR, FILTER_FLAG_NORMAL, FILTER_PASS_ON, FilterBucket,
    NativeFilter, NativeFilterEntry,
};
use nphp_ext_api::{NativeContext, NativeContextShortcut, PhpValue};

use crate::CHARSET_MAX_LENGTH;
use crate::iconv_converter::{IconvConverter, cut_at_nul};

/// `convert.iconv.*`.
pub(crate) const ICONV_FILTER_ITEMS: &[NativeFilterEntry] = &[NativeFilterEntry {
    filter_pattern: "convert.iconv.*",
    create_filter: create_iconv_filter,
}];

/// php-src's `stub` buffer: the most a cut character may keep.
const STUB_CAPACITY: usize = 128;

/// php-src's `php_iconv_stream_filter`.
struct IconvFilter {
    text_converter: IconvConverter,
    source_charset: Vec<u8>,
    target_charset: Vec<u8>,
    /// The bytes of a character cut at the end of the last bucket.
    stub_bytes: Vec<u8>,
}

/// Where a conversion writes: the bytes so far, and the size of the
/// buffer php-src would have (which doubles when `iconv()` says `E2BIG`).
struct ConvertedOutput {
    output_bytes: Vec<u8>,
    buffer_size: usize,
}

impl ConvertedOutput {
    fn get_room_left(&self) -> usize {
        self.buffer_size - self.output_bytes.len()
    }
}

enum AppendFailure {
    InvalidSequence,
    InsufficientBuffer,
    UnexpectedOctet,
    UnknownFailure,
}

impl IconvFilter {
    /// php-src's `php_iconv_stream_filter_append_bucket()`: converts
    /// `input_bytes` (`None`: writes the closing shift sequence) after
    /// what was kept, puts the result on the output brigade, and adds what
    /// it read to `consumed_total` (wrapping as php-src's `size_t` does
    /// for the closing call).
    fn append_converted_bucket(
        &mut self,
        output_brigade: &Rc<BucketBrigade>,
        input_bytes: Option<&[u8]>,
        consumed_total: &mut usize,
    ) -> Result<(), AppendFailure> {
        let input_length = input_bytes.map_or(0, <[u8]>::len);
        let mut remaining_input = input_bytes.unwrap_or_default();
        // php-src counts one byte left for the closing call.
        let mut input_left = if input_bytes.is_some() {
            input_length
        } else {
            1
        };
        let initial_size = if input_bytes.is_some() {
            input_length
        } else {
            64
        };
        let mut converted_output = ConvertedOutput {
            output_bytes: Vec::new(),
            buffer_size: initial_size,
        };
        if !self.stub_bytes.is_empty() {
            let mut stub_offset = 0;
            while stub_offset < self.stub_bytes.len() {
                let mut stub_slice = &self.stub_bytes[stub_offset..];
                let stub_length = stub_slice.len();
                let room_left = converted_output.get_room_left();
                let convert_result = self.text_converter.convert_into(
                    Some(&mut stub_slice),
                    &mut converted_output.output_bytes,
                    room_left,
                );
                stub_offset += stub_length - stub_slice.len();
                match convert_result {
                    Ok(_) => {}
                    Err(libc::EILSEQ) => return Err(AppendFailure::InvalidSequence),
                    Err(libc::EINVAL) => {
                        if input_bytes.is_none() {
                            return Err(AppendFailure::InvalidSequence);
                        }
                        if input_left == 0 {
                            // Nothing more to complete it with: php-src
                            // drops what was kept.
                            stub_offset = self.stub_bytes.len();
                            break;
                        }
                        if self.stub_bytes.len() >= STUB_CAPACITY {
                            return Err(AppendFailure::InsufficientBuffer);
                        }
                        self.stub_bytes.push(remaining_input[0]);
                        remaining_input = &remaining_input[1..];
                        input_left -= 1;
                        stub_offset = 0;
                    }
                    Err(libc::E2BIG) => converted_output.buffer_size <<= 1,
                    Err(_) => return Err(AppendFailure::UnknownFailure),
                }
            }
            self.stub_bytes
                .drain(..stub_offset.min(self.stub_bytes.len()));
        }
        while input_left > 0 {
            let room_left = converted_output.get_room_left();
            let convert_result = match input_bytes {
                None => self.text_converter.convert_into(
                    None,
                    &mut converted_output.output_bytes,
                    room_left,
                ),
                Some(_) => {
                    let convert_result = self.text_converter.convert_into(
                        Some(&mut remaining_input),
                        &mut converted_output.output_bytes,
                        room_left,
                    );
                    input_left = remaining_input.len();
                    convert_result
                }
            };
            match convert_result {
                Ok(_) if input_bytes.is_none() => break,
                Ok(_) => {}
                Err(libc::EILSEQ) => return Err(AppendFailure::InvalidSequence),
                Err(libc::EINVAL) => {
                    if input_bytes.is_none() {
                        return Err(AppendFailure::UnexpectedOctet);
                    }
                    if input_left > STUB_CAPACITY {
                        return Err(AppendFailure::InsufficientBuffer);
                    }
                    self.stub_bytes = remaining_input.to_vec();
                    remaining_input = &[];
                    input_left = 0;
                }
                Err(libc::E2BIG) => converted_output.buffer_size <<= 1,
                Err(_) => return Err(AppendFailure::UnknownFailure),
            }
        }
        if !converted_output.output_bytes.is_empty() {
            output_brigade
                .append_bucket(FilterBucket::create_bucket(converted_output.output_bytes));
        }
        *consumed_total = consumed_total
            .wrapping_add(input_length)
            .wrapping_sub(input_left);
        Ok(())
    }

    fn report_append_failure(
        &self,
        native_context: &mut dyn NativeContext,
        append_failure: AppendFailure,
    ) {
        let failure_text = match append_failure {
            AppendFailure::InvalidSequence => "invalid multibyte sequence",
            AppendFailure::InsufficientBuffer => "insufficient buffer",
            AppendFailure::UnexpectedOctet => "unexpected octet values",
            AppendFailure::UnknownFailure => "unknown error",
        };
        native_context.report_warning(&format!(
            "iconv stream filter (\"{}\"=>\"{}\"): {failure_text}",
            String::from_utf8_lossy(&self.source_charset),
            String::from_utf8_lossy(&self.target_charset)
        ));
    }
}

impl NativeFilter for IconvFilter {
    /// php-src's `php_iconv_stream_filter_do_filter()`.
    fn run_native_filter(
        &mut self,
        native_context: &mut dyn NativeContext,
        input_brigade: &Rc<BucketBrigade>,
        output_brigade: &Rc<BucketBrigade>,
        consumed_total: &mut usize,
        filter_flags: i64,
    ) -> i64 {
        while let Some(input_bucket) = input_brigade.take_head_bucket() {
            let bucket_bytes = input_bucket.bucket_bytes.borrow().clone();
            if let Err(append_failure) =
                self.append_converted_bucket(output_brigade, Some(&bucket_bytes), consumed_total)
            {
                self.report_append_failure(native_context, append_failure);
                return FILTER_FATAL_ERROR;
            }
        }
        if filter_flags != FILTER_FLAG_NORMAL
            && let Err(append_failure) =
                self.append_converted_bucket(output_brigade, None, consumed_total)
        {
            self.report_append_failure(native_context, append_failure);
            return FILTER_FATAL_ERROR;
        }
        FILTER_PASS_ON
    }
}

/// php-src's `php_iconv_stream_filter_factory_create()`: the encodings
/// after `convert.iconv.`, split at the first `.` or `/`. No filter (and
/// no message of its own) for a name without both, a name of 64 bytes or
/// more, or a conversion `iconv_open()` doesn't know.
fn create_iconv_filter(
    _native_context: &mut dyn NativeContext,
    filter_name: &[u8],
    _filter_params: Option<&PhpValue>,
) -> Option<Box<dyn NativeFilter>> {
    let filter_name = cut_at_nul(filter_name);
    let first_period = filter_name
        .iter()
        .position(|name_byte| *name_byte == b'.')?;
    let after_first = &filter_name[first_period + 1..];
    let second_period = after_first
        .iter()
        .position(|name_byte| *name_byte == b'.')?;
    let charset_part = &after_first[second_period + 1..];
    let separator_index = charset_part
        .iter()
        .position(|name_byte| matches!(name_byte, b'/' | b'.'))?;
    let source_charset = &charset_part[..separator_index];
    let target_charset = &charset_part[separator_index + 1..];
    if source_charset.len() >= CHARSET_MAX_LENGTH || target_charset.len() >= CHARSET_MAX_LENGTH {
        return None;
    }
    let text_converter = IconvConverter::open_converter(target_charset, source_charset).ok()?;
    Some(Box::new(IconvFilter {
        text_converter,
        source_charset: source_charset.to_vec(),
        target_charset: target_charset.to_vec(),
        stub_bytes: Vec::new(),
    }))
}
