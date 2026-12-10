//! What both modes' web servers share (epic 12, story 7): which script a
//! request names, the listening address, the texts of every response, and
//! the limits that keep a hostile request from hanging or crashing nphp.
//! Interpreter mode's server (`script_server.rs`) and the compiled
//! program's (`native_server.rs`) use the same texts, so they answer byte
//! for byte alike.
//!
//! Two ways to take requests:
//! - **HTTP**, nphp's own web server: one request per connection, answered
//!   with `Connection: close` (the body ends when the connection does);
//! - **FastCGI**, for Apache (`mod_proxy_fcgi`) and nginx (`fastcgi_pass`),
//!   which pass each request on with its `SCRIPT_NAME`.

use std::net::{Ipv4Addr, SocketAddrV4};

/// The most bytes of an HTTP request's head (its request line and
/// headers) nphp reads; a longer one gets 400.
pub const MAX_HEAD_SIZE: usize = 8192;

/// The most bytes of a FastCGI request's parameters; more gets the
/// connection closed.
pub const MAX_PARAMS_SIZE: usize = 65536;

/// How long a connection may stay silent before nphp closes it.
pub const READ_TIMEOUT_SECONDS: u64 = 10;

/// How many requests are answered at the same time.
pub const WORKER_COUNT: usize = 16;

/// The most connections a server keeps open at once; one more is closed
/// at once. A slow or silent client holds one of these, never a worker.
pub const MAX_OPEN_CONNECTIONS: usize = 1024;

/// What a response says before its body, for HTTP.
pub const HTTP_OK_HEAD: &str =
    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=UTF-8\r\nConnection: close\r\n\r\n";
/// A missing script gets PHP-FPM's answer for one, byte for byte, so a
/// web server in front of nphp answers it as it does in front of PHP.
pub const HTTP_NOT_FOUND_TEXT: &str = "HTTP/1.1 404 Not Found\r\nContent-Type: text/html; charset=UTF-8\r\nConnection: close\r\n\r\nFile not found.\n";
pub const HTTP_NOT_ALLOWED_TEXT: &str = "HTTP/1.1 405 Method Not Allowed\r\nAllow: GET\r\nContent-Type: text/plain; charset=UTF-8\r\nConnection: close\r\n\r\nnphp: only GET is served\n";
pub const HTTP_BAD_REQUEST_TEXT: &str = "HTTP/1.1 400 Bad Request\r\nContent-Type: text/plain; charset=UTF-8\r\nConnection: close\r\n\r\nnphp: bad request\n";
pub const HTTP_FAILURE_TEXT: &str = "HTTP/1.1 500 Internal Server Error\r\nContent-Type: text/plain; charset=UTF-8\r\nConnection: close\r\n\r\nnphp: the script stopped with an error\n";

/// The same responses for FastCGI, as the CGI headers the web server
/// turns into its own response.
pub const CGI_OK_HEAD: &str = "Status: 200 OK\r\nContent-Type: text/html; charset=UTF-8\r\n\r\n";
pub const CGI_NOT_FOUND_TEXT: &str =
    "Status: 404 Not Found\r\nContent-Type: text/html; charset=UTF-8\r\n\r\nFile not found.\n";
pub const CGI_NOT_ALLOWED_TEXT: &str = "Status: 405 Method Not Allowed\r\nAllow: GET\r\nContent-Type: text/plain; charset=UTF-8\r\n\r\nnphp: only GET is served\n";
pub const CGI_FAILURE_TEXT: &str = "Status: 500 Internal Server Error\r\nContent-Type: text/plain; charset=UTF-8\r\n\r\nnphp: the script stopped with an error\n";

/// FastCGI's record types and flags (FastCGI 1.0).
pub const FCGI_BEGIN_REQUEST: u8 = 1;
pub const FCGI_END_REQUEST: u8 = 3;
pub const FCGI_PARAMS: u8 = 4;
pub const FCGI_STDIN: u8 = 5;
pub const FCGI_STDOUT: u8 = 6;
pub const FCGI_KEEP_CONN: u8 = 1;
pub const FCGI_RESPONDER: u16 = 1;

/// How the server takes requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServeProtocol {
    PlainHttp,
    FastCgi,
}

