//! The comparison's `script-web.php` on a web server (epic 12, story 7): `nphp serve <folder>` in
//! interpreter mode and `./program --http|--fastcgi [host:]port` in
//! compiler mode must give the same answers, over plain HTTP, over
//! FastCGI, and behind nginx and Apache when they are installed. Compiled
//! programs run on Linux on x86-64 only, so these tests do too.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;
use common::RunLimit;

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::{Duration, Instant};

const HTTP_OK_HEAD: &str =
    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=UTF-8\r\nConnection: close\r\n\r\n";
const CGI_OK_HEAD: &str = "Status: 200 OK\r\nContent-Type: text/html; charset=UTF-8\r\n\r\n";

/// A server process, stopped when the test ends.
struct RunningServer {
    server_process: Child,
    server_port: u16,
    /// What the server writes of its own errors.
    error_path: PathBuf,
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        // Why a test fails is often what its server says of its own end.
        if std::thread::panicking() {
            eprintln!(
                "the server on {}: {:?}; it wrote: {}",
                self.server_port,
                self.server_process.try_wait(),
                std::fs::read_to_string(&self.error_path).unwrap_or_default()
            );
        }
        // SIGTERM first, so a web server stops its own children.
        let _ = Command::new("kill")
            .arg(self.server_process.id().to_string())
            .status();
        let start_time = Instant::now();
        while start_time.elapsed() < Duration::from_secs(5) {
            if let Ok(Some(_)) = self.server_process.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.server_process.kill();
        let _ = self.server_process.wait();
    }
}

#[derive(Clone, Copy, Debug)]
enum ServeMode {
    Interpreter,
    Compiled,
}

const BOTH_MODES: [ServeMode; 2] = [ServeMode::Interpreter, ServeMode::Compiled];

