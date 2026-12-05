//! A deterministic fuzz test of the parsers that read what a client sends:
//! FastCGI records and parameters (`nphp fpm`), HTTP requests (`nphp
//! serve`, `nphp -S`), and the bodies, query strings and cookies PHP
//! turns into `$_GET`, `$_POST`, `$_COOKIE` and `$_FILES`.
//!
//! It runs on stable Rust with no fuzzing engine: a seeded random number
//! generator mutates valid inputs (flipped bits, cut and repeated pieces,
//! changed length fields, random bytes) and every input must be read
//! without a panic, without a hang and without a large allocation.
//!
//! - `NPHP_FUZZ_ITERATIONS`: inputs per target (2000 by default, quick
//!   enough for CI; run 10 million or more locally in `--release`).
//! - `NPHP_FUZZ_SEED`: the first seed (each target adds its own number).
//!
//! A failing input is printed in hex. Add it to `tests/fuzz_corpus/`
//! (`<target>-<description>.bin`): the files there run first, every time.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::io::{Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nphp_ext_api::PhpArray;
use nphp_ext_api::sapi_request::{
    MultipartLimit, VariableRegistration, parse_cookie_header, parse_form_data,
    read_boundary_parameter, read_multipart_form,
};
use nphp_sapi::cgi_gateway::init_request_info;
use nphp_sapi::fastcgi_connection::{FastCgiLimit, read_incoming_request};
use nphp_sapi::fastcgi_record::{
    FCGI_BEGIN_REQUEST, FCGI_GET_VALUES, FCGI_KEEP_CONN, FCGI_PARAMS, FCGI_STDIN,
    append_name_value, append_record, parse_name_value_items,
};
use nphp_sapi::http_server::{HttpFlavor, HttpRequestLimit, read_http_request};
use nphp_sapi::read_pacing::ReadPacing;

/// The largest single allocation an input may cause: the inputs are a
/// few KiB, so more means a length field was trusted.
const MAX_ALLOCATION_SIZE: usize = 64 * 1024 * 1024;
/// The longest one input may take (a hang otherwise).
const MAX_INPUT_DURATION: Duration = Duration::from_secs(20);
/// The largest input the mutations make.
const MAX_INPUT_SIZE: usize = 16 * 1024;

/// The system allocator, recording the largest allocation each thread
/// made since the last reset.
struct CountingAllocator;

thread_local! {
    static LARGEST_ALLOCATION_SIZE: Cell<usize> = const { Cell::new(0) };
}

fn record_allocation_size(allocation_size: usize) {
    let _ = LARGEST_ALLOCATION_SIZE.try_with(|largest_size| {
        if allocation_size > largest_size.get() {
            largest_size.set(allocation_size);
        }
    });
}