/// The script a request's path names: `/` is `index.php`, `/name.php` is
/// `name.php` when the name has only letters, digits, `_`, `-` and `.`.
/// Anything else (another folder, `..`, a file that isn't PHP) names
/// none, and gets 404.
pub fn find_script_name(request_path: &[u8]) -> Option<String> {
    let name_bytes = request_path.strip_prefix(b"/")?;
    if name_bytes.is_empty() {
        return Some("index.php".to_string());
    }
    let is_plain_name = name_bytes.len() > 4
        && name_bytes.ends_with(b".php")
        && name_bytes[0] != b'.'
        && name_bytes.iter().all(|&name_byte| {
            name_byte.is_ascii_alphanumeric() || matches!(name_byte, b'_' | b'-' | b'.')
        });
    is_plain_name.then(|| String::from_utf8_lossy(name_bytes).into_owned())
}

/// `[host:]port`: an IPv4 address (127.0.0.1 when left out) and a port.
pub fn parse_listen_address(address_text: &str) -> Option<SocketAddrV4> {
    let (host_text, port_text) = match address_text.rsplit_once(':') {
        Some((host_text, port_text)) => (host_text, port_text),
        None => ("127.0.0.1", address_text),
    };
    let host_address: Ipv4Addr = host_text.parse().ok()?;
    if port_text.is_empty()
        || !port_text
            .bytes()
            .all(|port_byte| port_byte.is_ascii_digit())
    {
        return None;
    }
    let port_number: u16 = port_text.parse().ok()?;
    Some(SocketAddrV4::new(host_address, port_number))
}

/// What an HTTP request's head asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpAsk {
    /// GET of this path (without its query string).
    GetPath(Vec<u8>),
    /// Another method: 405.
    OtherMethod,
    /// Not an HTTP request line: 400.
    BadRequest,
}

/// Reads the request line of `head_bytes`, the head up to its blank line.
pub fn parse_request_line(head_bytes: &[u8]) -> HttpAsk {
    let line_end = head_bytes
        .windows(2)
        .position(|byte_pair| byte_pair == b"\r\n")
        .unwrap_or(head_bytes.len());
    let mut part_items = head_bytes[..line_end].split(|&line_byte| line_byte == b' ');
    let (Some(method_bytes), Some(target_bytes), Some(version_bytes), None) = (
        part_items.next(),
        part_items.next(),
        part_items.next(),
        part_items.next(),
    ) else {
        return HttpAsk::BadRequest;
    };
    if !version_bytes.starts_with(b"HTTP/1.") || !target_bytes.starts_with(b"/") {
        return HttpAsk::BadRequest;
    }
    if method_bytes != b"GET" {
        return HttpAsk::OtherMethod;
    }
    let path_end = target_bytes
        .iter()
        .position(|&target_byte| target_byte == b'?')
        .unwrap_or(target_bytes.len());
    HttpAsk::GetPath(target_bytes[..path_end].to_vec())
}

/// Finds `wanted_name`'s value in a FastCGI request's parameters, the
/// name-value pairs of its PARAMS records; `None` if it is missing or
/// the pairs are cut short.
pub fn find_fastcgi_param(params_bytes: &[u8], wanted_name: &[u8]) -> Option<Vec<u8>> {
    let mut byte_offset = 0;
    while byte_offset < params_bytes.len() {
        let name_length = read_pair_length(params_bytes, &mut byte_offset)?;
        let value_length = read_pair_length(params_bytes, &mut byte_offset)?;
        let name_end = byte_offset.checked_add(name_length)?;
        let value_end = name_end.checked_add(value_length)?;
        if value_end > params_bytes.len() {
            return None;
        }
        if &params_bytes[byte_offset..name_end] == wanted_name {
            return Some(params_bytes[name_end..value_end].to_vec());
        }
        byte_offset = value_end;
    }
    None
}

/// A length in a FastCGI name-value pair: one byte below 128, else four
/// bytes with the top bit set.
fn read_pair_length(params_bytes: &[u8], byte_offset: &mut usize) -> Option<usize> {
    let first_byte = *params_bytes.get(*byte_offset)?;
    if first_byte < 0x80 {
        *byte_offset += 1;
        return Some(usize::from(first_byte));
    }
    let length_bytes = params_bytes.get(*byte_offset..*byte_offset + 4)?;
    *byte_offset += 4;
    Some(
        (u32::from_be_bytes([
            length_bytes[0] & 0x7F,
            length_bytes[1],
            length_bytes[2],
            length_bytes[3],
        ])) as usize,
    )
}