fn create_test_folder(test_name: &str) -> PathBuf {
    let test_folder =
        std::env::temp_dir().join(format!("nphp-serve-{}-{test_name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&test_folder);
    std::fs::create_dir_all(&test_folder).expect("test folder");
    test_folder
}

/// A folder with `script-web.php` as its `index.php`, and its view, so a
/// test can change the files.
fn copy_web_script(test_name: &str) -> PathBuf {
    let test_folder = create_test_folder(test_name);
    let source_folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../comparison");
    for (source_name, file_name) in [("script-web.php", "index.php"), ("view.php", "view.php")] {
        std::fs::copy(source_folder.join(source_name), test_folder.join(file_name))
            .expect("the script's file");
    }
    test_folder
}

/// A free port no other test of this run takes: tests run at the same
/// time, so each takes the next one from a counter. The ports are below
/// Linux's ephemeral ones (32768 and up by default), so a client socket
/// of another test never takes one before its server listens on it. Test
/// programs that run side by side start 64 ports apart.
fn find_free_port() -> u16 {
    static NEXT_PORT: AtomicU16 = AtomicU16::new(0);
    let _ = NEXT_PORT.compare_exchange(
        0,
        10_000 + (std::process::id() % 340 * 64) as u16,
        Ordering::SeqCst,
        Ordering::SeqCst,
    );
    loop {
        let port_number = NEXT_PORT.fetch_add(1, Ordering::SeqCst);
        if TcpListener::bind(("127.0.0.1", port_number)).is_ok() {
            return port_number;
        }
    }
}

fn compile_index(script_folder: &Path) -> PathBuf {
    let program_path = script_folder.join("index");
    let compile_output = Command::new(env!("CARGO_BIN_EXE_nphp"))
        // No ini file of the machine: the tests set what they read.
        .env_remove("PHPRC")
        .env_remove("PHP_INI_SCAN_DIR")
        .current_dir(script_folder)
        .args(["compile", "index.php", "-o", "index"])
        .output_within_limit()
        .expect("nphp runs");
    assert_eq!(
        compile_output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&compile_output.stderr)
    );
    program_path
}

/// Starts the folder's server, in `serve_mode`, with `protocol_option`
/// (`--http` or `--fastcgi`), and waits until it takes connections. A
/// server whose port another program took first is started again on the
/// next one: the test would talk to that other program.
fn start_server(
    script_folder: &Path,
    serve_mode: ServeMode,
    protocol_option: &str,
) -> RunningServer {
    let compiled_path = match serve_mode {
        ServeMode::Interpreter => None,
        ServeMode::Compiled => Some(compile_index(script_folder)),
    };
    let error_path = script_folder.with_extension("log");
    for _ in 0..20 {
        let server_port = find_free_port();
        let mut server_command = match &compiled_path {
            None => {
                let mut server_command = Command::new(env!("CARGO_BIN_EXE_nphp"));
                server_command
                    .env_remove("PHPRC")
                    .env_remove("PHP_INI_SCAN_DIR");
                server_command.arg("serve").arg(script_folder);
                server_command
            }
            Some(program_path) => Command::new(program_path),
        };
        let error_file = std::fs::File::create(&error_path).expect("a file for its errors");
        let server_process = server_command
            .args([protocol_option, &format!("127.0.0.1:{server_port}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(error_file)
            .spawn()
            .expect("the server starts");
        let mut running_server = RunningServer {
            server_process,
            server_port,
            error_path: error_path.clone(),
        };
        if wait_for_serving(&mut running_server) {
            wait_for_port(server_port);
            return running_server;
        }
    }
    panic!("no port is free");
}

/// Waits until the server says that it has its port: `false` when it
/// ended because another program has it.
fn wait_for_serving(running_server: &mut RunningServer) -> bool {
    let start_time = Instant::now();
    loop {
        let has_ended = running_server
            .server_process
            .try_wait()
            .expect("a process of the test's own")
            .is_some();
        let error_text = std::fs::read_to_string(&running_server.error_path).unwrap_or_default();
        if error_text.contains("nphp: serving ") {
            return true;
        }
        if has_ended {
            assert!(error_text.contains("cannot serve on"), "{error_text}");
            return false;
        }
        assert!(
            start_time.elapsed() < Duration::from_secs(10),
            "the server doesn't start: {error_text}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wait_for_port(server_port: u16) {
    let start_time = Instant::now();
    while TcpStream::connect(("127.0.0.1", server_port)).is_err() {
        assert!(
            start_time.elapsed() < Duration::from_secs(10),
            "nothing listens on {server_port}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Connects, trying again a few times when the connection is refused
/// or reset although the server listens (it waits for it first): on
/// loopback, a new connection that meets the state an old one left on
/// the same ports (TIME_WAIT) can be turned away; the server is not at
/// fault.
fn connect_server(server_port: u16) -> TcpStream {
    let mut attempt_count = 0;
    let tcp_stream = loop {
        match TcpStream::connect(("127.0.0.1", server_port)) {
            Ok(tcp_stream) => break tcp_stream,
            Err(connect_error)
                if matches!(
                    connect_error.kind(),
                    std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::ConnectionReset
                ) && attempt_count < 10 =>
            {
                attempt_count += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(connect_error) => panic!("connects to {server_port}: {connect_error}"),
        }
    };
    tcp_stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .expect("a timeout");
    tcp_stream
}

/// Sends `request_bytes`, closes the sending side (so a cut-off request
/// ends at once), and gives everything the server answers.
fn send_raw_request(server_port: u16, request_bytes: &[u8]) -> Vec<u8> {
    let mut tcp_stream = connect_server(server_port);
    tcp_stream.write_all(request_bytes).expect("sends");
    let _ = tcp_stream.shutdown(Shutdown::Write);
    let mut answer_bytes = Vec::new();
    let _ = tcp_stream.read_to_end(&mut answer_bytes);
    answer_bytes
}

/// A GET request (HTTP/1.0, so no web server sends the body in chunks),
/// the connection kept open until the answer ends: nginx
/// takes a client that closes its side as gone.
fn send_http_get(server_port: u16, request_target: &str) -> String {
    let request_text =
        format!("GET {request_target} HTTP/1.0\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    let mut tcp_stream = connect_server(server_port);
    tcp_stream
        .write_all(request_text.as_bytes())
        .expect("sends");
    let mut answer_bytes = Vec::new();
    let _ = tcp_stream.read_to_end(&mut answer_bytes);
    String::from_utf8_lossy(&answer_bytes).into_owned()
}

/// Checks the page of `script-web.php`, `<strong> Value is N1` with N from 2 to 200;
/// gives N.
fn check_script_two_body(body_text: &str) -> i64 {
    let number_text = body_text
        .strip_prefix("<strong> Value is ")
        .and_then(|rest_text| rest_text.strip_suffix('1'))
        .unwrap_or_else(|| panic!("not the script's page: {body_text:?}"));
    let sum_value: i64 = number_text
        .parse()
        .unwrap_or_else(|_| panic!("not a number: {body_text:?}"));
    assert!((2..=200).contains(&sum_value), "{body_text:?}");
    sum_value
}

fn check_http_page(answer_text: &str) -> i64 {
    let body_text = answer_text
        .strip_prefix(HTTP_OK_HEAD)
        .unwrap_or_else(|| panic!("not a 200 answer: {answer_text:?}"));
    check_script_two_body(body_text)
}

fn find_status_line(answer_text: &str) -> &str {
    answer_text.split("\r\n").next().unwrap_or_default()
}

#[test]
fn serve_script_two_over_http() {
    for serve_mode in BOTH_MODES {
        let script_folder = copy_web_script(&format!("http-{serve_mode:?}"));
        let running_server = start_server(&script_folder, serve_mode, "--http");
        let sum_items: Vec<i64> = (0..20)
            .map(|_| check_http_page(&send_http_get(running_server.server_port, "/")))
            .collect();
        check_http_page(&send_http_get(running_server.server_port, "/index.php"));
        check_http_page(&send_http_get(
            running_server.server_port,
            "/index.php?a=1&b=2",
        ));
        assert!(
            sum_items.iter().any(|&sum_value| sum_value != sum_items[0]),
            "{serve_mode:?}: every request gave the same number: {sum_items:?}"
        );
    }
}

#[test]
fn answer_http_errors() {
    for serve_mode in BOTH_MODES {
        let script_folder = copy_web_script(&format!("http-errors-{serve_mode:?}"));
        std::fs::write(script_folder.join("notes.txt"), "not a script").expect("a file");
        let running_server = start_server(&script_folder, serve_mode, "--http");
        let server_port = running_server.server_port;
        for missing_target in [
            "/missing.php",
            "/notes.txt",
            "/a/index.php",
            "/..%2Findex.php",
        ] {
            // PHP-FPM's answer for a missing script, byte for byte.
            let answer_text = send_http_get(server_port, missing_target);
            assert_eq!(
                answer_text,
                "HTTP/1.1 404 Not Found\r\nContent-Type: text/html; charset=UTF-8\r\n\
                 Connection: close\r\n\r\nFile not found.\n",
                "{serve_mode:?} {missing_target}"
            );
        }
        // view.php alone reads $sum before it has a value: PHP's warning,
        // in the page (display_errors is on), and the page goes on.
        let answer_text = send_http_get(server_port, "/view.php");
        assert_eq!(
            find_status_line(&answer_text),
            "HTTP/1.1 200 OK",
            "{serve_mode:?}: {answer_text:?}"
        );
        assert!(
            answer_text.ends_with("/view.php on line 1\n")
                && answer_text
                    .contains("\r\n\r\n<strong> Value is \nWarning: Undefined variable $sum in "),
            "{serve_mode:?}: {answer_text:?}"
        );
        let post_answer = send_raw_request(
            server_port,
            b"POST / HTTP/1.1\r\nContent-Length: 3\r\n\r\na=1",
        );
        assert_eq!(
            find_status_line(&String::from_utf8_lossy(&post_answer)),
            "HTTP/1.1 405 Method Not Allowed",
            "{serve_mode:?}"
        );
        let mut long_head = b"GET / HTTP/1.1\r\n".to_vec();
        long_head.extend(std::iter::repeat_n(b'x', 20_000));
        for bad_request in [
            &b"garbage\r\n\r\n"[..],
            b"GET  / HTTP/1.1\r\n\r\n",
            b"GET / HTTP/1.1 x\r\n\r\n",
            b"GET index.php HTTP/1.1\r\n\r\n",
            b"GET / SPDY/3\r\n\r\n",
            // Cut off before the blank line.
            b"GET / HTTP/1.1\r\nHost: localhost\r\n",
            b"",
            &long_head,
        ] {
            let answer_text =
                String::from_utf8_lossy(&send_raw_request(server_port, bad_request)).into_owned();
            assert_eq!(
                find_status_line(&answer_text),
                "HTTP/1.1 400 Bad Request",
                "{serve_mode:?} {:?}",
                String::from_utf8_lossy(&bad_request[..bad_request.len().min(40)])
            );
        }
        // The server still answers after all that.
        check_http_page(&send_http_get(server_port, "/"));
    }
}

#[test]
fn answer_concurrent_requests() {
    for serve_mode in BOTH_MODES {
        let script_folder = copy_web_script(&format!("concurrent-{serve_mode:?}"));
        let running_server = start_server(&script_folder, serve_mode, "--http");
        let server_port = running_server.server_port;
        // A client that sends nothing holds only its own connection.
        let _silent_stream = connect_server(server_port);
        let thread_items: Vec<_> = (0..32)
            .map(|_| {
                std::thread::spawn(move || {
                    for _ in 0..5 {
                        check_http_page(&send_http_get(server_port, "/"));
                    }
                })
            })
            .collect();
        for thread_item in thread_items {
            thread_item.join().expect("every answer is right");
        }
    }
}

/// The script of [`give_back_shared_arrays`]: it copies, changes and drops
/// the texts and arrays written in its code, which its workers share or
/// prepared once, and prints a sum of what it saw.
const SHARED_ARRAYS_TEXT: &str = r#"<?php
$label_items = ['first' => 'alpha', 'second' => 'beta', 'inner' => [1, 2, ['deep' => 'gamma']]];
$number_items = [3, 1, 4, 1, 5, 9, 2, 6];
$long_text = 'a text that is written in the code, longer than a short one';
function change_items($given_items, $turn_index)
{
    $given_items['inner'][2]['deep'] .= $turn_index;
    $given_items[] = $given_items['inner'];
    return $given_items;
}
$total_count = 0;
for ($turn_index = 0; $turn_index < 20; $turn_index++) {
    $copied_items = $label_items;
    $changed_items = change_items($copied_items, $turn_index);
    $copied_items = [...$number_items, $long_text];
    $copied_items[0] += $turn_index;
    $changed_text = $long_text;
    $changed_text[0] = 'A';
    $total_count += count($changed_items) + $copied_items[0] + count($copied_items);
    if ($changed_text !== 'A text that is written in the code, longer than a short one'
        || $label_items['inner'][2]['deep'] !== 'gamma' || $number_items[0] !== 3 || $long_text[0] !== 'a') {
        echo 'changed';
    }
    extract($label_items);
    $second = null;
    unset($copied_items, $changed_items);
}
echo $total_count, $first, $label_items['second'], count($number_items), $long_text;
"#;

/// The most the system's allocator takes for the server's threads after
/// the first 1,000 requests, in KiB: a few pages for each. Losing 80 bytes
/// at each request is more.
const THREAD_MEMORY: u64 = 512;

/// 10,000 requests, 16 at a time, to a script that works on the texts and
/// arrays written in its code: every answer is PHP's, and the server holds
/// no more memory at the end than after the first 1,000: 5% more at most,
/// and what the system's allocator keeps for each thread, which it takes
/// once; 5% at most, with nothing for that, over the second half.
#[test]
fn give_back_shared_arrays() {
    // What PHP 8.5 prints: 20 turns of 4 elements, 3 and the turn, 9
    // elements.
    let turn_total = 20 * (4 + 3 + 9) + 190;
    let expected_body = format!(
        "{turn_total}alphabeta8a text that is written in the code, longer than a short one"
    );
    for serve_mode in BOTH_MODES {
        let script_folder = create_test_folder(&format!("shared-{serve_mode:?}"));
        std::fs::write(script_folder.join("index.php"), SHARED_ARRAYS_TEXT).expect("a script");
        let running_server = start_server(&script_folder, serve_mode, "--http");
        let server_port = running_server.server_port;
        let send_requests = |request_count: usize| {
            std::thread::scope(|thread_scope| {
                for _ in 0..16 {
                    thread_scope.spawn(|| {
                        for _ in 0..request_count / 16 {
                            let answer_text = send_http_get(server_port, "/");
                            let body_text = answer_text.split("\r\n\r\n").nth(1);
                            assert_eq!(body_text, Some(expected_body.as_str()), "{serve_mode:?}");
                        }
                    });
                }
            });
        };
        let server_id = running_server.server_process.id();
        send_requests(1_008);
        let [first_memory, first_private] = read_held_memory(server_id);
        send_requests(4_000);
        let [middle_memory, middle_private] = read_held_memory(server_id);
        send_requests(4_992);
        let [last_memory, last_private] = read_held_memory(server_id);
        assert!(first_memory > 0, "{serve_mode:?}: the server runs");
        let memory_text = format!(
            "{serve_mode:?}: {first_memory}, {middle_memory}, then {last_memory} KiB of its own; \
             with the pages of its file that it alone has, {first_private}, {middle_private}, \
             then {last_private} KiB"
        );
        assert!(
            last_memory * 100 <= first_memory * 105 + 100 * THREAD_MEMORY,
            "{memory_text}"
        );
        assert!(last_memory * 100 <= middle_memory * 105, "{memory_text}");
    }
}

/// The memory a process holds now and that of the processes it started,
/// in KiB: first what it asked for and wrote to (`Anonymous`), which is
/// what a server that gives nothing back would grow by; then all that
/// Linux counts as its alone (`Private_*`), for the message. The second
/// has the pages of the server's own file too: in CI some 2,000 KiB of
/// them came into its memory after the first 1,000 requests, though the
/// server asked for none.
fn read_held_memory(process_id: u32) -> [u64; 2] {
    let started_items =
        std::fs::read_to_string(format!("/proc/{process_id}/task/{process_id}/children"))
            .unwrap_or_default();
    // One that answered its request and ended meanwhile holds nothing.
    let rollup_text =
        std::fs::read_to_string(format!("/proc/{process_id}/smaps_rollup")).unwrap_or_default();
    let sum_lines = |line_start: &str| -> u64 {
        rollup_text
            .lines()
            .filter(|memory_line| memory_line.starts_with(line_start))
            .filter_map(|memory_line| memory_line.split_whitespace().nth(1)?.parse::<u64>().ok())
            .sum()
    };
    let mut held_memory = [sum_lines("Anonymous:"), sum_lines("Private_")];
    for started_id in started_items.split_whitespace() {
        if let Ok(started_id) = started_id.parse() {
            let [started_memory, started_private] = read_held_memory(started_id);
            held_memory[0] += started_memory;
            held_memory[1] += started_private;
        }
    }
    held_memory
}

/// Silent clients, more than there are workers, hold no worker: a
/// request still gets its answer at once.
#[test]
fn answer_beside_silent_clients() {
    for serve_mode in BOTH_MODES {
        let script_folder = copy_web_script(&format!("silent-{serve_mode:?}"));
        let running_server = start_server(&script_folder, serve_mode, "--http");
        let server_port = running_server.server_port;
        let silent_streams: Vec<TcpStream> = (0..40).map(|_| connect_server(server_port)).collect();
        // Every silent client is taken before the request.
        std::thread::sleep(Duration::from_millis(300));
        let start_time = Instant::now();
        for _ in 0..5 {
            check_http_page(&send_http_get(server_port, "/"));
        }
        assert!(
            start_time.elapsed() < Duration::from_secs(3),
            "{serve_mode:?}: {:?} behind silent clients",
            start_time.elapsed()
        );
        drop(silent_streams);
    }
}

/// A client that sends its request a byte at a time, slower than the
/// whole request may take, is cut off after READ_TIMEOUT_SECONDS (10).
#[test]
fn cut_off_slow_clients() {
    let thread_items: Vec<_> = BOTH_MODES
        .into_iter()
        .map(|serve_mode| {
            std::thread::spawn(move || {
                let script_folder = copy_web_script(&format!("slow-{serve_mode:?}"));
                let running_server = start_server(&script_folder, serve_mode, "--http");
                let mut tcp_stream = connect_server(running_server.server_port);
                let start_time = Instant::now();
                let request_bytes = b"GET / HTTP/1.1\r\nHost: localhost\r\nX-Slow: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\r\n\r\n";
                for &request_byte in request_bytes {
                    if tcp_stream.write_all(&[request_byte]).is_err() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(400));
                    if start_time.elapsed() > Duration::from_secs(16) {
                        break;
                    }
                }
                let mut answer_bytes = Vec::new();
                let _ = tcp_stream.read_to_end(&mut answer_bytes);
                let cut_time = start_time.elapsed();
                assert!(
                    cut_time > Duration::from_secs(9) && cut_time < Duration::from_secs(13),
                    "{serve_mode:?}: cut off after {cut_time:?}"
                );
                assert!(
                    !String::from_utf8_lossy(&answer_bytes).contains("200 OK"),
                    "{serve_mode:?}"
                );
            })
        })
        .collect();
    for thread_item in thread_items {
        thread_item.join().expect("both modes cut it off");
    }
}

#[test]
fn show_changes_by_mode() {
    for serve_mode in BOTH_MODES {
        let script_folder = copy_web_script(&format!("change-{serve_mode:?}"));
        let running_server = start_server(&script_folder, serve_mode, "--http");
        check_http_page(&send_http_get(running_server.server_port, "/"));
        std::fs::write(script_folder.join("view.php"), "<em>changed</em>").expect("a change");
        let answer_text = send_http_get(running_server.server_port, "/");
        match serve_mode {
            // Interpreter mode reads the files on every request.
            ServeMode::Interpreter => {
                assert_eq!(answer_text, format!("{HTTP_OK_HEAD}<em>changed</em>1"));
            }
            // A compiled program changes only when compiled again.
            ServeMode::Compiled => {
                check_http_page(&answer_text);
            }
        }
    }
}

/// A FastCGI record.
fn create_fastcgi_record(record_type: u8, request_id: u16, content_bytes: &[u8]) -> Vec<u8> {
    let padding_length = (8 - content_bytes.len() % 8) % 8;
    let mut record_bytes = vec![1, record_type];
    record_bytes.extend_from_slice(&request_id.to_be_bytes());
    record_bytes.extend_from_slice(&(content_bytes.len() as u16).to_be_bytes());
    record_bytes.extend_from_slice(&[padding_length as u8, 0]);
    record_bytes.extend_from_slice(content_bytes);
    record_bytes.resize(record_bytes.len() + padding_length, 0);
    record_bytes
}

fn encode_fastcgi_pair(pair_bytes: &mut Vec<u8>, pair_name: &[u8], pair_value: &[u8]) {
    for pair_length in [pair_name.len(), pair_value.len()] {
        if pair_length < 128 {
            pair_bytes.push(pair_length as u8);
        } else {
            pair_bytes.extend_from_slice(&(pair_length as u32 | 0x8000_0000).to_be_bytes());
        }
    }
    pair_bytes.extend_from_slice(pair_name);
    pair_bytes.extend_from_slice(pair_value);
}

/// A whole FastCGI request: BEGIN_REQUEST, PARAMS (split in two records
/// to check that they are joined), STDIN with `body_bytes`.
fn create_fastcgi_request(
    request_id: u16,
    keep_connection: bool,
    request_method: &str,
    script_name: &str,
    body_bytes: &[u8],
) -> Vec<u8> {
    let mut request_bytes = create_fastcgi_record(
        1,
        request_id,
        &[0, 1, u8::from(keep_connection), 0, 0, 0, 0, 0],
    );
    let mut pair_bytes = Vec::new();
    encode_fastcgi_pair(&mut pair_bytes, b"GATEWAY_INTERFACE", b"CGI/1.1");
    encode_fastcgi_pair(
        &mut pair_bytes,
        b"REQUEST_METHOD",
        request_method.as_bytes(),
    );
    encode_fastcgi_pair(&mut pair_bytes, b"QUERY_STRING", &[b'q'; 300]);
    encode_fastcgi_pair(&mut pair_bytes, b"SCRIPT_NAME", script_name.as_bytes());
    let (first_half, second_half) = pair_bytes.split_at(pair_bytes.len() / 2);
    request_bytes.extend(create_fastcgi_record(4, request_id, first_half));
    request_bytes.extend(create_fastcgi_record(4, request_id, second_half));
    request_bytes.extend(create_fastcgi_record(4, request_id, b""));
    if !body_bytes.is_empty() {
        request_bytes.extend(create_fastcgi_record(5, request_id, body_bytes));
    }
    request_bytes.extend(create_fastcgi_record(5, request_id, b""));
    request_bytes
}

/// Reads records up to the request's END_REQUEST; gives its STDOUT.
fn read_fastcgi_answer(tcp_stream: &mut TcpStream, request_id: u16) -> String {
    let mut stdout_bytes = Vec::new();
    let mut is_stdout_ended = false;
    loop {
        let mut header_bytes = [0u8; 8];
        tcp_stream.read_exact(&mut header_bytes).expect("a record");
        assert_eq!(header_bytes[0], 1);
        assert_eq!(
            u16::from_be_bytes([header_bytes[2], header_bytes[3]]),
            request_id
        );
        let content_length = usize::from(u16::from_be_bytes([header_bytes[4], header_bytes[5]]));
        let mut content_bytes = vec![0u8; content_length + usize::from(header_bytes[6])];
        tcp_stream
            .read_exact(&mut content_bytes)
            .expect("its content");
        content_bytes.truncate(content_length);
        match header_bytes[1] {
            6 if content_bytes.is_empty() => is_stdout_ended = true,
            6 => {
                assert!(!is_stdout_ended, "STDOUT after its end");
                stdout_bytes.extend_from_slice(&content_bytes);
            }
            3 => {
                assert!(is_stdout_ended, "END_REQUEST before the end of STDOUT");
                assert_eq!(content_bytes, [0; 8]);
                return String::from_utf8_lossy(&stdout_bytes).into_owned();
            }
            other_type => panic!("an unexpected record type {other_type}"),
        }
    }
}

fn check_cgi_page(answer_text: &str) -> i64 {
    let body_text = answer_text
        .strip_prefix(CGI_OK_HEAD)
        .unwrap_or_else(|| panic!("not a 200 answer: {answer_text:?}"));
    check_script_two_body(body_text)
}

#[test]
fn serve_script_two_over_fastcgi() {
    for serve_mode in BOTH_MODES {
        let script_folder = copy_web_script(&format!("fastcgi-{serve_mode:?}"));
        let running_server = start_server(&script_folder, serve_mode, "--fastcgi");
        // Several requests on one kept connection, each answered alone.
        let mut tcp_stream = connect_server(running_server.server_port);
        let mut sum_items = Vec::new();
        for request_id in 1..=10u16 {
            let request_bytes = create_fastcgi_request(request_id, true, "GET", "/index.php", b"");
            tcp_stream.write_all(&request_bytes).expect("sends");
            sum_items.push(check_cgi_page(&read_fastcgi_answer(
                &mut tcp_stream,
                request_id,
            )));
        }
        assert!(
            sum_items.iter().any(|&sum_value| sum_value != sum_items[0]),
            "{serve_mode:?}: {sum_items:?}"
        );
        // A body is not read by the script; the answer is the same page.
        let request_bytes = create_fastcgi_request(11, true, "GET", "/index.php", b"a=1");
        tcp_stream.write_all(&request_bytes).expect("sends");
        check_cgi_page(&read_fastcgi_answer(&mut tcp_stream, 11));
        let error_items = [
            ("POST", "/index.php", "Status: 405 Method Not Allowed"),
            ("GET", "/missing.php", "Status: 404 Not Found"),
            ("GET", "", "Status: 404 Not Found"),
            ("GET", "/view.php", "Status: 200 OK"),
        ];
        for (request_index, (request_method, script_name, status_line)) in
            error_items.into_iter().enumerate()
        {
            let request_id = 20 + request_index as u16;
            let request_bytes =
                create_fastcgi_request(request_id, true, request_method, script_name, b"");
            tcp_stream.write_all(&request_bytes).expect("sends");
            let answer_text = read_fastcgi_answer(&mut tcp_stream, request_id);
            assert_eq!(
                find_status_line(&answer_text),
                status_line,
                "{serve_mode:?} {request_method} {script_name}: {answer_text:?}"
            );
        }
        // A missing script gets PHP-FPM's answer for one, byte for byte.
        let request_bytes = create_fastcgi_request(25, true, "GET", "/missing.php", b"");
        tcp_stream.write_all(&request_bytes).expect("sends");
        assert_eq!(
            read_fastcgi_answer(&mut tcp_stream, 25),
            "Status: 404 Not Found\r\nContent-Type: text/html; charset=UTF-8\r\n\r\n\
             File not found.\n",
            "{serve_mode:?}"
        );
        // Without FCGI_KEEP_CONN the connection ends after the answer.
        let request_bytes = create_fastcgi_request(30, false, "GET", "/", b"");
        tcp_stream.write_all(&request_bytes).expect("sends");
        check_cgi_page(&read_fastcgi_answer(&mut tcp_stream, 30));
        let mut rest_bytes = Vec::new();
        tcp_stream.read_to_end(&mut rest_bytes).expect("the end");
        assert!(rest_bytes.is_empty(), "{serve_mode:?}");
    }
}

#[test]
fn survive_hostile_fastcgi() {
    for serve_mode in BOTH_MODES {
        let script_folder = copy_web_script(&format!("fastcgi-hostile-{serve_mode:?}"));
        let running_server = start_server(&script_folder, serve_mode, "--fastcgi");
        let server_port = running_server.server_port;
        let full_request = create_fastcgi_request(1, false, "GET", "/index.php", b"");
        let mut too_many_params = create_fastcgi_record(1, 1, &[0, 1, 0, 0, 0, 0, 0, 0]);
        for _ in 0..3 {
            too_many_params.extend(create_fastcgi_record(4, 1, &[b'p'; 30_000]));
        }
        let mut wrong_lengths = create_fastcgi_record(1, 1, &[0, 1, 0, 0, 0, 0, 0, 0]);
        wrong_lengths.extend(create_fastcgi_record(
            4,
            1,
            &[0xFF, 0xFF, 0xFF, 0xFF, 5, b'x'],
        ));
        wrong_lengths.extend(create_fastcgi_record(4, 1, b""));
        wrong_lengths.extend(create_fastcgi_record(5, 1, b""));
        for hostile_bytes in [
            // Cut off in the middle.
            &full_request[..full_request.len() / 2],
            // Another version.
            &[2, 1, 0, 1, 0, 8, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0][..],
            // Another role (the authorizer).
            &create_fastcgi_record(1, 1, &[0, 2, 0, 0, 0, 0, 0, 0]),
            &too_many_params,
            &[0xFF; 64],
        ] {
            // The server closes the connection; it may answer nothing.
            send_raw_request(server_port, hostile_bytes);
        }
        // Pairs whose lengths run past the end: no SCRIPT_NAME, 404 or
        // 405, never a crash.
        let answer_bytes = send_raw_request(server_port, &wrong_lengths);
        assert!(!answer_bytes.is_empty(), "{serve_mode:?}");
        let mut tcp_stream = connect_server(server_port);
        tcp_stream.write_all(&full_request).expect("sends");
        check_cgi_page(&read_fastcgi_answer(&mut tcp_stream, 1));
    }
}

#[test]
fn refuse_wrong_server_arguments() {
    let script_folder = copy_web_script("arguments");
    let program_path = compile_index(&script_folder);
    for argument_items in [
        &["--http"][..],
        &["--http", "1", "2"],
        &["--spdy", "8080"],
        &["--http", "abc"],
        &["--http", "70000"],
        &["--http", "localhost:8080"],
        &["--http", "1.2.3:8080"],
        &["--http", "01.2.3.4:8080"],
        &["--http", "256.1.1.1:8080"],
        &["--fastcgi", "1.2.3.4:"],
        &["--fastcgi", "+80"],
    ] {
        let program_output = Command::new(&program_path)
            .args(argument_items)
            .output_within_limit()
            .expect("the program runs");
        assert_eq!(
            program_output.status.code(),
            Some(2),
            "{argument_items:?}: {}",
            String::from_utf8_lossy(&program_output.stderr)
        );
    }
    // A port that is taken.
    let taken_listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let taken_port = taken_listener.local_addr().expect("its address").port();
    let program_output = Command::new(&program_path)
        .args(["--http", &format!("127.0.0.1:{taken_port}")])
        .output_within_limit()
        .expect("the program runs");
    assert_eq!(program_output.status.code(), Some(1));
    // With no arguments it runs the script once.
    let program_output = Command::new(&program_path)
        .output_within_limit()
        .expect("the program runs");
    check_script_two_body(&String::from_utf8_lossy(&program_output.stdout));
}

/// The path of `program_name` when it is installed (in PATH or sbin).
fn find_installed_program(program_name: &str) -> Option<PathBuf> {
    let path_text = std::env::var("PATH").unwrap_or_default();
    path_text
        .split(':')
        .chain(["/usr/sbin", "/usr/local/sbin", "/sbin"])
        .map(|folder_text| Path::new(folder_text).join(program_name))
        .find(|program_path| program_path.is_file())
}

/// Checks `script-web.php` through a web server on `web_port` that passes PHP
/// requests to a FastCGI server.
/// Waits until the web server takes connections; when it stops or never
/// listens, fails with what it wrote to its logs in `log_folder`.
fn wait_for_web_server(web_server: &mut RunningServer, log_folder: &Path, web_name: &str) {
    let start_time = Instant::now();
    while TcpStream::connect(("127.0.0.1", web_server.server_port)).is_err() {
        let exit_status = web_server.server_process.try_wait().ok().flatten();
        if exit_status.is_some() || start_time.elapsed() > Duration::from_secs(10) {
            let log_text = read_web_logs(log_folder);
            panic!("{web_name} does not listen (exit: {exit_status:?}):\n{log_text}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// What a web server wrote to its logs in `log_folder`.
fn read_web_logs(log_folder: &Path) -> String {
    let mut log_text = String::new();
    for log_name in ["stderr.log", "error.log"] {
        let file_text = std::fs::read_to_string(log_folder.join(log_name)).unwrap_or_default();
        log_text.push_str(&format!("--- {log_name}:\n{file_text}\n"));
    }
    log_text
}

/// [`check_web_server`], and the web server's logs when it fails.
fn check_web_server_logged(
    web_port: u16,
    web_name: &str,
    serve_mode: ServeMode,
    log_folder: &Path,
) {
    let check_result =
        std::panic::catch_unwind(|| check_web_server(web_port, web_name, serve_mode));
    if let Err(panic_payload) = check_result {
        eprintln!("{web_name}'s logs:\n{}", read_web_logs(log_folder));
        std::panic::resume_unwind(panic_payload);
    }
}

fn check_web_server(web_port: u16, web_name: &str, serve_mode: ServeMode) {
    for request_target in ["/", "/index.php", "/index.php?x=1"] {
        let answer_text = send_http_get(web_port, request_target);
        let (head_text, body_text) = answer_text
            .split_once("\r\n\r\n")
            .unwrap_or_else(|| panic!("{web_name} {serve_mode:?}: {answer_text:?}"));
        assert!(
            head_text.starts_with("HTTP/1.1 200 OK\r\n")
                && head_text
                    .split("\r\n")
                    .any(|head_line| head_line == "Content-Type: text/html; charset=UTF-8"),
            "{web_name} {serve_mode:?} {request_target}: {head_text:?}"
        );
        check_script_two_body(body_text);
    }
    let thread_items: Vec<_> = (0..8)
        .map(|_| {
            std::thread::spawn(move || {
                for _ in 0..5 {
                    let answer_text = send_http_get(web_port, "/index.php");
                    let (_, body_text) = answer_text.split_once("\r\n\r\n").expect("an answer");
                    check_script_two_body(body_text);
                }
            })
        })
        .collect();
    for thread_item in thread_items {
        thread_item.join().expect("every answer is right");
    }
    let answer_text = send_http_get(web_port, "/missing.php");
    assert!(
        answer_text.starts_with("HTTP/1.1 404 "),
        "{web_name} {serve_mode:?}: {answer_text:?}"
    );
    // PHP's warning for $sum, in the page.
    let answer_text = send_http_get(web_port, "/view.php");
    assert!(
        answer_text.starts_with("HTTP/1.1 200 ")
            && answer_text.contains("Warning: Undefined variable $sum in "),
        "{web_name} {serve_mode:?}: {answer_text:?}"
    );
}

/// `script-web.php` behind nginx, with kept FastCGI connections; skipped when
/// nginx is not installed.
#[test]
fn serve_behind_nginx() {
    let Some(nginx_path) = find_installed_program("nginx") else {
        eprintln!("nginx is not installed: skipped");
        return;
    };
    for serve_mode in BOTH_MODES {
        let script_folder = copy_web_script(&format!("nginx-{serve_mode:?}"));
        let running_server = start_server(&script_folder, serve_mode, "--fastcgi");
        let nginx_folder = create_test_folder(&format!("nginx-conf-{serve_mode:?}"));
        let web_port = find_free_port();
        let config_text = format!(
            "daemon off;\nmaster_process off;\nworker_processes 1;\npid {nginx}/nginx.pid;\n\
             error_log {nginx}/error.log;\nevents {{ worker_connections 256; }}\n\
             http {{\n  access_log off;\n  client_body_temp_path {nginx}/body;\n\
             proxy_temp_path {nginx}/proxy;\n  fastcgi_temp_path {nginx}/fastcgi;\n\
             uwsgi_temp_path {nginx}/uwsgi;\n  scgi_temp_path {nginx}/scgi;\n\
             upstream nphp_server {{ server 127.0.0.1:{fastcgi_port}; keepalive 4; }}\n\
             server {{\n    listen 127.0.0.1:{web_port};\n    root {root};\n    index index.php;\n\
             location ~ \\.php$ {{\n      fastcgi_keep_conn on;\n\
             fastcgi_param REQUEST_METHOD $request_method;\n\
             fastcgi_param SCRIPT_NAME $fastcgi_script_name;\n\
             fastcgi_param SCRIPT_FILENAME $document_root$fastcgi_script_name;\n\
             fastcgi_param QUERY_STRING $query_string;\n      fastcgi_pass nphp_server;\n    }}\n  }}\n}}\n",
            nginx = nginx_folder.display(),
            fastcgi_port = running_server.server_port,
            root = script_folder.display(),
        );
        let config_path = nginx_folder.join("nginx.conf");
        std::fs::write(&config_path, config_text).expect("nginx's configuration");
        let nginx_process = Command::new(&nginx_path)
            .arg("-p")
            .arg(&nginx_folder)
            .arg("-c")
            .arg(&config_path)
            .arg("-e")
            .arg(nginx_folder.join("error.log"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(std::fs::File::create(nginx_folder.join("stderr.log")).expect("a log file"))
            .spawn()
            .expect("nginx starts");
        let mut nginx_server = RunningServer {
            server_process: nginx_process,
            server_port: web_port,
            error_path: nginx_folder.join("error.log"),
        };
        wait_for_web_server(&mut nginx_server, &nginx_folder, "nginx");
        check_web_server_logged(web_port, "nginx", serve_mode, &nginx_folder);
    }
}

/// `script-web.php` behind Apache with mod_proxy_fcgi; skipped when Apache is not
/// installed.
#[test]
fn serve_behind_apache() {
    let Some(apache_path) =
        find_installed_program("apache2").or_else(|| find_installed_program("httpd"))
    else {
        eprintln!("Apache is not installed: skipped");
        return;
    };
    let Some(module_folder) = [
        "/usr/lib/apache2/modules",
        "/usr/lib64/httpd/modules",
        "/usr/lib/httpd/modules",
        "/usr/libexec/apache2",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|module_folder| module_folder.join("mod_proxy_fcgi.so").is_file()) else {
        eprintln!("Apache has no mod_proxy_fcgi: skipped");
        return;
    };
    for serve_mode in BOTH_MODES {
        let script_folder = copy_web_script(&format!("apache-{serve_mode:?}"));
        let running_server = start_server(&script_folder, serve_mode, "--fastcgi");
        let apache_folder = create_test_folder(&format!("apache-conf-{serve_mode:?}"));
        let web_port = find_free_port();
        let mut config_text = String::new();
        for module_name in [
            "mpm_event",
            "authz_core",
            "dir",
            "unixd",
            "proxy",
            "proxy_fcgi",
        ] {
            let module_path = module_folder.join(format!("mod_{module_name}.so"));
            // Some builds have these inside the server itself.
            if module_path.is_file() {
                config_text.push_str(&format!(
                    "LoadModule {module_name}_module {}\n",
                    module_path.display()
                ));
            }
        }
        config_text.push_str(&format!(
            "ServerRoot {apache}\nServerName localhost\nListen 127.0.0.1:{web_port}\n\
             PidFile {apache}/apache.pid\nDefaultRuntimeDir {apache}\nErrorLog {apache}/error.log\n\
             LogLevel info proxy:trace2 proxy_fcgi:trace2\n\
             DocumentRoot {root}\n<Directory {root}>\n  Require all granted\n</Directory>\n\
             DirectoryIndex index.php\n<FilesMatch \"\\.php$\">\n\
             SetHandler \"proxy:fcgi://127.0.0.1:{fastcgi_port}\"\n</FilesMatch>\n",
            apache = apache_folder.display(),
            root = script_folder.display(),
            fastcgi_port = running_server.server_port,
        ));
        let config_path = apache_folder.join("apache.conf");
        std::fs::write(&config_path, config_text).expect("Apache's configuration");
        let apache_process = Command::new(&apache_path)
            .arg("-f")
            .arg(&config_path)
            .arg("-DFOREGROUND")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(std::fs::File::create(apache_folder.join("stderr.log")).expect("a log file"))
            .spawn()
            .expect("Apache starts");
        let mut apache_server = RunningServer {
            server_process: apache_process,
            server_port: web_port,
            error_path: apache_folder.join("error.log"),
        };
        wait_for_web_server(&mut apache_server, &apache_folder, "Apache");
        check_web_server_logged(web_port, "Apache", serve_mode, &apache_folder);
    }
}