// SAFETY: every call goes to the system allocator unchanged.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_allocation_size(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_allocation_size(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_allocation_size(new_size);
        unsafe { System.realloc(pointer, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL_ALLOCATOR: CountingAllocator = CountingAllocator;

/// The FastCGI seeds are valid requests (so the mutations start from
/// inputs that reach every part of the reader).
#[test]
fn check_fastcgi_seed() {
    for seed_bytes in create_fastcgi_seed_items() {
        let mut fuzz_stream = FuzzStream::create_stream(&seed_bytes);
        let incoming_request =
            read_incoming_request(&mut fuzz_stream, 4, &FastCgiLimit::default()).unwrap();
        let parameter_environment = &incoming_request.gateway_request.parameter_environment;
        assert_eq!(
            parameter_environment.find_value(b"REQUEST_METHOD"),
            Some(&b"POST"[..])
        );
        assert!(!incoming_request.is_body_too_large);
    }
}

/// The HTTP regression inputs get the answer the limits give.
#[test]
fn check_http_limit_answer() {
    let corpus_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fuzz_corpus");
    for (file_name, expected_status) in [
        ("http-chunked-size-overflow.bin", 413),
        ("http-chunked-size-long.bin", 400),
        ("http-huge-content-length.bin", 413),
        ("http-content-length-conflict.bin", 400),
        ("http-content-length-sign.bin", 400),
    ] {
        let input_bytes = std::fs::read(corpus_dir.join(file_name)).unwrap();
        let read_result = read_http_request(
            &mut input_bytes.as_slice(),
            HttpFlavor::ProductionServer,
            &HttpRequestLimit::default(),
            &mut || {},
        );
        assert_eq!(read_result.err(), Some(expected_status), "{file_name}");
    }
}

#[test]
fn fuzz_fastcgi_request() {
    run_fuzz_target("fastcgi", 1, &create_fastcgi_seed_items(), |input_bytes| {
        let mut fuzz_stream = FuzzStream::create_stream(input_bytes);
        let fastcgi_limit = FastCgiLimit {
            // Small enough for the mutations to pass it.
            max_param_size: 4096,
            max_body_size: 8192,
            ..FastCgiLimit::default()
        };
        // A kept connection may carry several requests.
        for _ in 0..64 {
            let Some(mut incoming_request) =
                read_incoming_request(&mut fuzz_stream, 4, &fastcgi_limit)
            else {
                break;
            };
            let _ = init_request_info(
                &mut incoming_request.gateway_request.parameter_environment,
                true,
                false,
                None,
            );
            if !incoming_request.is_keeping_connection || incoming_request.is_body_too_large {
                break;
            }
        }
    });
}

#[test]
fn fuzz_fastcgi_parameter() {
    let mut seed_items = Vec::new();
    for (entry_name, entry_value) in create_parameter_items() {
        let mut parameter_bytes = Vec::new();
        append_name_value(&mut parameter_bytes, entry_name, entry_value);
        seed_items.push(parameter_bytes);
    }
    let mut long_bytes = Vec::new();
    append_name_value(&mut long_bytes, &[b'N'; 300], &[b'V'; 200]);
    seed_items.push(long_bytes);
    run_fuzz_target("fastcgi_parameter", 2, &seed_items, |input_bytes| {
        let _ = parse_name_value_items(input_bytes);
    });
}

#[test]
fn fuzz_http_request() {
    let seed_items: Vec<Vec<u8>> = [
        &b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n"[..],
        b"GET /index.php?a=1&b[]=2 HTTP/1.0\r\nHost: a\r\nCookie: x=1; y=2\r\nConnection: keep-alive\r\n\r\nGET /two HTTP/1.1\r\nHost: a\r\n\r\n",
        b"POST /form.php HTTP/1.1\r\nHost: a\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: 11\r\n\r\na=1&b%5B%5D",
        b"POST /up.php HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\nExpect: 100-continue\r\n\r\n5\r\nhello\r\n6;ext=1\r\n world\r\n0\r\nTrailer: x\r\n\r\n",
        b"PUT /x HTTP/1.1\r\nHost: a\r\nContent-Length: 3\r\nContent-Length: 3\r\n\r\nabc",
        b"\r\n\r\nOPTIONS * HTTP/1.1\r\nHost: a\r\nX-Folded: a\r\n b\r\n\r\n",
        b"POST / HTTP/1.1\r\nTransfer-Encoding: gzip, chunked\r\n\r\nffffffffffffffff\r\nab\r\n",
    ]
    .iter()
    .map(|seed_bytes| seed_bytes.to_vec())
    .collect();
    run_fuzz_target("http", 3, &seed_items, |input_bytes| {
        for http_flavor in [HttpFlavor::BuiltinServer, HttpFlavor::ProductionServer] {
            let request_limit = HttpRequestLimit {
                max_head_size: 2048,
                max_header_count: 20,
                max_body_size: 8192,
            };
            let mut connection_reader = input_bytes;
            // Pipelined requests, until one fails or the input ends.
            for _ in 0..64 {
                match read_http_request(
                    &mut connection_reader,
                    http_flavor,
                    &request_limit,
                    &mut || {},
                ) {
                    Ok(Some(_)) => {}
                    _ => break,
                }
            }
        }
    });
}

#[test]
fn fuzz_form_data() {
    let seed_items: Vec<Vec<u8>> = [
        &b"a=1&b=2&c[]=3&c[]=4&d[x][y]=5"[..],
        b"a[b][c][d][e][f][g]=1&a[=2&a]=3&[]=4&=5&&&",
        b"%5B%5D=1&a%00b=2&a+b=3&a.b=4&__Host-x=5&__Secure-y[z]=6",
        b"a[ b ]=1&a[b=2&a[b][c=3&a[][]=4&a[x]y=5",
        b"x=%zz%2&y=%41%42+%2B",
    ]
    .iter()
    .map(|seed_bytes| seed_bytes.to_vec())
    .collect();
    run_fuzz_target("form", 4, &seed_items, |input_bytes| {
        // The limits come from the input's first bytes.
        let (setting_bytes, form_bytes) = input_bytes.split_at(input_bytes.len().min(2));
        let max_input_vars = usize::from(setting_bytes.first().copied().unwrap_or(0)) * 8;
        let variable_registration = VariableRegistration {
            max_nesting_level: usize::from(setting_bytes.get(1).copied().unwrap_or(64) % 70),
            is_keeping_first: setting_bytes
                .first()
                .is_some_and(|setting_byte| setting_byte & 1 == 1),
        };
        for (separator_bytes, is_post_body) in [(&b"&"[..], true), (&b"&;"[..], false)] {
            let mut target_array = PhpArray::create_empty();
            let _ = parse_form_data(
                &mut target_array,
                form_bytes,
                separator_bytes,
                max_input_vars,
                is_post_body,
                &variable_registration,
            );
        }
        let mut cookie_array = PhpArray::create_empty();
        let _ = parse_cookie_header(
            &mut cookie_array,
            form_bytes,
            max_input_vars,
            variable_registration.max_nesting_level,
        );
    });
}

#[test]
fn fuzz_cookie_header() {
    let seed_items: Vec<Vec<u8>> = [
        &b"a=1; b=2;c=3"[..],
        b" a[b]=1;a[c]=2; a[b]=3 ;=4;;=; x",
        b"__Host-a=1; __Secure-b[c]=2; a%5Bb%5D=3; a+b=%2B%zz",
    ]
    .iter()
    .map(|seed_bytes| seed_bytes.to_vec())
    .collect();
    run_fuzz_target("cookie", 5, &seed_items, |input_bytes| {
        let mut cookie_array = PhpArray::create_empty();
        let _ = parse_cookie_header(&mut cookie_array, input_bytes, 1000, 64);
    });
}

#[test]
fn fuzz_multipart_body() {
    let seed_items: Vec<Vec<u8>> = [
        &b"multipart/form-data; boundary=XyZ\n--XyZ\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--XyZ\r\nContent-Disposition: form-data; name=\"f[]\"; filename=\"x.txt\"\r\nContent-Type: text/plain\r\n\r\nhello\r\n--XyZ\r\nContent-Disposition: form-data; name=\"MAX_FILE_SIZE\"\r\n\r\n3\r\n--XyZ--\r\n"[..],
        b"multipart/form-data; boundary=\"a b\"\n--a b\r\nContent-Disposition: form-data; name=\"x[y][z]\"\r\n\r\nv\r\n--a b\r\nContent-Disposition: form-data; name=\"f[a\"; filename=\"\"\r\n\r\n\r\n--a b--",
        b"multipart/form-data; boundary=-\n---\r\nContent-Disposition: form-data; name=a; filename=\"C:\\\\dir\\\\f.txt\"\r\nContent-Disposition: x\r\n\r\ndata\r\n---\r\n\r\n---\r\nbroken\r\n---",
    ]
    .iter()
    .map(|seed_bytes| seed_bytes.to_vec())
    .collect();
    run_fuzz_target("multipart", 6, &seed_items, |input_bytes| {
        // The content type, a line break, then the body.
        let line_end = input_bytes
            .iter()
            .position(|input_byte| *input_byte == b'\n')
            .unwrap_or(input_bytes.len());
        let content_type = &input_bytes[..line_end];
        let body_bytes = input_bytes.get(line_end + 1..).unwrap_or_default();
        let Ok(boundary_bytes) = read_boundary_parameter(content_type) else {
            return;
        };
        for is_stopping_at_error in [false, true] {
            let multipart_limit = MultipartLimit {
                is_upload_on: true,
                upload_max_filesize: 64,
                max_file_uploads: 3,
                max_multipart_body_parts: -1,
                max_input_vars: 8,
                variable_registration: VariableRegistration::default(),
            };
            let mut post_array = PhpArray::create_empty();
            let _ = read_multipart_form(
                &mut post_array,
                body_bytes,
                &boundary_bytes,
                &multipart_limit,
                is_stopping_at_error,
            );
        }
    });
}

/// A connection over a byte slice: what is written back is dropped.
struct FuzzStream<'input> {
    input_bytes: &'input [u8],
}

impl<'input> FuzzStream<'input> {
    fn create_stream(input_bytes: &'input [u8]) -> Self {
        Self { input_bytes }
    }
}

impl Read for FuzzStream<'_> {
    fn read(&mut self, buffer_bytes: &mut [u8]) -> std::io::Result<usize> {
        self.input_bytes.read(buffer_bytes)
    }
}