/// A FastCGI record: its 8-byte header, then `content_bytes`, padded to a
/// multiple of 8.
pub fn create_fastcgi_record(record_type: u8, request_id: u16, content_bytes: &[u8]) -> Vec<u8> {
    debug_assert!(content_bytes.len() <= 0xFFFF);
    let padding_length = (8 - content_bytes.len() % 8) % 8;
    let mut record_bytes = Vec::with_capacity(8 + content_bytes.len() + padding_length);
    record_bytes.extend_from_slice(&[1, record_type]);
    record_bytes.extend_from_slice(&request_id.to_be_bytes());
    record_bytes.extend_from_slice(&(content_bytes.len() as u16).to_be_bytes());
    record_bytes.extend_from_slice(&[padding_length as u8, 0]);
    record_bytes.extend_from_slice(content_bytes);
    record_bytes.resize(record_bytes.len() + padding_length, 0);
    record_bytes
}

#[cfg(test)]
mod request_protocol_tests {
    use super::*;

    #[test]
    fn names_scripts_by_path() {
        assert_eq!(find_script_name(b"/"), Some("index.php".into()));
        assert_eq!(find_script_name(b"/index.php"), Some("index.php".into()));
        assert_eq!(
            find_script_name(b"/view-2_a.php"),
            Some("view-2_a.php".into())
        );
        for wrong_path in [
            &b""[..],
            b"index.php",
            b"/a/b.php",
            b"/../x.php",
            b"/.php",
            b"/.hidden.php",
            b"/x.txt",
            b"/x%2F.php",
            b"/x.php/",
            b"//",
        ] {
            assert_eq!(
                find_script_name(wrong_path),
                None,
                "{}",
                String::from_utf8_lossy(wrong_path)
            );
        }
    }

    #[test]
    fn parses_addresses() {
        assert_eq!(
            parse_listen_address("8080"),
            Some("127.0.0.1:8080".parse().expect("valid"))
        );
        assert_eq!(
            parse_listen_address("0.0.0.0:9000"),
            Some("0.0.0.0:9000".parse().expect("valid"))
        );
        for wrong_text in [
            "",
            ":",
            "x",
            "70000",
            "localhost:80",
            "1.2.3:80",
            "1.2.3.4:",
            "1.2.3.4:+80",
            "[::1]:80",
        ] {
            assert_eq!(parse_listen_address(wrong_text), None, "{wrong_text}");
        }
    }

    #[test]
    fn reads_request_lines() {
        assert_eq!(
            parse_request_line(b"GET /index.php?a=1 HTTP/1.1\r\nHost: x"),
            HttpAsk::GetPath(b"/index.php".to_vec())
        );
        assert_eq!(parse_request_line(b"POST / HTTP/1.1"), HttpAsk::OtherMethod);
        for wrong_head in [
            &b""[..],
            b"GET",
            b"GET /",
            b"GET / HTTP/2",
            b"GET x HTTP/1.1",
            b"GET  / HTTP/1.1",
            b"GET / HTTP/1.1 x",
        ] {
            assert_eq!(
                parse_request_line(wrong_head),
                HttpAsk::BadRequest,
                "{}",
                String::from_utf8_lossy(wrong_head)
            );
        }
    }

    #[test]
    fn finds_fastcgi_params() {
        let mut params_bytes = vec![11, 10];
        params_bytes.extend_from_slice(b"SCRIPT_NAME/index.php");
        params_bytes.extend_from_slice(&[0x80, 0, 0, 1, 1]);
        params_bytes.extend_from_slice(b"Q");
        params_bytes.extend(std::iter::repeat_n(b'v', 1));
        // A 4-byte name length (Q) and a 1-byte value length.
        assert_eq!(
            find_fastcgi_param(&params_bytes, b"SCRIPT_NAME"),
            Some(b"/index.php".to_vec())
        );
        assert_eq!(find_fastcgi_param(&params_bytes, b"Q"), Some(b"v".to_vec()));
        assert_eq!(find_fastcgi_param(&params_bytes, b"NONE"), None);
        assert_eq!(find_fastcgi_param(&[200], b"X"), None);
        assert_eq!(find_fastcgi_param(&[5, 5, b'a'], b"X"), None);
        assert_eq!(find_fastcgi_param(&[0xFF, 0xFF, 0xFF, 0xFF, 1], b"X"), None);
    }

    #[test]
    fn writes_fastcgi_records() {
        assert_eq!(
            create_fastcgi_record(FCGI_STDOUT, 1, b"abc"),
            [1, 6, 0, 1, 0, 3, 5, 0, b'a', b'b', b'c', 0, 0, 0, 0, 0]
        );
        assert_eq!(
            create_fastcgi_record(FCGI_STDOUT, 258, b""),
            [1, 6, 1, 2, 0, 0, 0, 0]
        );
    }
}
