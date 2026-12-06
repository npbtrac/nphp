//! `nphp-cgi` (php-cgi), `nphp serve` and `nphp -S` on the shared worker
//! pool and request runner.
//!
//! Each test starts its own program: `nphp-cgi` as a CGI program (the
//! variables in its environment), from a shell, and as a FastCGI server
//! (`-b`, and a listening socket on standard input, as lighttpd starts
//! it); `nphp serve` and `nphp -S` on a free port, driven by a raw HTTP
//! client (keep-alive, chunked responses, static files with their
//! validators and ranges, the router, streaming, `fastcgi_finish_request()`,
//! a client that goes away, a panic, and a script that calls its own
//! server while other connections sit idle).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// A folder for one test's files.
fn make_test_dir(test_name: &str) -> PathBuf {
    let test_dir =
        std::env::temp_dir().join(format!("nphp-web-test-{}-{test_name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&test_dir);
    std::fs::create_dir_all(test_dir.join("www")).unwrap();
    test_dir
}

fn find_free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// `nphp` under the name `php-cgi` (a link in the test's folder).
fn make_cgi_binary(test_dir: &Path) -> PathBuf {
    let cgi_path = test_dir.join("php-cgi");
    let _ = std::fs::remove_file(&cgi_path);
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_nphp"), &cgi_path).unwrap();
    cgi_path
}

/// A server process, stopped when dropped (also when a test fails).
struct ServerGuard {
    server_process: Child,
}

impl Drop for ServerGuard {
    fn drop(&mut self) {
        let _ = self.server_process.kill();
        let _ = self.server_process.wait();
    }
}

/// Waits until a TCP port accepts connections.
fn wait_for_port(port_number: u16) {
    let started_at = Instant::now();
    while started_at.elapsed() < Duration::from_secs(30) {
        if TcpStream::connect(("127.0.0.1", port_number)).is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("nothing listens on port {port_number}");
}

// ---- A FastCGI client ----

const FCGI_BEGIN_REQUEST: u8 = 1;
const FCGI_END_REQUEST: u8 = 3;
const FCGI_PARAMS: u8 = 4;
const FCGI_STDIN: u8 = 5;
const FCGI_STDOUT: u8 = 6;
const FCGI_STDERR: u8 = 7;
const FCGI_GET_VALUES: u8 = 9;

fn append_record(output_bytes: &mut Vec<u8>, record_type: u8, content_bytes: &[u8]) {
    let padding_length = (8 - content_bytes.len() % 8) % 8;
    output_bytes.extend_from_slice(&[1, record_type, 0, 1]);
    output_bytes.extend_from_slice(&(content_bytes.len() as u16).to_be_bytes());
    output_bytes.extend_from_slice(&[padding_length as u8, 0]);
    output_bytes.extend_from_slice(content_bytes);
    output_bytes.extend(std::iter::repeat_n(0u8, padding_length));
}

fn encode_name_values(name_value_items: &[(&str, &str)]) -> Vec<u8> {
    let mut encoded_bytes = Vec::new();
    for (item_name, item_value) in name_value_items {
        encoded_bytes.push(item_name.len() as u8);
        encoded_bytes.push(item_value.len() as u8);
        encoded_bytes.extend_from_slice(item_name.as_bytes());
        encoded_bytes.extend_from_slice(item_value.as_bytes());
    }
    encoded_bytes
}

/// What came back: the joined `FCGI_STDOUT` and `FCGI_STDERR` streams, and
/// whether `FCGI_END_REQUEST` came.
struct FastCgiAnswer {
    stdout_text: String,
    stderr_text: String,
    has_ended: bool,
}

fn send_fastcgi_request(
    port_number: u16,
    parameter_items: &[(&str, &str)],
    request_body: &[u8],
) -> FastCgiAnswer {
    let mut client_stream = TcpStream::connect(("127.0.0.1", port_number)).unwrap();
    client_stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    let mut request_bytes = Vec::new();
    append_record(
        &mut request_bytes,
        FCGI_BEGIN_REQUEST,
        &[0, 1, 0, 0, 0, 0, 0, 0],
    );
    append_record(
        &mut request_bytes,
        FCGI_PARAMS,
        &encode_name_values(parameter_items),
    );
    append_record(&mut request_bytes, FCGI_PARAMS, &[]);
    if !request_body.is_empty() {
        append_record(&mut request_bytes, FCGI_STDIN, request_body);
    }
    append_record(&mut request_bytes, FCGI_STDIN, &[]);
    client_stream.write_all(&request_bytes).unwrap();
    read_fastcgi_answer(&mut client_stream)
}

fn read_fastcgi_answer(client_stream: &mut TcpStream) -> FastCgiAnswer {
    let mut fastcgi_answer = FastCgiAnswer {
        stdout_text: String::new(),
        stderr_text: String::new(),
        has_ended: false,
    };
    loop {
        let mut header_bytes = [0u8; 8];
        if client_stream.read_exact(&mut header_bytes).is_err() {
            return fastcgi_answer;
        }
        let content_length = usize::from(u16::from_be_bytes([header_bytes[4], header_bytes[5]]));
        let mut content_bytes = vec![0u8; content_length + usize::from(header_bytes[6])];
        client_stream.read_exact(&mut content_bytes).unwrap();
        content_bytes.truncate(content_length);
        let content_text = String::from_utf8_lossy(&content_bytes);
        match header_bytes[1] {
            FCGI_STDOUT => fastcgi_answer.stdout_text.push_str(&content_text),
            FCGI_STDERR => fastcgi_answer.stderr_text.push_str(&content_text),
            FCGI_END_REQUEST => {
                fastcgi_answer.has_ended = true;
                return fastcgi_answer;
            }
            _ => {}
        }
    }
}

fn build_cgi_params<'value>(
    document_root: &'value str,
    script_name: &'value str,
    script_filename: &'value str,
) -> Vec<(&'value str, &'value str)> {
    vec![
        ("GATEWAY_INTERFACE", "CGI/1.1"),
        ("SERVER_SOFTWARE", "nginx"),
        ("REQUEST_METHOD", "GET"),
        ("QUERY_STRING", "a=1"),
        ("DOCUMENT_ROOT", document_root),
        ("SCRIPT_NAME", script_name),
        ("SCRIPT_FILENAME", script_filename),
        ("REDIRECT_STATUS", "200"),
        ("HTTP_X_SAMPLE", "sample value"),
    ]
}

// ---- nphp-cgi ----

/// Runs `php-cgi` with only `environment_items` in its environment.
fn run_cgi_program(
    cgi_binary: &Path,
    arg_items: &[&str],
    environment_items: &[(&str, &str)],
    input_bytes: &[u8],
) -> (String, i32) {
    let mut cgi_process = Command::new(cgi_binary)
        .args(arg_items)
        .env_clear()
        .envs(environment_items.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    cgi_process
        .stdin
        .take()
        .unwrap()
        .write_all(input_bytes)
        .unwrap();
    let cgi_output = cgi_process.wait_with_output().unwrap();
    (
        String::from_utf8_lossy(&cgi_output.stdout).into_owned(),
        cgi_output.status.code().unwrap_or(-1),
    )
}

#[test]
fn check_cgi_program() {
    let test_dir = make_test_dir("cgi_program");
    let cgi_binary = make_cgi_binary(&test_dir);
    let document_root = test_dir.join("www");
    std::fs::write(
        document_root.join("info.php"),
        "<?php header('X-Test: yes'); echo php_sapi_name(), ' ', $_SERVER['PHP_SELF'], ' ', $_SERVER['PATH_INFO'] ?? '-', ' ', json_encode($_GET), ' ', json_encode($_POST), ' ', getenv('SCRIPT_FILENAME'), ' ', getallheaders()['X-Sample'] ?? '-', \"\\n\";",
    )
    .unwrap();
    let root_text = document_root.display().to_string();
    // Apache's variables for `/info.php/more/path?a=1`.
    let script_filename = format!("{root_text}/info.php");
    let path_translated = format!("{root_text}/more/path");
    let content_length = "7".to_string();
    let environment_items = [
        ("GATEWAY_INTERFACE", "CGI/1.1"),
        ("SERVER_SOFTWARE", "Apache"),
        ("REQUEST_METHOD", "POST"),
        ("QUERY_STRING", "a=1"),
        ("CONTENT_TYPE", "application/x-www-form-urlencoded"),
        ("CONTENT_LENGTH", content_length.as_str()),
        ("DOCUMENT_ROOT", root_text.as_str()),
        ("SCRIPT_NAME", "/info.php"),
        ("PATH_INFO", "/more/path"),
        ("PATH_TRANSLATED", path_translated.as_str()),
        ("SCRIPT_FILENAME", script_filename.as_str()),
        ("HTTP_X_SAMPLE", "sample value"),
        ("REDIRECT_STATUS", "200"),
    ];
    let (cgi_output, exit_code) =
        run_cgi_program(&cgi_binary, &["-n"], &environment_items, b"p=2&q=3extra");
    assert_eq!(exit_code, 0);
    assert_eq!(
        cgi_output,
        format!(
            "X-Powered-By: PHP/8.5.13\r\nX-Test: yes\r\nContent-type: text/html; charset=UTF-8\r\n\r\n\
             cgi-fcgi /info.php/more/path /more/path {{\"a\":\"1\"}} {{\"p\":\"2\",\"q\":\"3\"}} {root_text}/info.php sample value\n"
        )
    );
    // cgi.force_redirect: without REDIRECT_STATUS, the alert alone (no
    // headers) and a failure; turned off, the script runs.
    let unredirected_items: Vec<_> = environment_items
        .iter()
        .copied()
        .filter(|(variable_name, _)| *variable_name != "REDIRECT_STATUS")
        .collect();
    let (alert_output, exit_code) = run_cgi_program(&cgi_binary, &["-n"], &unredirected_items, b"");
    assert_eq!(exit_code, 255);
    assert!(
        alert_output.starts_with("<b>Security Alert!</b> The PHP CGI cannot be accessed directly."),
        "{alert_output}"
    );
    let (unforced_output, _) = run_cgi_program(
        &cgi_binary,
        &["-n", "-d", "cgi.force_redirect=0"],
        &unredirected_items,
        b"p=2&q=3",
    );
    assert!(
        unforced_output.contains("cgi-fcgi /info.php"),
        "{unforced_output}"
    );
    // A missing script: 404 and php-cgi's text.
    let missing_filename = format!("{root_text}/missing.php");
    let missing_items: Vec<_> = environment_items
        .iter()
        .copied()
        .map(|(variable_name, variable_value)| match variable_name {
            "SCRIPT_FILENAME" => (variable_name, missing_filename.as_str()),
            "PATH_INFO" => (variable_name, ""),
            _ => (variable_name, variable_value),
        })
        .collect();
    let (missing_output, exit_code) = run_cgi_program(&cgi_binary, &["-n"], &missing_items, b"");
    assert_eq!(exit_code, 255);
    assert!(
        missing_output.starts_with("Status: 404 Not Found\r\n"),
        "{missing_output}"
    );
    assert!(
        missing_output.ends_with("\r\n\r\nNo input file specified.\n"),
        "{missing_output}"
    );
    // A query string that would be options (Apache passes one without
    // `=` as arguments) is not read as options.
    let (injected_output, _) = run_cgi_program(
        &cgi_binary,
        &["-n", "-s"],
        &[
            ("REQUEST_METHOD", "GET"),
            ("QUERY_STRING", "-s"),
            ("SCRIPT_FILENAME", &format!("{root_text}/info.php")),
            ("REDIRECT_STATUS", "200"),
        ],
        b"",
    );
    assert!(injected_output.contains("cgi-fcgi"), "{injected_output}");
    let _ = std::fs::remove_dir_all(&test_dir);
}

/// Runs `parse.php` for a PUT with this body, as php-src's run-tests
/// does `--POST_RAW--` (through php-cgi); the output without headers.
fn run_parse_body_request(
    test_dir: &Path,
    content_type: &str,
    body_bytes: &[u8],
    option_text: &str,
) -> String {
    let cgi_binary = make_cgi_binary(test_dir);
    let script_path = test_dir.join("www/parse.php");
    std::fs::write(
        &script_path,
        format!(
            "<?php try {{ [$post_items, $file_items] = request_parse_body({option_text}); \
             echo json_encode([$post_items, $file_items], JSON_UNESCAPED_SLASHES); \
             foreach ($file_items as $file_item) {{ echo ' |', file_get_contents($file_item['tmp_name']); }} }} \
             catch (Throwable $parse_error) {{ echo get_class($parse_error), ': ', $parse_error->getMessage(); }}"
        ),
    )
    .unwrap();
    let script_text = script_path.display().to_string();
    let content_length = body_bytes.len().to_string();
    let mut environment_items = vec![
        ("REDIRECT_STATUS", "200"),
        ("REQUEST_METHOD", "PUT"),
        ("SCRIPT_FILENAME", script_text.as_str()),
        ("CONTENT_LENGTH", content_length.as_str()),
    ];
    if !content_type.is_empty() {
        environment_items.push(("CONTENT_TYPE", content_type));
    }
    let (cgi_output, _) = run_cgi_program(&cgi_binary, &["-n"], &environment_items, body_bytes);
    cgi_output
        .split_once("\r\n\r\n")
        .map_or(cgi_output.clone(), |(_, body_text)| body_text.to_string())
}

#[test]
fn check_request_parse_body() {
    let test_dir = make_test_dir("parse_body");
    // Each answer is php-cgi 8.5's (php-src's request_parse_body tests).
    assert_eq!(
        run_parse_body_request(
            &test_dir,
            "application/x-www-form-urlencoded",
            b"foo=foo&bar[]=1&bar[]=2",
            ""
        ),
        r#"[{"foo":"foo","bar":["1","2"]},[]]"#
    );
    let boundary_text = "----nphp84000087610663814162942123332";
    let multipart_type = format!("multipart/form-data; boundary={boundary_text}");
    for line_break in ["\r\n", "\n"] {
        let multipart_body = [
            format!("--{boundary_text}"),
            "Content-Disposition: form-data; name=\"title\"".to_string(),
            String::new(),
            "post field data".to_string(),
            format!("--{boundary_text}"),
            "Content-Disposition: form-data; name=\"upload\"; filename=\"dir/original.txt\""
                .to_string(),
            "Content-Type: text/plain".to_string(),
            String::new(),
            "file data".to_string(),
            format!("--{boundary_text}--"),
        ]
        .join(line_break);
        let parse_output =
            run_parse_body_request(&test_dir, &multipart_type, multipart_body.as_bytes(), "");
        let (json_text, file_text) = parse_output.split_once(" |").unwrap();
        assert!(
            json_text.starts_with(
                r#"[{"title":"post field data"},{"upload":{"name":"original.txt","full_path":"original.txt","type":"text/plain","tmp_name":""#
            ),
            "{parse_output}"
        );
        assert!(
            json_text.ends_with(r#"","error":0,"size":9}}]"#),
            "{parse_output}"
        );
        assert_eq!(file_text, "file data");
        // The limits and $options, as php-src's rfc1867.c throws them.
        assert_eq!(
            run_parse_body_request(
                &test_dir,
                &multipart_type,
                multipart_body.as_bytes(),
                "['max_input_vars' => 0]"
            ),
            "RequestParseBodyException: Input variables exceeded 0. To increase the limit change max_input_vars in php.ini."
        );
        assert_eq!(
            run_parse_body_request(
                &test_dir,
                &multipart_type,
                multipart_body.as_bytes(),
                "['MAX_FILE_UPLOADS' => '0']"
            ),
            "RequestParseBodyException: Maximum number of allowable file uploads has been exceeded"
        );
        assert_eq!(
            run_parse_body_request(
                &test_dir,
                &multipart_type,
                multipart_body.as_bytes(),
                "['max_multipart_body_parts' => 1]"
            ),
            "RequestParseBodyException: Multipart body parts limit exceeded 1. To increase the limit change max_multipart_body_parts in php.ini."
        );
    }
    assert_eq!(
        run_parse_body_request(&test_dir, "application/json", b"{}", ""),
        r#"RequestParseBodyException: Content-Type "application/json" is not supported"#
    );
    assert_eq!(
        run_parse_body_request(&test_dir, "", b"", ""),
        "RequestParseBodyException: Request does not provide a content type"
    );
    assert_eq!(
        run_parse_body_request(&test_dir, "multipart/form-data", b"empty", ""),
        "RequestParseBodyException: Missing boundary in multipart/form-data POST data"
    );
    assert_eq!(
        run_parse_body_request(
            &test_dir,
            "multipart/form-data; boundary=\"open",
            b"empty",
            ""
        ),
        "RequestParseBodyException: Invalid boundary in multipart/form-data POST data"
    );
    // A urlencoded body over post_max_size: a warning, and nothing read.
    let size_output = run_parse_body_request(
        &test_dir,
        "application/x-www-form-urlencoded",
        b"a=1",
        "['post_max_size' => 2]",
    );
    assert!(
        size_output.contains(
            "request_parse_body(): POST Content-Length of 3 bytes exceeds the limit of 2 bytes"
        ),
        "{size_output}"
    );
    assert!(size_output.ends_with("[[],[]]"), "{size_output}");
    assert_eq!(
        run_parse_body_request(&test_dir, "text/plain", b"", "['nope' => 1]"),
        r#"ValueError: Invalid key "nope" in $options argument"#
    );
    assert_eq!(
        run_parse_body_request(&test_dir, "text/plain", b"", "[7 => 1]"),
        "ValueError: Invalid integer key in $options argument"
    );
    assert_eq!(
        run_parse_body_request(&test_dir, "text/plain", b"", "['max_input_vars' => []]"),
        "ValueError: Invalid array value in $options argument"
    );
    let _ = std::fs::remove_dir_all(&test_dir);
}

#[test]
fn check_cgi_from_shell() {
    let test_dir = make_test_dir("cgi_shell");
    let cgi_binary = make_cgi_binary(&test_dir);
    let script_path = test_dir.join("www/run.php");
    std::fs::write(&script_path, "<?php echo json_encode($_GET), ' ', getcwd() === __DIR__ ? 'own dir' : 'other dir', \"\\n\";").unwrap();
    let script_text = script_path.display().to_string();
    // The arguments (the script's name too) make the query string.
    let (shell_output, exit_code) =
        run_cgi_program(&cgi_binary, &["-n", &script_text, "a=1", "b=2"], &[], b"");
    assert_eq!(exit_code, 0);
    assert_eq!(
        shell_output,
        format!(
            "X-Powered-By: PHP/8.5.13\r\nContent-type: text/html; charset=UTF-8\r\n\r\n{{\"{}\":\"\",\"a\":\"1\",\"b\":\"2\"}} own dir\n",
            script_text.replace(['.', ' '], "_").replace('/', "\\/")
        )
    );
    let (quiet_output, _) =
        run_cgi_program(&cgi_binary, &["-n", "-q", "-C", &script_text], &[], b"");
    assert!(quiet_output.ends_with("other dir\n"), "{quiet_output}");
    assert!(!quiet_output.contains("X-Powered-By"), "{quiet_output}");
    let (file_output, _) = run_cgi_program(&cgi_binary, &["-n", "-f", &script_text], &[], b"");
    assert_eq!(file_output, "[] own dir\n");
    let (input_output, _) = run_cgi_program(
        &cgi_binary,
        &["-n", "-q"],
        &[],
        b"<?php echo 'from stdin', PHP_EOL;",
    );
    assert_eq!(input_output, "from stdin\n");
    let (version_output, _) = run_cgi_program(&cgi_binary, &["-n", "-v"], &[], b"");
    assert!(
        version_output.starts_with("PHP 8.5.13 (cgi-fcgi) (built: "),
        "{version_output}"
    );
    let (lint_output, exit_code) = run_cgi_program(
        &cgi_binary,
        &["-n", "-l", &script_text, "missing.php"],
        &[],
        b"",
    );
    assert_eq!(
        lint_output,
        format!("No syntax errors detected in {script_text}\nNo input file specified.\n")
    );
    assert_eq!(exit_code, 255);
    let (module_output, _) = run_cgi_program(&cgi_binary, &["-n", "-m"], &[], b"");
    assert!(module_output.contains("\ncgi-fcgi\n"), "{module_output}");
    let (usage_output, exit_code) = run_cgi_program(&cgi_binary, &["-n", "--nope"], &[], b"");
    assert_eq!(exit_code, 1);
    assert!(
        usage_output.starts_with("Usage: php-cgi [-q] [-h]"),
        "{usage_output}"
    );
    let (missing_output, exit_code) =
        run_cgi_program(&cgi_binary, &["-n", "-f", "wrong"], &[], b"");
    assert_eq!(
        (missing_output.as_str(), exit_code),
        ("No input file specified.\n", 255)
    );
    let _ = std::fs::remove_dir_all(&test_dir);
}

#[test]
fn check_cgi_fastcgi_server() {
    let test_dir = make_test_dir("cgi_fastcgi");
    let cgi_binary = make_cgi_binary(&test_dir);
    let document_root = test_dir.join("www");
    std::fs::write(
        document_root.join("index.php"),
        "<?php echo php_sapi_name(), ' ', $_GET['a'], ' ', getallheaders()['X-Sample'], ' ', getmypid();",
    )
    .unwrap();
    std::fs::write(
        document_root.join("slow.php"),
        "<?php usleep(400000); echo 'slow done';",
    )
    .unwrap();
    let port_number = find_free_port();
    let _server_guard = ServerGuard {
        server_process: Command::new(&cgi_binary)
            .args(["-n", "-b", &format!("127.0.0.1:{port_number}")])
            .env("PHP_FCGI_CHILDREN", "3")
            .env("PHP_FCGI_MAX_REQUESTS", "2")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    };
    wait_for_port(port_number);
    let root_text = document_root.display().to_string();
    let index_filename = format!("{root_text}/index.php");
    let index_params = build_cgi_params(&root_text, "/index.php", &index_filename);
    for _ in 0..5 {
        let index_answer = send_fastcgi_request(port_number, &index_params, b"");
        assert!(index_answer.has_ended);
        assert!(
            index_answer.stdout_text.starts_with(
                "X-Powered-By: PHP/8.5.13\r\nContent-type: text/html; charset=UTF-8\r\n\r\ncgi-fcgi 1 sample value "
            ),
            "{}",
            index_answer.stdout_text
        );
    }
    // A missing script: php-cgi's answer, nothing on the error stream.
    let missing_filename = format!("{root_text}/missing.php");
    let missing_answer = send_fastcgi_request(
        port_number,
        &build_cgi_params(&root_text, "/missing.php", &missing_filename),
        b"",
    );
    assert!(
        missing_answer
            .stdout_text
            .starts_with("Status: 404 Not Found\r\n")
            && missing_answer
                .stdout_text
                .ends_with("\r\n\r\nNo input file specified.\n"),
        "{}",
        missing_answer.stdout_text
    );
    assert_eq!(missing_answer.stderr_text, "");
    // FCGI_GET_VALUES: PHP_FCGI_CHILDREN.
    let mut client_stream = TcpStream::connect(("127.0.0.1", port_number)).unwrap();
    let mut values_bytes = Vec::new();
    append_record(
        &mut values_bytes,
        FCGI_GET_VALUES,
        &encode_name_values(&[("FCGI_MAX_CONNS", ""), ("FCGI_MPXS_CONNS", "")]),
    );
    values_bytes[2..4].copy_from_slice(&[0, 0]);
    client_stream.write_all(&values_bytes).unwrap();
    let mut header_bytes = [0u8; 8];
    client_stream.read_exact(&mut header_bytes).unwrap();
    let mut content_bytes = vec![
        0u8;
        usize::from(u16::from_be_bytes([header_bytes[4], header_bytes[5]]))
            + usize::from(header_bytes[6])
    ];
    client_stream.read_exact(&mut content_bytes).unwrap();
    let values_text = String::from_utf8_lossy(&content_bytes);
    assert!(
        values_text.contains("FCGI_MAX_CONNS3") && values_text.contains("FCGI_MPXS_CONNS0"),
        "{values_text}"
    );
    // Three workers: three slow requests at once take one request's time.
    let slow_filename = format!("{root_text}/slow.php");
    let started_at = Instant::now();
    let thread_items: Vec<_> = (0..3)
        .map(|_| {
            let root_text = root_text.clone();
            let slow_filename = slow_filename.clone();
            std::thread::spawn(move || {
                send_fastcgi_request(
                    port_number,
                    &build_cgi_params(&root_text, "/slow.php", &slow_filename),
                    b"",
                )
                .stdout_text
            })
        })
        .collect();
    for request_thread in thread_items {
        assert!(request_thread.join().unwrap().ends_with("slow done"));
    }
    assert!(started_at.elapsed() < Duration::from_millis(1100));
    let _ = std::fs::remove_dir_all(&test_dir);
}

/// The web server starts php-cgi with the listening socket as its
/// standard input (lighttpd, mod_fcgid); without PHP_FCGI_CHILDREN it is
/// one process that ends after PHP_FCGI_MAX_REQUESTS requests.
#[test]
fn check_cgi_socket_on_standard_input() {
    let test_dir = make_test_dir("cgi_stdin_socket");
    let cgi_binary = make_cgi_binary(&test_dir);
    let document_root = test_dir.join("www");
    std::fs::write(document_root.join("index.php"), "<?php echo 'served';").unwrap();
    let tcp_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port_number = tcp_listener.local_addr().unwrap().port();
    let mut server_guard = ServerGuard {
        server_process: Command::new(&cgi_binary)
            .arg("-n")
            .env("PHP_FCGI_MAX_REQUESTS", "2")
            .env("FCGI_WEB_SERVER_ADDRS", "127.0.0.1")
            .stdin(Stdio::from(std::os::fd::OwnedFd::from(tcp_listener)))
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    };
    let root_text = document_root.display().to_string();
    let index_filename = format!("{root_text}/index.php");
    let index_params = build_cgi_params(&root_text, "/index.php", &index_filename);
    for _ in 0..2 {
        let index_answer = send_fastcgi_request(port_number, &index_params, b"");
        assert!(index_answer.stdout_text.ends_with("\r\n\r\nserved"));
    }
    let started_at = Instant::now();
    let exit_status = loop {
        if let Some(exit_status) = server_guard.server_process.try_wait().unwrap() {
            break exit_status;
        }
        assert!(
            started_at.elapsed() < Duration::from_secs(10),
            "php-cgi didn't end"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(exit_status.success());
    let _ = std::fs::remove_dir_all(&test_dir);
}

// ---- HTTP ----

/// A response as read: status line, headers, body (de-chunked).
#[derive(Debug)]
struct HttpAnswer {
    status_line: String,
    header_items: Vec<(String, String)>,
    body_bytes: Vec<u8>,
}

impl HttpAnswer {
    fn find_header(&self, header_name: &str) -> Option<&str> {
        self.header_items
            .iter()
            .find(|(item_name, _)| item_name.eq_ignore_ascii_case(header_name))
            .map(|(_, header_value)| header_value.as_str())
    }

    fn read_body_text(&self) -> String {
        String::from_utf8_lossy(&self.body_bytes).into_owned()
    }
}

/// Reads one response from a connection, by its framing.
fn read_http_answer(connection_reader: &mut BufReader<TcpStream>, is_head: bool) -> HttpAnswer {
    let mut status_line = String::new();
    connection_reader.read_line(&mut status_line).unwrap();
    let mut header_items = Vec::new();
    loop {
        let mut header_line = String::new();
        connection_reader.read_line(&mut header_line).unwrap();
        let header_line = header_line.trim_end();
        if header_line.is_empty() {
            break;
        }
        let (header_name, header_value) = header_line.split_once(':').unwrap();
        header_items.push((header_name.to_string(), header_value.trim().to_string()));
    }
    let mut http_answer = HttpAnswer {
        status_line: status_line.trim_end().to_string(),
        header_items,
        body_bytes: Vec::new(),
    };
    let status_code: u32 = http_answer.status_line[9..12].parse().unwrap();
    if is_head || status_code == 304 || status_code == 204 || status_code == 100 {
        return http_answer;
    }
    if http_answer.find_header("transfer-encoding") == Some("chunked") {
        loop {
            let mut size_line = String::new();
            connection_reader.read_line(&mut size_line).unwrap();
            let chunk_size = usize::from_str_radix(size_line.trim(), 16).unwrap();
            let mut chunk_bytes = vec![0u8; chunk_size + 2];
            connection_reader.read_exact(&mut chunk_bytes).unwrap();
            if chunk_size == 0 {
                break;
            }
            http_answer
                .body_bytes
                .extend_from_slice(&chunk_bytes[..chunk_size]);
        }
    } else if let Some(content_length) = http_answer.find_header("content-length") {
        let mut body_bytes = vec![0u8; content_length.parse().unwrap()];
        connection_reader.read_exact(&mut body_bytes).unwrap();
        http_answer.body_bytes = body_bytes;
    } else {
        connection_reader
            .read_to_end(&mut http_answer.body_bytes)
            .unwrap();
    }
    http_answer
}

fn open_http_connection(port_number: u16) -> BufReader<TcpStream> {
    let tcp_stream = TcpStream::connect(("127.0.0.1", port_number)).unwrap();
    tcp_stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    BufReader::new(tcp_stream)
}

fn send_http_request(
    connection_reader: &mut BufReader<TcpStream>,
    request_text: &str,
) -> HttpAnswer {
    connection_reader
        .get_mut()
        .write_all(request_text.as_bytes())
        .unwrap();
    read_http_answer(connection_reader, request_text.starts_with("HEAD "))
}

/// `nphp serve` on a free port, with the test hooks.
fn start_nphp_serve(test_dir: &Path, extra_arg_items: &[&str]) -> (ServerGuard, u16) {
    let port_number = find_free_port();
    let log_file = std::fs::File::create(test_dir.join("serve.log")).unwrap();
    let server_guard = ServerGuard {
        server_process: Command::new(env!("CARGO_BIN_EXE_nphp"))
            .args([
                "serve",
                "-n",
                "--listen",
                &format!("127.0.0.1:{port_number}"),
                "--root",
            ])
            .arg(test_dir.join("www"))
            .args(extra_arg_items)
            .env("NPHP_FPM_TEST_HOOKS", "1")
            .stdout(Stdio::null())
            .stderr(log_file)
            .spawn()
            .unwrap(),
    };
    wait_for_port(port_number);
    (server_guard, port_number)
}

#[test]
fn check_serve_answers_scripts_and_files() {
    let test_dir = make_test_dir("serve_basic");
    let document_root = test_dir.join("www");
    std::fs::write(
        document_root.join("index.php"),
        "<?php header('X-Uri: ' . $_SERVER['REQUEST_URI']); echo php_sapi_name(), ' ', $_SERVER['SCRIPT_NAME'], ' ', $_SERVER['PATH_INFO'] ?? '-', ' ', json_encode($_POST), ' ', getallheaders()['X-Sample'] ?? '-';",
    )
    .unwrap();
    std::fs::write(
        document_root.join("stream.php"),
        "<?php echo 'first part'; flush(); echo str_repeat('y', 20000);",
    )
    .unwrap();
    std::fs::write(document_root.join("style.css"), "body { color: red; }\n").unwrap();
    std::fs::write(document_root.join(".env"), "SECRET=1").unwrap();
    std::fs::create_dir_all(document_root.join(".well-known")).unwrap();
    std::fs::write(document_root.join(".well-known/check.txt"), "known").unwrap();
    std::fs::create_dir_all(document_root.join("admin")).unwrap();
    std::fs::write(document_root.join("admin/index.php"), "<?php echo 'admin';").unwrap();
    let (_server_guard, port_number) = start_nphp_serve(&test_dir, &["--workers", "2"]);
    // Several requests on one kept-alive connection.
    let mut connection_reader = open_http_connection(port_number);
    let script_answer = send_http_request(
        &mut connection_reader,
        "GET /blog/2026/post HTTP/1.1\r\nHost: x\r\nX-Sample: sample\r\n\r\n",
    );
    assert_eq!(script_answer.status_line, "HTTP/1.1 200 OK");
    assert_eq!(script_answer.find_header("X-Uri"), Some("/blog/2026/post"));
    assert_eq!(
        script_answer.read_body_text(),
        "nphp-serve /index.php /blog/2026/post [] sample"
    );
    // The whole body was known at the end: its length, no chunks.
    assert_eq!(
        script_answer.find_header("Content-Length"),
        Some(script_answer.body_bytes.len().to_string().as_str())
    );
    let post_answer = send_http_request(
        &mut connection_reader,
        "POST /index.php HTTP/1.1\r\nHost: x\r\nContent-Type: application/x-www-form-urlencoded\r\nTransfer-Encoding: chunked\r\n\r\n3\r\np=1\r\n4\r\n&q=2\r\n0\r\n\r\n",
    );
    assert_eq!(
        post_answer.read_body_text(),
        "nphp-serve /index.php - {\"p\":\"1\",\"q\":\"2\"} -"
    );
    let stream_answer = send_http_request(
        &mut connection_reader,
        "GET /stream.php HTTP/1.1\r\nHost: x\r\n\r\n",
    );
    assert_eq!(
        stream_answer.find_header("Transfer-Encoding"),
        Some("chunked")
    );
    assert_eq!(stream_answer.body_bytes.len(), 20010);
    let file_answer = send_http_request(
        &mut connection_reader,
        "GET /style.css HTTP/1.1\r\nHost: x\r\n\r\n",
    );
    assert_eq!(file_answer.status_line, "HTTP/1.1 200 OK");
    assert_eq!(
        file_answer.find_header("Content-Type"),
        Some("text/css; charset=UTF-8")
    );
    assert_eq!(file_answer.read_body_text(), "body { color: red; }\n");
    let entity_tag = file_answer.find_header("ETag").unwrap().to_string();
    let last_modified = file_answer
        .find_header("Last-Modified")
        .unwrap()
        .to_string();
    let not_modified_answer = send_http_request(
        &mut connection_reader,
        &format!("GET /style.css HTTP/1.1\r\nHost: x\r\nIf-None-Match: {entity_tag}\r\n\r\n"),
    );
    assert_eq!(not_modified_answer.status_line, "HTTP/1.1 304 Not Modified");
    let since_answer = send_http_request(
        &mut connection_reader,
        &format!(
            "GET /style.css HTTP/1.1\r\nHost: x\r\nIf-Modified-Since: {last_modified}\r\n\r\n"
        ),
    );
    assert_eq!(since_answer.status_line, "HTTP/1.1 304 Not Modified");
    let range_answer = send_http_request(
        &mut connection_reader,
        "GET /style.css HTTP/1.1\r\nHost: x\r\nRange: bytes=7-11\r\n\r\n",
    );
    assert_eq!(range_answer.status_line, "HTTP/1.1 206 Partial Content");
    assert_eq!(
        range_answer.find_header("Content-Range"),
        Some("bytes 7-11/21")
    );
    assert_eq!(range_answer.read_body_text(), "color");
    let unsatisfiable_answer = send_http_request(
        &mut connection_reader,
        "GET /style.css HTTP/1.1\r\nHost: x\r\nRange: bytes=500-\r\n\r\n",
    );
    assert_eq!(
        unsatisfiable_answer.status_line,
        "HTTP/1.1 416 Requested Range Not Satisfiable"
    );
    let head_answer = send_http_request(
        &mut connection_reader,
        "HEAD /style.css HTTP/1.1\r\nHost: x\r\n\r\n",
    );
    assert_eq!(head_answer.find_header("Content-Length"), Some("21"));
    let hidden_answer = send_http_request(
        &mut connection_reader,
        "GET /.env HTTP/1.1\r\nHost: x\r\n\r\n",
    );
    assert_eq!(hidden_answer.status_line, "HTTP/1.1 403 Forbidden");
    let known_answer = send_http_request(
        &mut connection_reader,
        "GET /.well-known/check.txt HTTP/1.1\r\nHost: x\r\n\r\n",
    );
    assert_eq!(known_answer.read_body_text(), "known");
    // A folder without its slash is redirected to it.
    let folder_answer = send_http_request(
        &mut connection_reader,
        "GET /admin?x=1 HTTP/1.1\r\nHost: x\r\n\r\n",
    );
    assert_eq!(folder_answer.status_line, "HTTP/1.1 301 Moved Permanently");
    assert_eq!(folder_answer.find_header("Location"), Some("/admin/?x=1"));
    let index_answer = send_http_request(
        &mut connection_reader,
        "GET /admin/ HTTP/1.1\r\nHost: x\r\n\r\n",
    );
    assert_eq!(index_answer.read_body_text(), "admin");
    let method_answer = send_http_request(
        &mut connection_reader,
        "DELETE /style.css HTTP/1.1\r\nHost: x\r\n\r\n",
    );
    assert_eq!(method_answer.status_line, "HTTP/1.1 405 Method Not Allowed");
    // Expect: 100-continue gets its interim answer before the body.
    let mut continue_reader = open_http_connection(port_number);
    continue_reader
        .get_mut()
        .write_all(b"POST /index.php HTTP/1.1\r\nHost: x\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: 3\r\nExpect: 100-continue\r\n\r\n")
        .unwrap();
    let interim_answer = read_http_answer(&mut continue_reader, false);
    assert_eq!(interim_answer.status_line, "HTTP/1.1 100 Continue");
    continue_reader.get_mut().write_all(b"z=9").unwrap();
    let continued_answer = read_http_answer(&mut continue_reader, false);
    assert!(continued_answer.read_body_text().contains("{\"z\":\"9\"}"));
    // HTTP/1.0 without keep-alive: the server closes.
    let mut old_reader = open_http_connection(port_number);
    let old_answer = send_http_request(&mut old_reader, "GET /index.php HTTP/1.0\r\n\r\n");
    assert_eq!(old_answer.find_header("Connection"), Some("close"));
    let _ = std::fs::remove_dir_all(&test_dir);
}

/// flush() and fastcgi_finish_request() reach the client while the script
/// still runs; a client that went away is seen; a panic ends only its
/// worker.
/// `nphp serve`'s request limits: a body past `--max-body-size` (413), a
/// head past `--max-header-size` or `--max-header-count` (431), framing
/// that can't be trusted (400), and a client too slow to send its head
/// (408); the server goes on serving.
#[test]
fn check_serve_request_limits() {
    let test_dir = make_test_dir("serve_limits");
    let document_root = test_dir.join("www");
    std::fs::write(
        document_root.join("ok.php"),
        "<?php echo 'ok ', strlen(file_get_contents('php://input'));",
    )
    .unwrap();
    let (_server_guard, port_number) = start_nphp_serve(
        &test_dir,
        &[
            "--workers",
            "2",
            "--max-body-size",
            "1K",
            "--max-header-size",
            "2K",
            "--max-header-count",
            "10",
            "--request-timeout",
            "1",
        ],
    );
    let read_status = |request_bytes: &[u8]| {
        let mut connection_reader = open_http_connection(port_number);
        connection_reader
            .get_mut()
            .write_all(request_bytes)
            .unwrap();
        read_http_answer(&mut connection_reader, false).status_line
    };
    let body_text = "x".repeat(1000);
    assert_eq!(
        read_status(
            format!("POST /ok.php HTTP/1.1\r\nHost: x\r\nContent-Length: 1000\r\n\r\n{body_text}")
                .as_bytes()
        ),
        "HTTP/1.1 200 OK"
    );
    for (request_text, expected_status) in [
        (
            "POST /ok.php HTTP/1.1\r\nHost: x\r\nContent-Length: 4096\r\n\r\n".to_string(),
            "HTTP/1.1 413 Request Entity Too Large",
        ),
        (
            "POST /ok.php HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n800\r\n"
                .to_string()
                + &"y".repeat(2048)
                + "\r\n0\r\n\r\n",
            "HTTP/1.1 413 Request Entity Too Large",
        ),
        (
            "POST /ok.php HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffffffff\r\nab\r\n"
                .to_string(),
            "HTTP/1.1 413 Request Entity Too Large",
        ),
        (
            format!(
                "GET /ok.php HTTP/1.1\r\nHost: x\r\nX-Long: {}\r\n\r\n",
                "z".repeat(4096)
            ),
            "HTTP/1.1 431 Request Header Fields Too Large",
        ),
        (
            format!(
                "GET /ok.php HTTP/1.1\r\nHost: x\r\n{}\r\n",
                "X-Many: 1\r\n".repeat(12)
            ),
            "HTTP/1.1 431 Request Header Fields Too Large",
        ),
        (
            "POST /ok.php HTTP/1.1\r\nHost: x\r\nContent-Length: 3\r\nContent-Length: 4\r\n\r\nabcd"
                .to_string(),
            "HTTP/1.1 400 Bad Request",
        ),
        (
            "POST /ok.php HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked, gzip\r\n\r\n"
                .to_string(),
            "HTTP/1.1 400 Bad Request",
        ),
        (
            "GET /ok.php HTTP/1.1\r\nHost: x\r\nX-Slow: never ends".to_string(),
            "HTTP/1.1 408 Request Timeout",
        ),
    ] {
        assert_eq!(
            read_status(request_text.as_bytes()),
            expected_status,
            "{}",
            &request_text[..request_text.len().min(80)]
        );
    }
    let mut connection_reader = open_http_connection(port_number);
    let ok_answer = send_http_request(
        &mut connection_reader,
        "GET /ok.php HTTP/1.1\r\nHost: x\r\n\r\n",
    );
    assert_eq!(ok_answer.read_body_text(), "ok 0");
    let _ = std::fs::remove_dir_all(&test_dir);
}

#[test]
fn check_serve_streams_and_survives() {
    let test_dir = make_test_dir("serve_stream");
    let document_root = test_dir.join("www");
    let marker_path = test_dir.join("aborted.txt");
    std::fs::write(
        document_root.join("flush.php"),
        "<?php echo 'early'; flush(); sleep(2); echo 'late';",
    )
    .unwrap();
    std::fs::write(
        document_root.join("finish.php"),
        "<?php echo 'finished'; fastcgi_finish_request(); sleep(2); echo 'nowhere';",
    )
    .unwrap();
    std::fs::write(
        document_root.join("abort.php"),
        format!(
            "<?php ignore_user_abort(true); for ($i = 0; $i < 50; $i++) {{ echo str_repeat('a', 10000); flush(); usleep(50000); if (connection_aborted()) {{ file_put_contents('{}', 'aborted'); break; }} }}",
            marker_path.display()
        ),
    )
    .unwrap();
    std::fs::write(
        document_root.join("panic.php"),
        "<?php nphp_fpm_test_panic();",
    )
    .unwrap();
    std::fs::write(document_root.join("ok.php"), "<?php echo 'ok';").unwrap();
    let (_server_guard, port_number) = start_nphp_serve(&test_dir, &["--workers", "2"]);
    for (script_name, early_text) in [("flush.php", "early"), ("finish.php", "finished")] {
        let started_at = Instant::now();
        let mut connection_reader = open_http_connection(port_number);
        connection_reader
            .get_mut()
            .write_all(format!("GET /{script_name} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes())
            .unwrap();
        let mut received_text = String::new();
        while !received_text.contains(early_text) {
            let mut read_buffer = [0u8; 4096];
            let read_size = connection_reader.get_mut().read(&mut read_buffer).unwrap();
            assert!(read_size > 0);
            received_text.push_str(&String::from_utf8_lossy(&read_buffer[..read_size]));
        }
        assert!(
            started_at.elapsed() < Duration::from_millis(1500),
            "{script_name} came late"
        );
    }
    // The client goes away: the script sees it.
    {
        let mut connection_reader = open_http_connection(port_number);
        connection_reader
            .get_mut()
            .write_all(b"GET /abort.php HTTP/1.1\r\nHost: x\r\n\r\n")
            .unwrap();
        let mut read_buffer = [0u8; 4096];
        let _ = connection_reader.get_mut().read(&mut read_buffer).unwrap();
    }
    let started_at = Instant::now();
    while !marker_path.exists() {
        assert!(
            started_at.elapsed() < Duration::from_secs(10),
            "connection_aborted() never saw the client go"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    // A panic closes its connection; the server goes on.
    let mut panic_reader = open_http_connection(port_number);
    panic_reader
        .get_mut()
        .write_all(b"GET /panic.php HTTP/1.1\r\nHost: x\r\n\r\n")
        .unwrap();
    let mut panic_bytes = Vec::new();
    let _ = panic_reader.read_to_end(&mut panic_bytes);
    assert!(panic_bytes.is_empty());
    for _ in 0..4 {
        let mut connection_reader = open_http_connection(port_number);
        let ok_answer = send_http_request(
            &mut connection_reader,
            "GET /ok.php HTTP/1.1\r\nHost: x\r\n\r\n",
        );
        assert_eq!(ok_answer.read_body_text(), "ok");
    }
    let log_text = std::fs::read_to_string(test_dir.join("serve.log")).unwrap();
    assert!(
        log_text.contains("panicked (nphp_fpm_test_panic() was called)"),
        "{log_text}"
    );
    let _ = std::fs::remove_dir_all(&test_dir);
}

/// WordPress's cron and Site Health call the site from inside a request:
/// with two workers that works, even while other clients keep idle
/// connections open (they hold no worker).
#[test]
fn check_serve_loopback_with_idle_connections() {
    let test_dir = make_test_dir("serve_loopback");
    let document_root = test_dir.join("www");
    let (_server_guard, port_number) = start_nphp_serve(&test_dir, &["--workers", "2"]);
    std::fs::write(
        document_root.join("index.php"),
        format!(
            "<?php if (isset($_GET['inner'])) {{ echo 'inner ok'; return; }} \
             $curlHandle = curl_init('http://127.0.0.1:{port_number}/?inner=1'); \
             curl_setopt($curlHandle, CURLOPT_RETURNTRANSFER, true); \
             curl_setopt($curlHandle, CURLOPT_TIMEOUT, 5); \
             echo 'outer: ', curl_exec($curlHandle);"
        ),
    )
    .unwrap();
    let mut idle_reader_items: Vec<_> = (0..4).map(|_| open_http_connection(port_number)).collect();
    for idle_reader in &mut idle_reader_items {
        let warm_answer =
            send_http_request(idle_reader, "GET /?inner=1 HTTP/1.1\r\nHost: x\r\n\r\n");
        assert_eq!(warm_answer.read_body_text(), "inner ok");
    }
    let mut connection_reader = open_http_connection(port_number);
    let loopback_answer =
        send_http_request(&mut connection_reader, "GET / HTTP/1.1\r\nHost: x\r\n\r\n");
    assert_eq!(loopback_answer.read_body_text(), "outer: inner ok");
    drop(idle_reader_items);
    let _ = std::fs::remove_dir_all(&test_dir);
}

/// `nphp -S` with PHP_CLI_SERVER_WORKERS runs requests at the same time
/// on its threads, with a router that declines static files.
#[test]
fn check_builtin_server_workers_and_router() {
    let test_dir = make_test_dir("builtin_workers");
    let document_root = test_dir.join("www");
    std::fs::write(
        document_root.join("slow.php"),
        "<?php usleep(500000); echo 'slow';",
    )
    .unwrap();
    std::fs::write(document_root.join("data.txt"), "static text").unwrap();
    std::fs::write(
        test_dir.join("router.php"),
        "<?php if (str_ends_with($_SERVER['REQUEST_URI'], '.txt')) { return false; } if ($_SERVER['REQUEST_URI'] === '/routed') { echo 'routed ', php_sapi_name(); return; } return false;",
    )
    .unwrap();
    let port_number = find_free_port();
    let _server_guard = ServerGuard {
        server_process: Command::new(env!("CARGO_BIN_EXE_nphp"))
            .args(["-n", "-S", &format!("127.0.0.1:{port_number}"), "-t"])
            .arg(&document_root)
            .arg(test_dir.join("router.php"))
            .env("PHP_CLI_SERVER_WORKERS", "3")
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    };
    wait_for_port(port_number);
    let started_at = Instant::now();
    let thread_items: Vec<_> = (0..3)
        .map(|_| {
            std::thread::spawn(move || {
                let mut connection_reader = open_http_connection(port_number);
                send_http_request(
                    &mut connection_reader,
                    "GET /slow.php HTTP/1.1\r\nHost: x\r\n\r\n",
                )
                .read_body_text()
            })
        })
        .collect();
    for request_thread in thread_items {
        assert_eq!(request_thread.join().unwrap(), "slow");
    }
    assert!(started_at.elapsed() < Duration::from_millis(1400));
    let mut connection_reader = open_http_connection(port_number);
    let routed_answer = send_http_request(
        &mut connection_reader,
        "GET /routed HTTP/1.1\r\nHost: x\r\n\r\n",
    );
    assert_eq!(routed_answer.find_header("Connection"), Some("close"));
    assert_eq!(routed_answer.read_body_text(), "routed cli-server");
    let mut connection_reader = open_http_connection(port_number);
    let file_answer = send_http_request(
        &mut connection_reader,
        "GET /data.txt HTTP/1.1\r\nHost: x\r\n\r\n",
    );
    assert_eq!(file_answer.read_body_text(), "static text");
    let _ = std::fs::remove_dir_all(&test_dir);
}