impl Write for FuzzStream<'_> {
    fn write(&mut self, written_bytes: &[u8]) -> std::io::Result<usize> {
        Ok(written_bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl ReadPacing for FuzzStream<'_> {}

/// SplitMix64: small, fast and the same everywhere.
struct SeededRandom {
    random_state: u64,
}

impl SeededRandom {
    fn create_random(seed_value: u64) -> Self {
        Self {
            random_state: seed_value,
        }
    }

    fn generate_number(&mut self) -> u64 {
        self.random_state = self.random_state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed_value = self.random_state;
        mixed_value = (mixed_value ^ (mixed_value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed_value = (mixed_value ^ (mixed_value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed_value ^ (mixed_value >> 31)
    }

    /// A number below `upper_bound` (which must not be 0).
    fn generate_below(&mut self, upper_bound: usize) -> usize {
        (self.generate_number() % upper_bound as u64) as usize
    }
}

/// The bytes the mutations like to put in: separators, brackets, line
/// breaks, length-field extremes.
const INTERESTING_BYTE_ITEMS: &[u8] = &[
    0, 1, 7, 8, 0x7f, 0x80, 0xff, b'\r', b'\n', b' ', b'\t', b'[', b']', b'=', b'&', b';', b'%',
    b'+', b':', b'"', b'-', b'0', b'9', b'f',
];
const INTERESTING_TEXT_ITEMS: &[&[u8]] = &[
    b"\r\n",
    b"\r\n\r\n",
    b"[]",
    b"[a]",
    b"%00",
    b"%5B",
    b"Content-Length: 99999999999999999999\r\n",
    b"Transfer-Encoding: chunked\r\n",
    b"ffffffffffffffff\r\n",
    b"7fffffff",
    b"\xff\xff\xff\xff",
    b"\x7f\xff\xff\xff",
    b"; filename=\"",
    b"Content-Disposition: form-data; name=\"",
    b"__Host-",
];

/// One random change to `input_bytes`.
fn mutate_bytes(
    seeded_random: &mut SeededRandom,
    input_bytes: &mut Vec<u8>,
    seed_items: &[Vec<u8>],
) {
    let input_size = input_bytes.len();
    match seeded_random.generate_below(10) {
        // Flip a bit.
        0 if input_size > 0 => {
            let byte_index = seeded_random.generate_below(input_size);
            input_bytes[byte_index] ^= 1 << seeded_random.generate_below(8);
        }
        // Replace a byte with an interesting one.
        1 if input_size > 0 => {
            let byte_index = seeded_random.generate_below(input_size);
            input_bytes[byte_index] =
                INTERESTING_BYTE_ITEMS[seeded_random.generate_below(INTERESTING_BYTE_ITEMS.len())];
        }
        // Insert an interesting piece of text.
        2 => {
            let byte_index = seeded_random.generate_below(input_size + 1);
            let text_bytes =
                INTERESTING_TEXT_ITEMS[seeded_random.generate_below(INTERESTING_TEXT_ITEMS.len())];
            input_bytes.splice(byte_index..byte_index, text_bytes.iter().copied());
        }
        // Cut a piece out.
        3 if input_size > 0 => {
            let start_index = seeded_random.generate_below(input_size);
            let end_index = (start_index + 1 + seeded_random.generate_below(32)).min(input_size);
            input_bytes.drain(start_index..end_index);
        }
        // Repeat a piece.
        4 if input_size > 0 => {
            let start_index = seeded_random.generate_below(input_size);
            let end_index = (start_index + 1 + seeded_random.generate_below(64)).min(input_size);
            let piece_bytes = input_bytes[start_index..end_index].to_vec();
            let repeat_count = 1 + seeded_random.generate_below(16);
            for _ in 0..repeat_count {
                input_bytes.splice(end_index..end_index, piece_bytes.iter().copied());
            }
        }
        // Cut the input short.
        5 if input_size > 0 => {
            input_bytes.truncate(seeded_random.generate_below(input_size));
        }
        // Put in a piece of another seed.
        6 if !seed_items.is_empty() => {
            let other_bytes = &seed_items[seeded_random.generate_below(seed_items.len())];
            if !other_bytes.is_empty() {
                let start_index = seeded_random.generate_below(other_bytes.len());
                let end_index =
                    (start_index + 1 + seeded_random.generate_below(128)).min(other_bytes.len());
                let byte_index = seeded_random.generate_below(input_size + 1);
                input_bytes.splice(
                    byte_index..byte_index,
                    other_bytes[start_index..end_index].iter().copied(),
                );
            }
        }
        // Random bytes.
        7 => {
            let byte_index = seeded_random.generate_below(input_size + 1);
            let random_count = 1 + seeded_random.generate_below(16);
            let random_bytes: Vec<u8> = (0..random_count)
                .map(|_| seeded_random.generate_number() as u8)
                .collect();
            input_bytes.splice(byte_index..byte_index, random_bytes);
        }
        // A 16-bit or 32-bit field at its extremes (record lengths,
        // parameter lengths).
        8 if input_size >= 4 => {
            let byte_index = seeded_random.generate_below(input_size - 3);
            let field_value: u32 = match seeded_random.generate_below(4) {
                0 => 0,
                1 => 0xffff_ffff,
                2 => 0x8000_0000 | seeded_random.generate_number() as u32 & 0x7fff_ffff,
                _ => seeded_random.generate_number() as u32,
            };
            input_bytes[byte_index..byte_index + 4].copy_from_slice(&field_value.to_be_bytes());
        }
        // A byte nudged by a little.
        _ if input_size > 0 => {
            let byte_index = seeded_random.generate_below(input_size);
            let nudge_value = seeded_random.generate_below(9) as u8;
            input_bytes[byte_index] = input_bytes[byte_index]
                .wrapping_add(nudge_value)
                .wrapping_sub(4);
        }
        _ => input_bytes.push(seeded_random.generate_number() as u8),
    }
    input_bytes.truncate(MAX_INPUT_SIZE);
}

/// What the watchdog thread watches: when the current input started, and
/// the input itself (to print it if it hangs).
struct WatchState {
    start_time: Mutex<Option<(Instant, Vec<u8>)>>,
}

/// Runs the corpus files for `target_name`, then the seeds, then
/// `NPHP_FUZZ_ITERATIONS` mutated inputs, each through `run_input`.
fn run_fuzz_target(
    target_name: &str,
    target_number: u64,
    seed_items: &[Vec<u8>],
    run_input: impl Fn(&[u8]),
) {
    let iteration_count: u64 = std::env::var("NPHP_FUZZ_ITERATIONS")
        .ok()
        .and_then(|count_text| count_text.parse().ok())
        .unwrap_or(2000);
    let first_seed: u64 = std::env::var("NPHP_FUZZ_SEED")
        .ok()
        .and_then(|seed_text| seed_text.parse().ok())
        .unwrap_or(0x6e70_6870);
    let watch_state = Arc::new(WatchState {
        start_time: Mutex::new(None),
    });
    let finished_flag = Arc::new(AtomicU64::new(0));
    let watchdog_thread = {
        let watch_state = Arc::clone(&watch_state);
        let finished_flag = Arc::clone(&finished_flag);
        let target_name = target_name.to_string();
        std::thread::spawn(move || {
            while finished_flag.load(Ordering::Relaxed) == 0 {
                std::thread::sleep(Duration::from_millis(200));
                let start_time = watch_state.start_time.lock().unwrap();
                if let Some((input_start, input_bytes)) = start_time.as_ref()
                    && input_start.elapsed() > MAX_INPUT_DURATION
                {
                    eprintln!(
                        "fuzz target {target_name}: an input took over {MAX_INPUT_DURATION:?} (a hang): {}",
                        encode_hex(input_bytes)
                    );
                    std::process::abort();
                }
            }
        })
    };
    let check_input = |input_bytes: &[u8], input_label: &str| {
        *watch_state.start_time.lock().unwrap() = Some((Instant::now(), input_bytes.to_vec()));
        LARGEST_ALLOCATION_SIZE.with(|largest_size| largest_size.set(0));
        let run_result = catch_unwind(AssertUnwindSafe(|| run_input(input_bytes)));
        let largest_size = LARGEST_ALLOCATION_SIZE.with(Cell::get);
        *watch_state.start_time.lock().unwrap() = None;
        assert!(
            run_result.is_ok(),
            "fuzz target {target_name}: {input_label} panicked: {}",
            encode_hex(input_bytes)
        );
        assert!(
            largest_size <= MAX_ALLOCATION_SIZE,
            "fuzz target {target_name}: {input_label} allocated {largest_size} bytes at once: {}",
            encode_hex(input_bytes)
        );
    };
    // The regression inputs first.
    let corpus_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fuzz_corpus");
    let mut corpus_items: Vec<_> = std::fs::read_dir(&corpus_dir)
        .map(|dir_entries| {
            dir_entries
                .filter_map(Result::ok)
                .map(|dir_entry| dir_entry.path())
                .filter(|entry_path| {
                    entry_path
                        .file_name()
                        .and_then(|file_name| file_name.to_str())
                        .is_some_and(|file_name| file_name.starts_with(&format!("{target_name}-")))
                })
                .collect()
        })
        .unwrap_or_default();
    corpus_items.sort();
    for corpus_path in &corpus_items {
        let input_bytes = std::fs::read(corpus_path).unwrap();
        check_input(&input_bytes, &corpus_path.display().to_string());
    }
    for seed_bytes in seed_items {
        check_input(seed_bytes, "a seed");
    }
    let mut seeded_random = SeededRandom::create_random(first_seed.wrapping_add(target_number));
    let mut input_bytes = Vec::new();
    for iteration_index in 0..iteration_count {
        // Each input is a seed with a few changes, or (sometimes) the last
        // input changed again, so changes pile up.
        if input_bytes.is_empty() || seeded_random.generate_below(4) != 0 {
            input_bytes = seed_items[seeded_random.generate_below(seed_items.len())].clone();
        }
        let mutation_count = 1 + seeded_random.generate_below(8);
        for _ in 0..mutation_count {
            mutate_bytes(&mut seeded_random, &mut input_bytes, seed_items);
        }
        check_input(&input_bytes, &format!("input {iteration_index}"));
    }
    finished_flag.store(1, Ordering::Relaxed);
    watchdog_thread.join().unwrap();
    eprintln!(
        "fuzz target {target_name}: {} corpus files, {} seeds, {iteration_count} inputs",
        corpus_items.len(),
        seed_items.len()
    );
}

/// FastCGI requests: the parameters a web server sends, with bodies.
fn create_fastcgi_seed_items() -> Vec<Vec<u8>> {
    let mut seed_items = Vec::new();
    for (keep_flag, body_bytes) in [
        (0u8, &b""[..]),
        (FCGI_KEEP_CONN, &b"a=1&b[]=2"[..]),
        (
            0,
            &b"--XyZ\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--XyZ--\r\n"[..],
        ),
    ] {
        let mut request_bytes = Vec::new();
        append_record(
            &mut request_bytes,
            FCGI_BEGIN_REQUEST,
            1,
            &[0, 1, keep_flag, 0, 0, 0, 0, 0],
        );
        // The parameters in two records (each holds whole pairs, as
        // php-src reads each record on its own).
        let mut first_bytes = Vec::new();
        let mut second_bytes = Vec::new();
        for (entry_index, (entry_name, entry_value)) in
            create_parameter_items().into_iter().enumerate()
        {
            let parameter_bytes = if entry_index < 5 {
                &mut first_bytes
            } else {
                &mut second_bytes
            };
            append_name_value(parameter_bytes, entry_name, entry_value);
        }
        let length_text = body_bytes.len().to_string();
        append_name_value(&mut second_bytes, b"CONTENT_LENGTH", length_text.as_bytes());
        append_record(&mut request_bytes, FCGI_PARAMS, 1, &first_bytes);
        append_record(&mut request_bytes, FCGI_PARAMS, 1, &second_bytes);
        append_record(&mut request_bytes, FCGI_PARAMS, 1, b"");
        if !body_bytes.is_empty() {
            append_record(&mut request_bytes, FCGI_STDIN, 1, body_bytes);
        }
        append_record(&mut request_bytes, FCGI_STDIN, 1, b"");
        seed_items.push(request_bytes);
    }
    // FCGI_GET_VALUES, then a request.
    let mut values_bytes = Vec::new();
    let mut query_bytes = Vec::new();
    append_name_value(&mut query_bytes, b"FCGI_MAX_CONNS", b"");
    append_name_value(&mut query_bytes, b"FCGI_MPXS_CONNS", b"");
    append_record(&mut values_bytes, FCGI_GET_VALUES, 0, &query_bytes);
    values_bytes.extend_from_slice(&seed_items[0]);
    seed_items.push(values_bytes);
    // Two requests on one kept connection.
    let mut kept_bytes = seed_items[1].clone();
    kept_bytes.extend_from_slice(&seed_items[1]);
    seed_items.push(kept_bytes);
    seed_items
}

fn create_parameter_items() -> Vec<(&'static [u8], &'static [u8])> {
    vec![
        (b"SCRIPT_FILENAME", b"/nonexistent/fuzz/index.php"),
        (b"SCRIPT_NAME", b"/index.php"),
        (b"REQUEST_URI", b"/index.php/a/b?x=1"),
        (b"PATH_INFO", b"/a/b"),
        (b"QUERY_STRING", b"x=1&y[]=2"),
        (b"REQUEST_METHOD", b"POST"),
        (b"CONTENT_TYPE", b"multipart/form-data; boundary=XyZ"),
        (b"DOCUMENT_ROOT", b"/nonexistent/fuzz"),
        (b"HTTP_COOKIE", b"a=1; b[c]=2"),
        (b"SERVER_PROTOCOL", b"HTTP/1.1"),
        (b"HTTP_HOST", b"localhost"),
    ]
}

fn encode_hex(input_bytes: &[u8]) -> String {
    input_bytes
        .iter()
        .map(|input_byte| format!("{input_byte:02x}"))
        .collect()
}
