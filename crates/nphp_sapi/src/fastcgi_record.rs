//! The FastCGI protocol's records (FastCGI 1.0, as php-src's
//! `main/fastcgi.c` reads and writes them).
//!
//! Every record is an 8-byte header (version, type, request id, content
//! length, padding length), the content, and padding to a multiple of 8
//! bytes. Parameters are name-value pairs whose lengths take one byte
//! below 128, else four bytes with the top bit set.

use std::io::Read;

pub const FCGI_VERSION_1: u8 = 1;

pub const FCGI_BEGIN_REQUEST: u8 = 1;
pub const FCGI_ABORT_REQUEST: u8 = 2;
pub const FCGI_END_REQUEST: u8 = 3;
pub const FCGI_PARAMS: u8 = 4;
pub const FCGI_STDIN: u8 = 5;
pub const FCGI_STDOUT: u8 = 6;
pub const FCGI_STDERR: u8 = 7;
pub const FCGI_GET_VALUES: u8 = 9;
pub const FCGI_GET_VALUES_RESULT: u8 = 10;

pub const FCGI_RESPONDER: u16 = 1;
pub const FCGI_AUTHORIZER: u16 = 2;
pub const FCGI_FILTER: u16 = 3;

/// `FCGI_BEGIN_REQUEST`'s flag: keep the connection for the next request.
pub const FCGI_KEEP_CONN: u8 = 1;

/// One record, as read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FastCgiRecord {
    pub record_type: u8,
    pub request_id: u16,
    pub content_bytes: Vec<u8>,
}

