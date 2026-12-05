//! What runs a server in production, for `nphp fpm` and `nphp serve`: the
//! status and ping pages, `fpm_get_status()`, the access log, the slow log,
//! the signals (a graceful reload or stop lets the running request
//! finish), and `nphp serve`'s connection cap and request timeout.
//!
//! When `php-fpm8.5` (or `php-fpm`) is installed, the same configuration
//! also runs under it and the pages, logs and arrays must have the same
//! shape (the numbers differ: times, memory, process ids).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const FCGI_BEGIN_REQUEST: u8 = 1;
const FCGI_END_REQUEST: u8 = 3;
const FCGI_PARAMS: u8 = 4;
const FCGI_STDIN: u8 = 5;
const FCGI_STDOUT: u8 = 6;

/// A script that runs for 1.5 seconds, in a function called from an
/// included file, as the slow log's trace shows it.
const SLOW_SCRIPT_TEXT: &str = "<?php\nfunction inner_wait() { usleep(1500000); return 1; }\nclass SlowRunner { function run_slowly() { return inner_wait(); } }\ninclude __DIR__ . '/slow_include.php';\necho \"done\";\n";
const SLOW_INCLUDE_TEXT: &str = "<?php\n(new SlowRunner())->run_slowly();\n";

fn append_record(output_bytes: &mut Vec<u8>, record_type: u8, content_bytes: &[u8]) {
    let padding_length = (8 - content_bytes.len() % 8) % 8;
    output_bytes.extend_from_slice(&[1, record_type, 0, 1]);
    output_bytes.extend_from_slice(&(content_bytes.len() as u16).to_be_bytes());
    output_bytes.extend_from_slice(&[padding_length as u8, 0]);
    output_bytes.extend_from_slice(content_bytes);
    output_bytes.extend(std::iter::repeat_n(0u8, padding_length));
}

/// Sends one FastCGI request as nginx would for `request_uri` under
/// `document_root`; returns the CGI output (headers and body), `None`
/// when the connection ended without an answer.
fn send_fastcgi_request(
    socket_address: &str,
    document_root: &Path,
    request_uri: &str,
) -> Option<String> {
    let (uri_path, query_string) = request_uri.split_once('?').unwrap_or((request_uri, ""));
    let root_text = document_root.display().to_string();
    let parameter_items = [
        ("QUERY_STRING", query_string.to_string()),
        ("REQUEST_METHOD", "GET".to_string()),
        ("CONTENT_TYPE", String::new()),
        ("CONTENT_LENGTH", String::new()),
        ("SCRIPT_NAME", uri_path.to_string()),
        ("REQUEST_URI", request_uri.to_string()),
        ("DOCUMENT_URI", uri_path.to_string()),
        ("DOCUMENT_ROOT", root_text.clone()),
        ("SERVER_PROTOCOL", "HTTP/1.1".to_string()),
        ("GATEWAY_INTERFACE", "CGI/1.1".to_string()),
        ("SERVER_SOFTWARE", "nginx/1.24.0".to_string()),
        ("REMOTE_ADDR", "127.0.0.1".to_string()),
        ("REMOTE_PORT", "50000".to_string()),
        ("SERVER_ADDR", "127.0.0.1".to_string()),
        ("SERVER_PORT", "8080".to_string()),
        ("SERVER_NAME", "localhost".to_string()),
        ("REDIRECT_STATUS", "200".to_string()),
        ("SCRIPT_FILENAME", format!("{root_text}{uri_path}")),
        ("HTTP_HOST", "localhost:8080".to_string()),
        ("HTTP_USER_AGENT", "control-test/1.0".to_string()),
    ];
    let mut parameter_bytes = Vec::new();
    for (parameter_name, parameter_value) in &parameter_items {
        for length_value in [parameter_name.len(), parameter_value.len()] {
            if length_value < 128 {
                parameter_bytes.push(length_value as u8);
            } else {
                parameter_bytes
                    .extend_from_slice(&((length_value as u32) | 0x8000_0000).to_be_bytes());
            }
        }
        parameter_bytes.extend_from_slice(parameter_name.as_bytes());
        parameter_bytes.extend_from_slice(parameter_value.as_bytes());
    }
    let mut request_bytes = Vec::new();
    append_record(
        &mut request_bytes,
        FCGI_BEGIN_REQUEST,
        &[0, 1, 0, 0, 0, 0, 0, 0],
    );
    append_record(&mut request_bytes, FCGI_PARAMS, &parameter_bytes);
    append_record(&mut request_bytes, FCGI_PARAMS, &[]);
    append_record(&mut request_bytes, FCGI_STDIN, &[]);
    let mut client_stream = std::net::TcpStream::connect(socket_address).ok()?;
    client_stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .ok()?;
    client_stream.write_all(&request_bytes).ok()?;
    let mut output_bytes = Vec::new();
    loop {
        let mut header_bytes = [0u8; 8];
        client_stream.read_exact(&mut header_bytes).ok()?;
        let content_length = usize::from(u16::from_be_bytes([header_bytes[4], header_bytes[5]]));
        let mut content_bytes = vec![0u8; content_length + usize::from(header_bytes[6])];
        client_stream.read_exact(&mut content_bytes).ok()?;
        content_bytes.truncate(content_length);
        match header_bytes[1] {
            FCGI_END_REQUEST => break,
            FCGI_STDOUT => output_bytes.extend_from_slice(&content_bytes),
            _ => {}
        }
    }
    Some(String::from_utf8_lossy(&output_bytes).into_owned())
}