/// Reads one record: `Ok(None)` at the end of the stream before a
/// header, an error for a short read or a version below 1 (php-src's
/// `fcgi_read_request()` then drops the connection).
pub fn read_record(input_stream: &mut dyn Read) -> std::io::Result<Option<FastCgiRecord>> {
    let mut header_bytes = [0u8; 8];
    let mut read_size = 0;
    while read_size < header_bytes.len() {
        match input_stream.read(&mut header_bytes[read_size..]) {
            Ok(0) if read_size == 0 => return Ok(None),
            Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
            Ok(chunk_size) => read_size += chunk_size,
            Err(read_error) if read_error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(read_error) => return Err(read_error),
        }
    }
    if header_bytes[0] < FCGI_VERSION_1 {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let content_length = usize::from(u16::from_be_bytes([header_bytes[4], header_bytes[5]]));
    let padding_length = usize::from(header_bytes[6]);
    let mut content_bytes = vec![0u8; content_length + padding_length];
    input_stream.read_exact(&mut content_bytes)?;
    content_bytes.truncate(content_length);
    Ok(Some(FastCgiRecord {
        record_type: header_bytes[1],
        request_id: u16::from_be_bytes([header_bytes[2], header_bytes[3]]),
        content_bytes,
    }))
}

/// Appends one record (or several, for content over 65535 bytes), padded
/// to a multiple of 8 as php-src's `fcgi_make_header()` pads.
pub fn append_record(
    output_bytes: &mut Vec<u8>,
    record_type: u8,
    request_id: u16,
    content_bytes: &[u8],
) {
    let mut chunk_items = content_bytes.chunks(0xfff8).peekable();
    if chunk_items.peek().is_none() {
        append_single_record(output_bytes, record_type, request_id, &[]);
        return;
    }
    for content_chunk in chunk_items {
        append_single_record(output_bytes, record_type, request_id, content_chunk);
    }
}

fn append_single_record(
    output_bytes: &mut Vec<u8>,
    record_type: u8,
    request_id: u16,
    content_chunk: &[u8],
) {
    let content_length = content_chunk.len();
    let padding_length = (content_length.div_ceil(8) * 8) - content_length;
    output_bytes.push(FCGI_VERSION_1);
    output_bytes.push(record_type);
    output_bytes.extend_from_slice(&request_id.to_be_bytes());
    output_bytes.extend_from_slice(&(content_length as u16).to_be_bytes());
    output_bytes.push(padding_length as u8);
    output_bytes.push(0);
    output_bytes.extend_from_slice(content_chunk);
    output_bytes.extend(std::iter::repeat_n(0u8, padding_length));
}

/// `FCGI_END_REQUEST` with an application status and
/// `FCGI_REQUEST_COMPLETE`.
pub fn append_end_request(output_bytes: &mut Vec<u8>, request_id: u16, app_status: u32) {
    let mut body_bytes = app_status.to_be_bytes().to_vec();
    body_bytes.extend_from_slice(&[0, 0, 0, 0]);
    append_single_record(output_bytes, FCGI_END_REQUEST, request_id, &body_bytes);
}

/// The name-value pairs of `FCGI_PARAMS` (or `FCGI_GET_VALUES`) content;
/// `None` when a length runs past the end (php-src's
/// `fcgi_get_params()`: a malformed request).
pub fn parse_name_value_items(content_bytes: &[u8]) -> Option<Vec<(Vec<u8>, Vec<u8>)>> {
    let mut pair_items = Vec::new();
    let mut byte_index = 0;
    let read_length = |byte_index: &mut usize| -> Option<usize> {
        let first_byte = *content_bytes.get(*byte_index)?;
        *byte_index += 1;
        if first_byte < 0x80 {
            return Some(usize::from(first_byte));
        }
        let rest_bytes = content_bytes.get(*byte_index..*byte_index + 3)?;
        *byte_index += 3;
        Some(
            (usize::from(first_byte & 0x7f) << 24)
                | (usize::from(rest_bytes[0]) << 16)
                | (usize::from(rest_bytes[1]) << 8)
                | usize::from(rest_bytes[2]),
        )
    };
    while byte_index < content_bytes.len() {
        let name_length = read_length(&mut byte_index)?;
        let value_length = read_length(&mut byte_index)?;
        let name_end = byte_index.checked_add(name_length)?;
        let value_end = name_end.checked_add(value_length)?;
        if value_end > content_bytes.len() {
            return None;
        }
        pair_items.push((
            content_bytes[byte_index..name_end].to_vec(),
            content_bytes[name_end..value_end].to_vec(),
        ));
        byte_index = value_end;
    }
    Some(pair_items)
}

/// Appends one name-value pair.
pub fn append_name_value(output_bytes: &mut Vec<u8>, name_bytes: &[u8], value_bytes: &[u8]) {
    for length_value in [name_bytes.len(), value_bytes.len()] {
        if length_value < 0x80 {
            output_bytes.push(length_value as u8);
        } else {
            output_bytes.extend_from_slice(&((length_value as u32) | 0x8000_0000).to_be_bytes());
        }
    }
    output_bytes.extend_from_slice(name_bytes);
    output_bytes.extend_from_slice(value_bytes);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_record_round_trip() {
        let mut output_bytes = Vec::new();
        append_record(&mut output_bytes, FCGI_STDOUT, 7, b"hello");
        assert_eq!(output_bytes.len(), 16);
        let parsed_record = read_record(&mut output_bytes.as_slice()).unwrap().unwrap();
        assert_eq!(parsed_record.record_type, FCGI_STDOUT);
        assert_eq!(parsed_record.request_id, 7);
        assert_eq!(parsed_record.content_bytes, b"hello");
    }

    #[test]
    fn check_long_pairs_and_malformed_pairs() {
        let long_value = vec![b'x'; 300];
        let mut pair_bytes = Vec::new();
        append_name_value(&mut pair_bytes, b"NAME", &long_value);
        append_name_value(&mut pair_bytes, b"EMPTY", b"");
        let pair_items = parse_name_value_items(&pair_bytes).unwrap();
        assert_eq!(pair_items[0], (b"NAME".to_vec(), long_value));
        assert_eq!(pair_items[1], (b"EMPTY".to_vec(), Vec::new()));
        // A length past the end, and a length field cut short.
        assert!(parse_name_value_items(&[4, 10, b'N', b'A', b'M', b'E']).is_none());
        assert!(parse_name_value_items(&[0x80, 0]).is_none());
        assert!(
            parse_name_value_items(&[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]).is_none()
        );
    }

    #[test]
    fn check_large_content_is_split() {
        let mut output_bytes = Vec::new();
        append_record(&mut output_bytes, FCGI_STDOUT, 1, &vec![b'a'; 0x20000]);
        let mut input_slice = output_bytes.as_slice();
        let mut total_size = 0;
        while let Some(parsed_record) = read_record(&mut input_slice).unwrap() {
            assert!(parsed_record.content_bytes.len() <= 0xffff);
            total_size += parsed_record.content_bytes.len();
        }
        assert_eq!(total_size, 0x20000);
    }
}