/// The body after the CGI or HTTP headers.
fn read_body_text(answer_text: &str) -> &str {
    answer_text
        .split_once("\r\n\r\n")
        .map_or(answer_text, |(_, body_text)| body_text)
}

/// The header lines of a CGI answer.
fn read_header_lines(answer_text: &str) -> Vec<String> {
    answer_text
        .split_once("\r\n\r\n")
        .map_or("", |(head_text, _)| head_text)
        .split("\r\n")
        .map(str::to_string)
        .collect()
}

/// A server this test started, stopped (SIGTERM) when dropped.
struct RunningServer {
    server_process: Child,
    socket_address: String,
    log_path: PathBuf,
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        self.send_signal(libc::SIGTERM);
        let _ = self.server_process.wait();
    }
}

impl RunningServer {
    fn read_log_text(&self) -> String {
        std::fs::read_to_string(&self.log_path).unwrap_or_default()
    }

    fn send_signal(&self, signal_number: libc::c_int) {
        // SAFETY: signals the server process this test started.
        unsafe {
            libc::kill(self.server_process.id() as libc::pid_t, signal_number);
        }
    }

    /// Waits until the log has `wanted_text` (at most 20 seconds).
    fn wait_for_log(&self, wanted_text: &str) {
        let start_time = Instant::now();
        while !self.read_log_text().contains(wanted_text) {
            assert!(
                start_time.elapsed() < Duration::from_secs(20),
                "the log never got {wanted_text:?}:\n{}",
                self.read_log_text()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Waits for the process to end; its exit status.
    fn wait_for_exit(&mut self) -> std::process::ExitStatus {
        let start_time = Instant::now();
        loop {
            if let Some(exit_status) = self.server_process.try_wait().unwrap() {
                return exit_status;
            }
            assert!(
                start_time.elapsed() < Duration::from_secs(20),
                "the server didn't stop"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// A log file's text once it has `wanted_text` (at most 20 seconds): the
/// access log is written after the response is sent, as php-fpm does.
fn wait_for_file_text(file_path: &Path, wanted_text: &str) -> String {
    let start_time = Instant::now();
    loop {
        let file_text = std::fs::read_to_string(file_path).unwrap_or_default();
        if file_text.contains(wanted_text) || start_time.elapsed() > Duration::from_secs(20) {
            return file_text;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A folder for one test's files, with the slow script in `www/`.
fn make_test_dir(test_name: &str) -> PathBuf {
    let test_dir = std::env::temp_dir().join(format!(
        "nphp-control-test-{}-{test_name}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&test_dir);
    std::fs::create_dir_all(test_dir.join("www")).unwrap();
    std::fs::write(test_dir.join("www/slow.php"), SLOW_SCRIPT_TEXT).unwrap();
    std::fs::write(test_dir.join("www/slow_include.php"), SLOW_INCLUDE_TEXT).unwrap();
    std::fs::write(
        test_dir.join("www/fpm_status.php"),
        "<?php\n$status_items = fpm_get_status();\n$key_items = array_keys($status_items);\n$proc_keys = array_keys($status_items['procs'][0]);\necho json_encode([$key_items, $proc_keys, gettype($status_items['procs'][0]['last-request-cpu'])]);\n",
    )
    .unwrap();
    std::fs::write(test_dir.join("www/quick.php"), "<?php echo 'quick';\n").unwrap();
    test_dir
}

fn find_free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// The pool's configuration, with the logs in `test_dir/<prefix>-*.log`.
fn write_fpm_config(
    test_dir: &Path,
    file_prefix: &str,
    port_number: u16,
    extra_text: &str,
) -> PathBuf {
    let config_path = test_dir.join(format!("{file_prefix}.conf"));
    let log_prefix = test_dir.join(file_prefix).display().to_string();
    std::fs::write(
        &config_path,
        format!(
            "[global]\nerror_log = {log_prefix}-error.log\ndaemonize = no\n{extra_text}[www]\nlisten = 127.0.0.1:{port_number}\npm = static\npm.max_children = 2\npm.status_path = /status\nping.path = /ping\naccess.log = {log_prefix}-access.log\naccess.format = \"%R - %u %t \\\"%m %r%Q%q\\\" %s %f %{{mili}}d %{{kilo}}M %C%% %{{HTTP_USER_AGENT}}e %l %n\"\nslowlog = {log_prefix}-slow.log\nrequest_slowlog_timeout = 1s\n"
        ),
    )
    .unwrap();
    config_path
}

/// Starts `nphp fpm` (or the host's php-fpm with `php_fpm_binary`) with
/// that configuration; waits until it is ready.
fn start_fpm(
    test_dir: &Path,
    file_prefix: &str,
    extra_text: &str,
    php_fpm_binary: Option<&str>,
) -> RunningServer {
    let port_number = find_free_port();
    let config_path = write_fpm_config(test_dir, file_prefix, port_number, extra_text);
    let mut fpm_command = match php_fpm_binary {
        Some(php_fpm_binary) => {
            let mut fpm_command = Command::new(php_fpm_binary);
            fpm_command.args(["-n", "-F", "-p"]).arg(test_dir);
            fpm_command
        }
        None => {
            let mut fpm_command = Command::new(env!("CARGO_BIN_EXE_nphp"));
            fpm_command.args(["fpm", "-n"]);
            fpm_command
        }
    };
    let server_process = fpm_command
        .arg("-y")
        .arg(&config_path)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the FastCGI server starts");
    let running_server = RunningServer {
        server_process,
        socket_address: format!("127.0.0.1:{port_number}"),
        log_path: test_dir.join(format!("{file_prefix}-error.log")),
    };
    running_server.wait_for_log("ready to handle connections");
    running_server
}

fn find_php_fpm_binary() -> Option<String> {
    let found_binary = ["php-fpm8.5", "php-fpm"].iter().find_map(|binary_name| {
        let search_path = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&search_path)
            .chain([PathBuf::from("/usr/sbin"), PathBuf::from("/usr/local/sbin")])
            .map(|path_dir| path_dir.join(binary_name))
            .find(|binary_path| binary_path.is_file())
            .and_then(|binary_path| {
                let version_output = Command::new(&binary_path).arg("-v").output().ok()?;
                String::from_utf8_lossy(&version_output.stdout)
                    .starts_with("PHP 8.5")
                    .then(|| binary_path.display().to_string())
            })
    });
    if found_binary.is_none() {
        assert!(
            std::env::var_os("NPHP_REQUIRE_PHP_FPM").is_none(),
            "no php-fpm8.5 found"
        );
    }
    found_binary
}

/// The labels of a text status page (`pool:`, `accepted conn:`, ...).
fn collect_status_labels(body_text: &str) -> Vec<String> {
    body_text
        .lines()
        .map(|status_line| {
            status_line
                .split_once(':')
                .map_or(status_line, |(label_text, _)| label_text)
                .to_string()
        })
        .collect()
}

/// The keys of a JSON object, in order, at any depth (enough for the
/// status page's flat objects).
fn collect_json_keys(json_text: &str) -> Vec<String> {
    let mut key_items = Vec::new();
    let mut text_rest = json_text;
    while let Some(quote_index) = text_rest.find('"') {
        let after_quote = &text_rest[quote_index + 1..];
        let Some(end_index) = after_quote.find('"') else {
            break;
        };
        let quoted_text = &after_quote[..end_index];
        let after_text = after_quote[end_index + 1..].trim_start();
        if after_text.starts_with(':') {
            key_items.push(quoted_text.to_string());
        }
        text_rest = &after_quote[end_index + 1..];
    }
    key_items
}

/// An access-log line with what changes from run to run masked: times,
/// durations, memory, CPU.
fn mask_access_line(log_line: &str) -> String {
    log_line
        .split(' ')
        .map(|line_field| {
            if line_field.contains('/') && line_field.contains(':') && !line_field.contains("www") {
                "<time>"
            } else if line_field.len() == 5
                && (line_field.starts_with('+') || line_field.starts_with('-'))
                && line_field[1..]
                    .bytes()
                    .all(|zone_byte| zone_byte.is_ascii_digit())
            {
                "<zone>"
            } else if line_field.ends_with('%')
                || line_field.parse::<f64>().is_ok() && line_field.contains('.')
                || line_field
                    .parse::<u64>()
                    .is_ok_and(|kilo_value| kilo_value > 999)
            {
                "<number>"
            } else {
                line_field
            }
        })
        .collect::<Vec<&str>>()
        .join(" ")
}

/// A slow-log trace with the times, addresses and folders masked.
fn mask_slow_trace(slow_text: &str, test_dir: &Path) -> String {
    let dir_text = test_dir.display().to_string();
    slow_text
        .lines()
        .map(|trace_line| {
            let trace_line = trace_line.replace(&dir_text, "<dir>");
            if let Some(rest_text) = trace_line.strip_prefix("[0x") {
                format!("[0x<address>{}", &rest_text[16..])
            } else if trace_line.starts_with('[') {
                let after_time = trace_line.split_once(']').map_or("", |(_, rest)| rest);
                let pool_part = after_time.split(" pid ").next().unwrap_or_default();
                format!("[<time>]{pool_part} pid <pid>")
            } else {
                trace_line
            }
        })
        .collect::<Vec<String>>()
        .join("\n")
}

/// The status page, the ping page, `fpm_get_status()` and the access
/// log, compared with php-fpm's.
#[test]
fn check_status_pages_and_access_log() {
    let test_dir = make_test_dir("status");
    let document_root = test_dir.join("www");
    let mut server_items = vec![("nphp", start_fpm(&test_dir, "nphp", "", None))];
    if let Some(php_fpm_binary) = find_php_fpm_binary() {
        server_items.push((
            "php",
            start_fpm(&test_dir, "php", "", Some(&php_fpm_binary)),
        ));
    }
    let mut shape_items = Vec::new();
    for (server_label, running_server) in &server_items {
        let socket_address = &running_server.socket_address;
        let fetch_page = |request_uri: &str| {
            send_fastcgi_request(socket_address, &document_root, request_uri)
                .unwrap_or_else(|| panic!("{server_label}: no answer for {request_uri}"))
        };
        let ping_answer = fetch_page("/ping");
        assert_eq!(read_body_text(&ping_answer), "pong", "{server_label}");
        let text_answer = fetch_page("/status");
        let json_answer = fetch_page("/status?json&full");
        let xml_answer = fetch_page("/status?xml");
        let metrics_answer = fetch_page("/status?openmetrics");
        let html_answer = fetch_page("/status?html&full");
        let function_answer = fetch_page("/fpm_status.php?x=1");
        assert!(
            json_answer.contains("\"pool\":\"www\""),
            "{server_label}: {json_answer}"
        );
        shape_items.push(vec![
            format!("{:?}", read_header_lines(&ping_answer)),
            format!("{:?}", read_header_lines(&text_answer)),
            format!("{:?}", collect_status_labels(read_body_text(&text_answer))),
            format!("{:?}", read_header_lines(&json_answer)),
            format!("{:?}", collect_json_keys(read_body_text(&json_answer))),
            format!("{:?}", read_header_lines(&xml_answer)),
            format!("{:?}", read_header_lines(&metrics_answer)),
            metrics_answer
                .lines()
                .filter(|metric_line| metric_line.starts_with('#'))
                .collect::<Vec<&str>>()
                .join("\n"),
            format!("{:?}", read_header_lines(&html_answer)),
            read_body_text(&function_answer).to_string(),
        ]);
        let access_text = wait_for_file_text(
            &test_dir.join(format!("{server_label}-access.log")),
            "fpm_status.php",
        );
        let access_line = access_text
            .lines()
            .find(|log_line| log_line.contains("fpm_status.php"))
            .unwrap_or_else(|| panic!("{server_label}: no access line in {access_text}"));
        shape_items
            .last_mut()
            .unwrap()
            .push(mask_access_line(access_line).replace(&test_dir.display().to_string(), "<dir>"));
    }
    let nphp_shape = &shape_items[0];
    assert!(
        nphp_shape[9].contains("\"accepted conn\"") || nphp_shape[9].contains("accepted-conn"),
        "{}",
        nphp_shape[9]
    );
    assert!(
        nphp_shape[10].starts_with(
            "127.0.0.1 -  <time> <zone> \"GET /fpm_status.php?x=1\" 200 <dir>/www/fpm_status.php"
        ),
        "{}",
        nphp_shape[10]
    );
    if let Some(php_shape) = shape_items.get(1) {
        for (shape_index, (nphp_item, php_item)) in nphp_shape.iter().zip(php_shape).enumerate() {
            assert_eq!(
                nphp_item, php_item,
                "item {shape_index} differs from php-fpm"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&test_dir);
}

/// A request over `request_slowlog_timeout` is logged with its PHP stack
/// trace, as php-fpm writes it.
#[test]
fn check_slow_log_trace() {
    let test_dir = make_test_dir("slowlog");
    let document_root = test_dir.join("www");
    let mut trace_items = Vec::new();
    let mut server_items = vec![("nphp", start_fpm(&test_dir, "nphp", "", None))];
    if let Some(php_fpm_binary) = find_php_fpm_binary() {
        server_items.push((
            "php",
            start_fpm(&test_dir, "php", "", Some(&php_fpm_binary)),
        ));
    }
    for (server_label, running_server) in &server_items {
        let slow_answer =
            send_fastcgi_request(&running_server.socket_address, &document_root, "/slow.php")
                .expect("the slow request is answered");
        assert_eq!(read_body_text(&slow_answer), "done", "{server_label}");
        running_server.wait_for_log("finished trace of");
        let error_text = running_server.read_log_text();
        assert!(
            error_text.contains("(request: \"GET /slow.php\") executing too slow ("),
            "{server_label}: {error_text}"
        );
        let slow_text =
            std::fs::read_to_string(test_dir.join(format!("{server_label}-slow.log"))).unwrap();
        trace_items.push(mask_slow_trace(&slow_text, &test_dir));
    }
    assert_eq!(
        trace_items[0],
        "\n[<time>]  [pool www] pid <pid>\nscript_filename = <dir>/www/slow.php\n[0x<address>] usleep() <dir>/www/slow.php:2\n[0x<address>] inner_wait() <dir>/www/slow.php:3\n[0x<address>] run_slowly() <dir>/www/slow_include.php:2\n[0x<address>] [INCLUDE_OR_EVAL]() <dir>/www/slow.php:4"
    );
    if let Some(php_trace) = trace_items.get(1) {
        assert_eq!(&trace_items[0], php_trace);
    }
    let _ = std::fs::remove_dir_all(&test_dir);
}

/// SIGUSR2 reloads while a request runs: the request finishes, new
/// requests are answered; SIGUSR1 opens the logs again; SIGQUIT lets the
/// running request finish, then the server ends.
#[test]
fn check_fpm_signals_finish_requests() {
    let test_dir = make_test_dir("signals");
    let document_root = test_dir.join("www");
    let mut running_server = start_fpm(&test_dir, "nphp", "", None);
    let socket_address = running_server.socket_address.clone();
    let run_slow_request = || {
        let socket_address = socket_address.clone();
        let document_root = document_root.clone();
        std::thread::spawn(move || {
            send_fastcgi_request(&socket_address, &document_root, "/slow.php")
        })
    };
    let slow_thread = run_slow_request();
    std::thread::sleep(Duration::from_millis(300));
    running_server.send_signal(libc::SIGUSR2);
    running_server.wait_for_log("Reloading in progress ...");
    let quick_answer = send_fastcgi_request(&socket_address, &document_root, "/quick.php");
    assert_eq!(quick_answer.as_deref().map(read_body_text), Some("quick"));
    let slow_answer = slow_thread.join().unwrap();
    assert_eq!(slow_answer.as_deref().map(read_body_text), Some("done"));
    // logrotate moved the logs away: SIGUSR1 makes new ones.
    std::fs::rename(&running_server.log_path, test_dir.join("rotated-error.log")).unwrap();
    std::fs::rename(
        test_dir.join("nphp-access.log"),
        test_dir.join("rotated-access.log"),
    )
    .unwrap();
    running_server.send_signal(libc::SIGUSR1);
    running_server.wait_for_log("access log file re-opened");
    assert!(
        running_server
            .read_log_text()
            .contains("NOTICE: error log file re-opened")
    );
    assert_eq!(
        send_fastcgi_request(&socket_address, &document_root, "/quick.php")
            .as_deref()
            .map(read_body_text),
        Some("quick")
    );
    let access_text = wait_for_file_text(&test_dir.join("nphp-access.log"), "/quick.php");
    assert!(access_text.contains("/quick.php"), "{access_text}");
    let slow_thread = run_slow_request();
    std::thread::sleep(Duration::from_millis(300));
    running_server.send_signal(libc::SIGQUIT);
    let slow_answer = slow_thread.join().unwrap();
    assert_eq!(slow_answer.as_deref().map(read_body_text), Some("done"));
    assert!(running_server.wait_for_exit().success());
    let log_text = running_server.read_log_text();
    assert!(log_text.contains("NOTICE: Finishing ..."), "{log_text}");
    assert!(log_text.contains("NOTICE: exiting, bye-bye!"), "{log_text}");
    let _ = std::fs::remove_dir_all(&test_dir);
}

/// A wrong `access.format` stops the start, with php-fpm's message.
#[test]
fn check_wrong_access_format_is_refused() {
    let test_dir = make_test_dir("format");
    let config_path = test_dir.join("wrong.conf");
    std::fs::write(
        &config_path,
        "[www]\nlisten = 127.0.0.1:1\naccess.log = /dev/null\naccess.format = \"%{bogus}d\"\n",
    )
    .unwrap();
    let fpm_output = Command::new(env!("CARGO_BIN_EXE_nphp"))
        .args(["fpm", "-n", "-t", "-y"])
        .arg(&config_path)
        .output()
        .unwrap();
    assert!(!fpm_output.status.success());
    let error_text = String::from_utf8_lossy(&fpm_output.stderr);
    assert!(
        error_text.contains("[pool www] wrong format for access.format '%{bogus}d'"),
        "{error_text}"
    );
    let _ = std::fs::remove_dir_all(&test_dir);
}

/// `nphp serve` with its options, its log on standard error in a file.
fn start_serve(test_dir: &Path, extra_arg_items: &[&str]) -> RunningServer {
    let port_number = find_free_port();
    let log_path = test_dir.join("serve-error.log");
    let server_process = Command::new(env!("CARGO_BIN_EXE_nphp"))
        .args(["serve", "-n", "--workers", "2", "--listen"])
        .arg(format!("127.0.0.1:{port_number}"))
        .arg("--root")
        .arg(test_dir.join("www"))
        .args(extra_arg_items)
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(&log_path).unwrap())
        .spawn()
        .expect("nphp serve starts");
    let running_server = RunningServer {
        server_process,
        socket_address: format!("127.0.0.1:{port_number}"),
        log_path,
    };
    running_server.wait_for_log("serving http://");
    running_server
}

/// One HTTP request on its own connection; the whole response.
fn send_http_request(socket_address: &str, request_text: &str) -> Option<String> {
    let mut client_stream = std::net::TcpStream::connect(socket_address).ok()?;
    client_stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .ok()?;
    client_stream.write_all(request_text.as_bytes()).ok()?;
    let mut response_bytes = Vec::new();
    client_stream.read_to_end(&mut response_bytes).ok()?;
    Some(String::from_utf8_lossy(&response_bytes).into_owned())
}

fn build_get_request(request_uri: &str) -> String {
    format!(
        "GET {request_uri} HTTP/1.1\r\nHost: localhost\r\nUser-Agent: control-test/1.0\r\nReferer: http://example.test/\r\nConnection: close\r\n\r\n"
    )
}

/// `nphp serve --status-path --ping-path --access-log`.
#[test]
fn check_serve_status_and_access_log() {
    let test_dir = make_test_dir("serve-status");
    let access_path = test_dir.join("serve-access.log");
    let running_server = start_serve(
        &test_dir,
        &[
            "--status-path",
            "/status",
            "--ping-path",
            "/ping",
            "--access-log",
            access_path.to_str().unwrap(),
        ],
    );
    let socket_address = &running_server.socket_address;
    let ping_response = send_http_request(socket_address, &build_get_request("/ping")).unwrap();
    assert!(
        ping_response.starts_with("HTTP/1.1 200 OK\r\n"),
        "{ping_response}"
    );
    assert_eq!(read_body_text(&ping_response), "pong");
    let quick_response =
        send_http_request(socket_address, &build_get_request("/quick.php")).unwrap();
    assert_eq!(read_body_text(&quick_response), "quick");
    let status_response =
        send_http_request(socket_address, &build_get_request("/status?json")).unwrap();
    assert!(
        status_response.contains("Content-Type: application/json\r\n"),
        "{status_response}"
    );
    let status_body = read_body_text(&status_response);
    assert!(
        status_body.starts_with("{\"pool\":\"www\""),
        "{status_body}"
    );
    assert!(
        status_body.contains("\"accepted conn\":1,"),
        "{status_body}"
    );
    assert!(
        status_body.contains("\"total processes\":2,"),
        "{status_body}"
    );
    let access_text = wait_for_file_text(&access_path, "/quick.php");
    let quick_line = access_text
        .lines()
        .find(|log_line| log_line.contains("/quick.php"))
        .unwrap_or_else(|| panic!("{access_text}"));
    assert!(quick_line.starts_with("127.0.0.1 - - ["), "{quick_line}");
    assert!(
        quick_line.ends_with(
            "] \"GET /quick.php HTTP/1.1\" 200 5 \"http://example.test/\" \"control-test/1.0\""
        ),
        "{quick_line}"
    );
    let _ = std::fs::remove_dir_all(&test_dir);
}

/// `--max-connections`: the next connection waits in the backlog until
/// one closes; `--request-timeout`: a request that never ends its head
/// gets 408.
#[test]
fn check_serve_connection_cap_and_timeout() {
    let test_dir = make_test_dir("serve-cap");
    let running_server = start_serve(
        &test_dir,
        &["--max-connections", "2", "--request-timeout", "2"],
    );
    let socket_address = &running_server.socket_address;
    let mut held_items = Vec::new();
    for _ in 0..2 {
        let mut held_stream = std::net::TcpStream::connect(socket_address).unwrap();
        held_stream
            .write_all(b"GET /quick.php HTTP/1.1\r\nHost: x\r\n")
            .unwrap();
        held_items.push(held_stream);
    }
    std::thread::sleep(Duration::from_millis(300));
    let start_time = Instant::now();
    let third_response =
        send_http_request(socket_address, &build_get_request("/quick.php")).unwrap();
    let waited_time = start_time.elapsed();
    assert_eq!(read_body_text(&third_response), "quick");
    assert!(
        waited_time > Duration::from_millis(1000),
        "the third connection was served at once ({waited_time:?})"
    );
    for mut held_stream in held_items {
        let mut response_text = String::new();
        held_stream.read_to_string(&mut response_text).unwrap();
        assert!(
            response_text.starts_with("HTTP/1.1 408 Request Timeout\r\n"),
            "{response_text}"
        );
    }
    let _ = std::fs::remove_dir_all(&test_dir);
}

/// SIGUSR2 and SIGQUIT under `nphp serve`, with a request running.
#[test]
fn check_serve_signals_finish_requests() {
    let test_dir = make_test_dir("serve-signals");
    let mut running_server = start_serve(&test_dir, &[]);
    let socket_address = running_server.socket_address.clone();
    let run_slow_request = || {
        let socket_address = socket_address.clone();
        std::thread::spawn(move || {
            send_http_request(&socket_address, &build_get_request("/slow.php"))
        })
    };
    let slow_thread = run_slow_request();
    std::thread::sleep(Duration::from_millis(300));
    running_server.send_signal(libc::SIGUSR2);
    running_server.wait_for_log("Reloading in progress ...");
    let quick_response =
        send_http_request(&socket_address, &build_get_request("/quick.php")).unwrap();
    assert_eq!(read_body_text(&quick_response), "quick");
    let slow_response = slow_thread.join().unwrap().unwrap();
    assert_eq!(read_body_text(&slow_response), "done");
    let slow_thread = run_slow_request();
    std::thread::sleep(Duration::from_millis(300));
    running_server.send_signal(libc::SIGQUIT);
    let slow_response = slow_thread.join().unwrap().unwrap();
    assert_eq!(read_body_text(&slow_response), "done");
    assert!(running_server.wait_for_exit().success());
    // The socket is closed: no more connections.
    assert!(std::net::TcpStream::connect(&socket_address).is_err());
    let _ = std::fs::remove_dir_all(&test_dir);
}
