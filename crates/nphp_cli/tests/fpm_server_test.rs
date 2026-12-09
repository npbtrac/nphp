//! `nphp fpm`, driven by a FastCGI client as nginx drives php-fpm.
//!
//! Each test starts its own server (a free TCP port, or a Unix socket) and
//! sends real FastCGI requests: the request lifecycle (headers, status,
//! `flush()`, `fastcgi_finish_request()`, shutdown functions), the limits
//! (`max_execution_time`, `memory_limit`, `post_max_size`, uploads), the
//! workers (a panic, `pm.max_requests`, clean state between requests,
//! requests in parallel), the shared bytecode cache and its OPcache API.
//!
//! When `php-fpm8.5` (or `php-fpm`) is installed, the same requests also go
//! to it and the answers must match byte for byte (`$_SERVER` included);
//! `NPHP_REQUIRE_PHP_FPM=1` makes a missing php-fpm a failure.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const FCGI_BEGIN_REQUEST: u8 = 1;
const FCGI_END_REQUEST: u8 = 3;
const FCGI_PARAMS: u8 = 4;
const FCGI_STDIN: u8 = 5;
const FCGI_STDOUT: u8 = 6;
const FCGI_STDERR: u8 = 7;
const FCGI_GET_VALUES: u8 = 9;
const FCGI_GET_VALUES_RESULT: u8 = 10;

/// Where a server listens.
#[derive(Clone)]
enum ServerAddress {
    Tcp(String),
    Unix(PathBuf),
}

/// A connection to a server.
enum ClientStream {
    Tcp(std::net::TcpStream),
    Unix(std::os::unix::net::UnixStream),
}

impl Read for ClientStream {
    fn read(&mut self, read_buffer: &mut [u8]) -> std::io::Result<usize> {
        match self {
            ClientStream::Tcp(tcp_stream) => tcp_stream.read(read_buffer),
            ClientStream::Unix(unix_stream) => unix_stream.read(read_buffer),
        }
    }
}

impl Write for ClientStream {
    fn write(&mut self, write_bytes: &[u8]) -> std::io::Result<usize> {
        match self {
            ClientStream::Tcp(tcp_stream) => tcp_stream.write(write_bytes),
            ClientStream::Unix(unix_stream) => unix_stream.write(write_bytes),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn connect_client(server_address: &ServerAddress) -> std::io::Result<ClientStream> {
    let client_stream = match server_address {
        ServerAddress::Tcp(socket_address) => {
            ClientStream::Tcp(std::net::TcpStream::connect(socket_address)?)
        }
        ServerAddress::Unix(socket_path) => {
            ClientStream::Unix(std::os::unix::net::UnixStream::connect(socket_path)?)
        }
    };
    let read_timeout = Some(Duration::from_secs(60));
    match &client_stream {
        ClientStream::Tcp(tcp_stream) => tcp_stream.set_read_timeout(read_timeout)?,
        ClientStream::Unix(unix_stream) => unix_stream.set_read_timeout(read_timeout)?,
    }
    Ok(client_stream)
}

fn append_record(
    output_bytes: &mut Vec<u8>,
    record_type: u8,
    request_id: u16,
    content_bytes: &[u8],
) {
    let mut chunk_items: Vec<&[u8]> = content_bytes.chunks(0xfff8).collect();
    if chunk_items.is_empty() {
        chunk_items.push(&[]);
    }
    for content_chunk in chunk_items {
        let padding_length = (8 - content_chunk.len() % 8) % 8;
        output_bytes.extend_from_slice(&[1, record_type]);
        output_bytes.extend_from_slice(&request_id.to_be_bytes());
        output_bytes.extend_from_slice(&(content_chunk.len() as u16).to_be_bytes());
        output_bytes.extend_from_slice(&[padding_length as u8, 0]);
        output_bytes.extend_from_slice(content_chunk);
        output_bytes.extend(std::iter::repeat_n(0u8, padding_length));
    }
}

fn append_name_value(output_bytes: &mut Vec<u8>, name_bytes: &[u8], value_bytes: &[u8]) {
    for length_value in [name_bytes.len(), value_bytes.len()] {
        if length_value < 128 {
            output_bytes.push(length_value as u8);
        } else {
            output_bytes.extend_from_slice(&((length_value as u32) | 0x8000_0000).to_be_bytes());
        }
    }
    output_bytes.extend_from_slice(name_bytes);
    output_bytes.extend_from_slice(value_bytes);
}

/// The bytes of one request.
fn encode_request(
    request_id: u16,
    parameter_items: &[(String, String)],
    request_body: &[u8],
    is_keeping: bool,
) -> Vec<u8> {
    let mut request_bytes = Vec::new();
    append_record(
        &mut request_bytes,
        FCGI_BEGIN_REQUEST,
        request_id,
        &[0, 1, u8::from(is_keeping), 0, 0, 0, 0, 0],
    );
    let mut parameter_bytes = Vec::new();
    for (parameter_name, parameter_value) in parameter_items {
        append_name_value(
            &mut parameter_bytes,
            parameter_name.as_bytes(),
            parameter_value.as_bytes(),
        );
    }
    append_record(
        &mut request_bytes,
        FCGI_PARAMS,
        request_id,
        &parameter_bytes,
    );
    append_record(&mut request_bytes, FCGI_PARAMS, request_id, &[]);
    if !request_body.is_empty() {
        append_record(&mut request_bytes, FCGI_STDIN, request_id, request_body);
    }
    append_record(&mut request_bytes, FCGI_STDIN, request_id, &[]);
    request_bytes
}

/// What came back.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FastCgiAnswer {
    /// Every record but the end, in order (type, content).
    record_items: Vec<(u8, Vec<u8>)>,
    /// `FCGI_END_REQUEST`'s application status and protocol status.
    end_status: Option<(u32, u8)>,
}

impl FastCgiAnswer {
    fn read_stdout(&self) -> Vec<u8> {
        self.record_items
            .iter()
            .filter(|(record_type, _)| *record_type == FCGI_STDOUT)
            .flat_map(|(_, content_bytes)| content_bytes.clone())
            .collect()
    }

    fn read_stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.read_stdout()).into_owned()
    }

    fn read_stderr_text(&self) -> String {
        String::from_utf8_lossy(
            &self
                .record_items
                .iter()
                .filter(|(record_type, _)| *record_type == FCGI_STDERR)
                .flat_map(|(_, content_bytes)| content_bytes.clone())
                .collect::<Vec<u8>>(),
        )
        .into_owned()
    }

    /// The body after the CGI headers.
    fn read_body_text(&self) -> String {
        let stdout_text = self.read_stdout_text();
        match stdout_text.split_once("\r\n\r\n") {
            Some((_, body_text)) => body_text.to_string(),
            None => stdout_text,
        }
    }
}

/// Reads records until `FCGI_END_REQUEST` or the end of the stream.
fn read_answer(client_stream: &mut ClientStream) -> FastCgiAnswer {
    let mut record_items = Vec::new();
    let mut end_status = None;
    loop {
        let mut header_bytes = [0u8; 8];
        if client_stream.read_exact(&mut header_bytes).is_err() {
            break;
        }
        let content_length = usize::from(u16::from_be_bytes([header_bytes[4], header_bytes[5]]));
        let mut content_bytes = vec![0u8; content_length + usize::from(header_bytes[6])];
        if client_stream.read_exact(&mut content_bytes).is_err() {
            break;
        }
        content_bytes.truncate(content_length);
        if header_bytes[1] == FCGI_END_REQUEST {
            end_status = Some((
                u32::from_be_bytes([
                    content_bytes[0],
                    content_bytes[1],
                    content_bytes[2],
                    content_bytes[3],
                ]),
                content_bytes[4],
            ));
            break;
        }
        // Consecutive records of a stream are one stream: join them, so
        // where output was cut into records doesn't matter.
        match record_items.last_mut() {
            Some((last_type, last_content)) if *last_type == header_bytes[1] => {
                let last_content: &mut Vec<u8> = last_content;
                last_content.extend_from_slice(&content_bytes);
            }
            _ => record_items.push((header_bytes[1], content_bytes)),
        }
    }
    FastCgiAnswer {
        record_items,
        end_status,
    }
}

fn send_request(
    server_address: &ServerAddress,
    parameter_items: &[(String, String)],
    request_body: &[u8],
) -> FastCgiAnswer {
    let mut client_stream = connect_client(server_address).expect("the server accepts");
    client_stream
        .write_all(&encode_request(1, parameter_items, request_body, false))
        .expect("the request is sent");
    read_answer(&mut client_stream)
}

/// nginx's `fastcgi_params` and `SCRIPT_FILENAME` for `uri` (path and
/// query) under `document_root`.
fn build_nginx_params(document_root: &Path, request_uri: &str) -> Vec<(String, String)> {
    let (uri_path, query_string) = request_uri.split_once('?').unwrap_or((request_uri, ""));
    let root_text = document_root.display().to_string();
    [
        ("QUERY_STRING", query_string.to_string()),
        ("REQUEST_METHOD", "GET".to_string()),
        ("CONTENT_TYPE", String::new()),
        ("CONTENT_LENGTH", String::new()),
        ("SCRIPT_NAME", uri_path.to_string()),
        ("REQUEST_URI", request_uri.to_string()),
        ("DOCUMENT_URI", uri_path.to_string()),
        ("DOCUMENT_ROOT", root_text.clone()),
        ("SERVER_PROTOCOL", "HTTP/1.1".to_string()),
        ("REQUEST_SCHEME", "http".to_string()),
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
    ]
    .into_iter()
    .map(|(parameter_name, parameter_value)| (parameter_name.to_string(), parameter_value))
    .collect()
}

fn set_parameter(
    parameter_items: &mut Vec<(String, String)>,
    parameter_name: &str,
    parameter_value: &str,
) {
    match parameter_items
        .iter_mut()
        .find(|(item_name, _)| item_name == parameter_name)
    {
        Some(parameter_item) => parameter_item.1 = parameter_value.to_string(),
        None => parameter_items.push((parameter_name.to_string(), parameter_value.to_string())),
    }
}

fn build_post_params(
    document_root: &Path,
    request_uri: &str,
    content_type: &str,
    request_body: &[u8],
) -> Vec<(String, String)> {
    let mut parameter_items = build_nginx_params(document_root, request_uri);
    set_parameter(&mut parameter_items, "REQUEST_METHOD", "POST");
    set_parameter(&mut parameter_items, "CONTENT_TYPE", content_type);
    set_parameter(
        &mut parameter_items,
        "CONTENT_LENGTH",
        &request_body.len().to_string(),
    );
    parameter_items
}

/// A running FastCGI server, stopped when dropped.
struct RunningServer {
    server_process: Child,
    server_address: ServerAddress,
    log_path: PathBuf,
}

impl Drop for RunningServer {
    /// SIGTERM, so php-fpm's master stops its workers too.
    fn drop(&mut self) {
        // SAFETY: signals the server process this test started.
        unsafe {
            libc::kill(self.server_process.id() as libc::pid_t, libc::SIGTERM);
        }
        let _ = self.server_process.wait();
    }
}

impl RunningServer {
    fn read_log_text(&self) -> String {
        std::fs::read_to_string(&self.log_path).unwrap_or_default()
    }
}

/// A folder for one test's files.
fn make_test_dir(test_name: &str) -> PathBuf {
    let test_dir =
        std::env::temp_dir().join(format!("nphp-fpm-test-{}-{test_name}", std::process::id()));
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

/// Writes a script with a modification time far enough in the past for
/// OPcache's `file_update_protection` (2 seconds) to cache it.
fn write_script(document_root: &Path, file_name: &str, source_text: &str) {
    let file_path = document_root.join(file_name);
    std::fs::write(&file_path, source_text).unwrap();
    set_old_mtime(&file_path, 60);
}

fn set_old_mtime(file_path: &Path, age_seconds: u64) {
    let old_time = std::time::SystemTime::now() - Duration::from_secs(age_seconds);
    std::fs::File::options()
        .write(true)
        .open(file_path)
        .unwrap()
        .set_modified(old_time)
        .unwrap();
}

/// Starts `nphp fpm`; waits until it accepts connections.
fn start_nphp_fpm(
    test_dir: &Path,
    extra_arg_items: &[&str],
    use_unix_socket: bool,
) -> RunningServer {
    let server_address = if use_unix_socket {
        ServerAddress::Unix(test_dir.join("nphp.sock"))
    } else {
        ServerAddress::Tcp(format!("127.0.0.1:{}", find_free_port()))
    };
    let listen_text = match &server_address {
        ServerAddress::Tcp(socket_address) => socket_address.clone(),
        ServerAddress::Unix(socket_path) => socket_path.display().to_string(),
    };
    let log_path = test_dir.join("nphp-fpm.log");
    let mut fpm_command = Command::new(env!("CARGO_BIN_EXE_nphp"));
    fpm_command
        .arg("fpm")
        .arg("-n")
        .arg("--listen")
        .arg(&listen_text)
        .args(extra_arg_items)
        .env("NPHP_FPM_TEST_HOOKS", "1")
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut server_process = fpm_command.spawn().expect("nphp fpm starts");
    // The ready line, then the rest of the log goes to a file.
    let server_stderr = server_process.stderr.take().unwrap();
    let mut log_reader = BufReader::new(server_stderr);
    let mut log_file = std::fs::File::create(&log_path).unwrap();
    loop {
        let mut log_line = String::new();
        if log_reader.read_line(&mut log_line).unwrap_or(0) == 0 {
            panic!("nphp fpm stopped before it was ready");
        }
        log_file.write_all(log_line.as_bytes()).unwrap();
        if log_line.contains("ready to handle connections") {
            break;
        }
    }
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut log_reader, &mut log_file);
    });
    RunningServer {
        server_process,
        server_address,
        log_path,
    }
}

fn find_php_fpm_binary() -> Option<String> {
    ["php-fpm8.5", "php-fpm"].iter().find_map(|binary_name| {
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
    })
}

/// Starts the host's php-fpm with the same settings, as this user.
fn start_php_fpm(test_dir: &Path) -> Option<RunningServer> {
    let Some(php_fpm_binary) = find_php_fpm_binary() else {
        assert!(
            std::env::var_os("NPHP_REQUIRE_PHP_FPM").is_none(),
            "no php-fpm8.5 found"
        );
        return None;
    };
    let port_number = find_free_port();
    let log_path = test_dir.join("php-fpm.log");
    let config_path = test_dir.join("php-fpm.conf");
    std::fs::write(
        &config_path,
        format!(
            "[global]\nerror_log = {}\ndaemonize = no\n[www]\nlisten = 127.0.0.1:{port_number}\npm = static\npm.max_children = 2\n",
            log_path.display()
        ),
    )
    .unwrap();
    let server_process = Command::new(php_fpm_binary)
        .args(["-n", "-F", "-y"])
        .arg(&config_path)
        .arg("-p")
        .arg(test_dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let server_address = ServerAddress::Tcp(format!("127.0.0.1:{port_number}"));
    let start_time = Instant::now();
    while connect_client(&server_address).is_err() {
        assert!(
            start_time.elapsed() < Duration::from_secs(20),
            "php-fpm didn't start"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    Some(RunningServer {
        server_process,
        server_address,
        log_path,
    })
}

/// The answer with what changes from run to run taken out: request
/// times.
fn normalize_answer(fast_cgi_answer: &FastCgiAnswer) -> String {
    let mut normalized_text = String::new();
    for (record_type, content_bytes) in &fast_cgi_answer.record_items {
        normalized_text.push_str(&format!(
            "[{record_type}]{}\n",
            String::from_utf8_lossy(content_bytes)
        ));
    }
    normalized_text.push_str(&format!("[end]{:?}\n", fast_cgi_answer.end_status));
    let mut cleaned_text = String::new();
    for text_line in normalized_text.split_inclusive('\n') {
        let trimmed_line = text_line.trim_start();
        if trimmed_line.starts_with("float(1")
            || trimmed_line.starts_with("int(17")
            || trimmed_line.starts_with("int(18")
        {
            cleaned_text.push_str("  <time>\n");
        } else {
            cleaned_text.push_str(text_line);
        }
    }
    cleaned_text
}

/// The scripts both servers run, and the requests sent to them.
fn write_comparison_scripts(document_root: &Path) {
    write_script(
        document_root,
        "server.php",
        "<?php\nheader('X-A: 1');\necho \"hi\\n\";\ntrigger_error('warn me', E_USER_WARNING);\nvar_dump($_SERVER, $_ENV, $_GET, getenv('HTTP_HOST'), getenv('PATH'), php_sapi_name(), PHP_SAPI, ini_get('max_execution_time'), getcwd() === __DIR__, ini_get('html_errors'), function_exists('fastcgi_finish_request'), extension_loaded('Zend OPcache'), headers_sent(), headers_list());\n",
    );
    write_script(
        document_root,
        "status.php",
        "<?php\nhttp_response_code(299);\nsetcookie('a', 'b c', ['path' => '/']);\nheader('X-B: 2', false);\nheader('X-B: 3', false);\necho 'x';\n",
    );
    write_script(
        document_root,
        "redirect.php",
        "<?php\nheader('Location: /elsewhere');\necho 'moved';\n",
    );
    write_script(
        document_root,
        "not_modified.php",
        "<?php\nheader('Content-Type: text/plain');\nhttp_response_code(304);\n",
    );
    write_script(
        document_root,
        "status_header.php",
        "<?php\nheader('Status: 418 Teapot');\necho 'tea';\n",
    );
    write_script(
        document_root,
        "throw.php",
        "<?php\nregister_shutdown_function(function () { echo \"shutdown\\n\"; });\nthrow new RuntimeException('boom');\n",
    );
    write_script(
        document_root,
        "fatal_hidden.php",
        "<?php\nini_set('display_errors', '0');\nundefined_function();\n",
    );
    write_script(
        document_root,
        "finish.php",
        "<?php\necho 'sent';\nvar_dump(fastcgi_finish_request());\necho 'lost';\nvar_dump(fastcgi_finish_request());\n",
    );
    write_script(
        document_root,
        "headers.php",
        "<?php\nvar_dump(apache_request_headers(), getallheaders(), connection_aborted(), connection_status(), ignore_user_abort(), getenv(), putenv('FOO=bar'), getenv('FOO'), getenv('FOO', true), $_ENV['FOO'] ?? null);\n",
    );
    write_script(
        document_root,
        "post.php",
        "<?php\nvar_dump(count($_POST), count($_GET), count($_FILES), strlen(file_get_contents('php://input')), error_get_last());\n",
    );
    write_script(
        document_root,
        "upload.php",
        "<?php\nforeach ($_FILES as $field_name => $file_entry) {\n    echo $field_name, ' ', $file_entry['name'], ' ', $file_entry['error'], ' ', $file_entry['size'], ' ', $file_entry['tmp_name'] === '' ? 'none' : 'saved', \"\\n\";\n}\nvar_dump($_POST, error_get_last());\n",
    );
    write_script(
        document_root,
        "log.php",
        "<?php\nini_set('log_errors', '1');\ntrigger_error('one');\ntrigger_error('two');\necho 'x';\n",
    );
    write_script(
        document_root,
        "flush.php",
        "<?php\necho 'a';\nflush();\nheader('X-Late: 1');\nvar_dump(headers_sent());\n",
    );
    write_script(
        document_root,
        "buffered.php",
        "<?php\necho 'early';\nheader('X-After-Output: 1');\nvar_dump(ob_get_level(), headers_sent(), ini_get('precision'));\n",
    );
    // Response splitting, the cookie checks and the response code rules
    // (php-src's `sapi_header_op()` and `head.c`).
    write_script(
        document_root,
        "header_safety.php",
        r#"<?php
function attempt($label, $callback) {
    try { var_dump($callback()); } catch (\Throwable $e) { echo $label, ' ', get_class($e), ': ', $e->getMessage(), "\n"; }
}
header("X-Split: a\r\nX-Injected: 1");
header("X-Split: a\nX-Injected: 1");
header("X-Nul: a\0b");
header("X-Trailing: v \x0b\x0c\r\n");
header("");
header("Content-Type: Text/Plain");
header("content-type: text/html; Charset=latin1");
attempt('samesite', fn() => setcookie('s', 'v', ['samesite' => "Lax\r\nX-Injected: 1"]));
attempt('raw', fn() => setrawcookie('r', "a\r\nX-Injected: 1"));
attempt('name nul', fn() => setrawcookie("n\0x", 'v'));
attempt('name', fn() => setcookie('a=b', 'v'));
attempt('path', fn() => setcookie('p', 'v', 0, "/\nX"));
attempt('domain', fn() => setcookie('d', 'v', 0, '/', 'a;b'));
attempt('year', fn() => setcookie('y', 'v', 253402300800));
attempt('partitioned', fn() => setcookie('q', 'v', ['partitioned' => true]));
attempt('numeric key', fn() => setcookie('k', 'v', [1]));
attempt('unknown key', fn() => setcookie('k', 'v', ['nope' => 1]));
attempt('argument count', fn() => setcookie('k', 'v', [], '/'));
attempt('value nul', fn() => setcookie('v', "a\0b", ['secure' => true, 'partitioned' => true, 'httponly' => 1]));
header('WWW-Authenticate: Basic');
$auth_code = http_response_code();
header('HTTP/1.1 207 Multi');
$changed_code = http_response_code(209);
header_register_callback(function () { header('X-Callback: ran'); echo "[callback]"; });
var_dump($auth_code, $changed_code, http_response_code(), headers_list());
"#,
    );
    write_script(
        document_root,
        "header_callback.php",
        "<?php\nheader_register_callback(function () { header('X-Callback: flushed'); });\nhttp_response_code(404);\nflush();\nheader('X-Late: 1');\necho 'body';\n",
    );
    write_script(
        document_root,
        "input.php",
        "<?php\nvar_dump($_GET, $_POST, $_COOKIE, $_REQUEST, error_get_last());\n",
    );
    write_script(document_root, "plain.txt", "not php\n");
}

/// A request of the comparison: its name, parameters and body.
type ComparedRequest = (String, Vec<(String, String)>, Vec<u8>);

/// The requests of the comparison.
fn build_comparison_requests(document_root: &Path) -> Vec<ComparedRequest> {
    let mut request_items = Vec::new();
    for request_uri in [
        "/server.php?a=1&b[]=2&c.d=3",
        "/status.php",
        "/redirect.php",
        "/not_modified.php",
        "/status_header.php",
        "/throw.php",
        "/fatal_hidden.php",
        "/finish.php",
        "/headers.php",
        "/log.php",
        "/flush.php",
        "/missing.php",
        "/plain.txt",
        "/server.php/path/info?x=1",
        "/dir/",
        "/header_safety.php",
        "/header_callback.php",
        "/input.php?a[b][c]=1&a[b=2&a[b][c=3&%20x.y=4&__Host-h=5&__Secure-s[t]=6&n[[]=7&e&=8&a[]=9&a[]=10",
    ] {
        request_items.push((
            request_uri.to_string(),
            build_nginx_params(document_root, request_uri),
            Vec::new(),
        ));
    }
    let mut auth_params = build_nginx_params(document_root, "/server.php");
    auth_params.push((
        "HTTP_AUTHORIZATION".to_string(),
        "Basic dXNlcjpwYXNz".to_string(),
    ));
    auth_params.push(("HTTP_X_CUSTOM_HEADER".to_string(), "custom".to_string()));
    request_items.push(("basic auth".to_string(), auth_params, Vec::new()));
    let mut cookie_params = build_nginx_params(document_root, "/input.php");
    cookie_params.push((
        "HTTP_COOKIE".to_string(),
        " a=1; a=2;b+c=%41+%2B; d[e]=3; d[f][g]=4;__Host-x=5; =6; ;h ; i=%zz".to_string(),
    ));
    request_items.push(("cookies".to_string(), cookie_params, Vec::new()));
    let nested_name = format!("n[a]{}=1&ok=2", "[a]".repeat(70));
    request_items.push((
        "max_input_nesting_level".to_string(),
        build_nginx_params(document_root, &format!("/input.php?{nested_name}")),
        Vec::new(),
    ));
    let form_body = b"x[]=1&x[]=2&y[a][b]=3&&z=%41&w[=4".to_vec();
    request_items.push((
        "form fields".to_string(),
        build_post_params(
            document_root,
            "/input.php?q=1",
            "application/x-www-form-urlencoded",
            &form_body,
        ),
        form_body,
    ));
    let redirect_body = b"a=1".to_vec();
    request_items.push((
        "redirect after POST".to_string(),
        build_post_params(
            document_root,
            "/redirect.php",
            "application/x-www-form-urlencoded",
            &redirect_body,
        ),
        redirect_body,
    ));
    let mut multipart_body = Vec::new();
    for field_index in 0..4 {
        multipart_body.extend_from_slice(
            format!("--BB\r\nContent-Disposition: form-data; name=\"m[{field_index}][x\"\r\n\r\nv{field_index}\r\n").as_bytes(),
        );
    }
    multipart_body.extend_from_slice(b"--BB\r\nContent-Disposition: form-data; name=\"f[a\"; filename=\"skipped.txt\"\r\n\r\ndata\r\n--BB\r\nContent-Disposition: form-data; name=\"__Host-c\"\r\n\r\nhost\r\n--BB\r\nContent-Disposition: form-data; name=\"ok\"\r\n\r\nyes\r\n--BB--\r\n");
    request_items.push((
        "multipart fields".to_string(),
        build_post_params(
            document_root,
            "/input.php",
            "multipart/form-data; boundary=BB",
            &multipart_body,
        ),
        multipart_body,
    ));
    let mut no_method_params = build_nginx_params(document_root, "/server.php");
    no_method_params.retain(|(parameter_name, _)| parameter_name != "REQUEST_METHOD");
    request_items.push(("no method".to_string(), no_method_params, Vec::new()));
    let form_body = (0..1005)
        .map(|variable_index| format!("v{variable_index}=1"))
        .collect::<Vec<_>>()
        .join("&")
        .into_bytes();
    request_items.push((
        "max_input_vars (POST)".to_string(),
        build_post_params(
            document_root,
            "/post.php?g=1",
            "application/x-www-form-urlencoded",
            &form_body,
        ),
        form_body,
    ));
    let query_text = (0..1003)
        .map(|variable_index| format!("q{variable_index}=1"))
        .collect::<Vec<_>>()
        .join("&");
    request_items.push((
        "max_input_vars (GET)".to_string(),
        build_nginx_params(document_root, &format!("/post.php?{query_text}")),
        Vec::new(),
    ));
    let large_body = vec![b'x'; 9 * 1024 * 1024];
    request_items.push((
        "post_max_size".to_string(),
        build_post_params(
            document_root,
            "/post.php",
            "application/x-www-form-urlencoded",
            &large_body,
        ),
        large_body,
    ));
    let mut upload_body = Vec::new();
    for file_index in 0..22 {
        let content_size = if file_index == 1 { 3 * 1024 * 1024 } else { 10 };
        upload_body.extend_from_slice(
            format!("--BB\r\nContent-Disposition: form-data; name=\"f{file_index}\"; filename=\"a{file_index}.txt\"\r\nContent-Type: text/plain\r\n\r\n").as_bytes(),
        );
        upload_body.extend(std::iter::repeat_n(b'y', content_size));
        upload_body.extend_from_slice(b"\r\n");
    }
    upload_body.extend_from_slice(b"--BB\r\nContent-Disposition: form-data; name=\"empty\"; filename=\"\"\r\nContent-Type: application/octet-stream\r\n\r\n\r\n--BB\r\nContent-Disposition: form-data; name=\"field\"\r\n\r\nvalue\r\n--BB--\r\n");
    request_items.push((
        "uploads".to_string(),
        build_post_params(
            document_root,
            "/upload.php",
            "multipart/form-data; boundary=BB",
            &upload_body,
        ),
        upload_body,
    ));
    // Last: php-fpm keeps a PHP_VALUE for the worker's later requests.
    let mut buffered_params = build_nginx_params(document_root, "/buffered.php");
    buffered_params.push((
        "PHP_VALUE".to_string(),
        "output_buffering=4096\nprecision=5".to_string(),
    ));
    request_items.push((
        "output_buffering and precision from PHP_VALUE".to_string(),
        buffered_params,
        Vec::new(),
    ));
    request_items
}

#[test]
fn check_answers_match_php_fpm() {
    let test_dir = make_test_dir("compare");
    let document_root = test_dir.join("www");
    write_comparison_scripts(&document_root);
    let nphp_server = start_nphp_fpm(&test_dir, &["--workers", "2"], false);
    let php_server = start_php_fpm(&test_dir);
    let mut difference_items = Vec::new();
    for (request_name, parameter_items, request_body) in build_comparison_requests(&document_root) {
        let nphp_answer =
            send_request(&nphp_server.server_address, &parameter_items, &request_body);
        assert!(
            nphp_answer.end_status.is_some(),
            "{request_name}: no FCGI_END_REQUEST"
        );
        let Some(php_server) = &php_server else {
            continue;
        };
        let php_answer = send_request(&php_server.server_address, &parameter_items, &request_body);
        let (nphp_text, php_text) = (
            normalize_answer(&nphp_answer),
            normalize_answer(&php_answer),
        );
        if nphp_text != php_text {
            difference_items.push(format!(
                "{request_name}:\n--- php-fpm\n{php_text}\n--- nphp fpm\n{nphp_text}"
            ));
        }
    }
    // What php-fpm tells the web server's error log.
    let missing_answer = send_request(
        &nphp_server.server_address,
        &build_nginx_params(&document_root, "/missing.php"),
        b"",
    );
    assert_eq!(missing_answer.read_stderr_text(), "Primary script unknown");
    assert!(
        difference_items.is_empty(),
        "{} answers differ from php-fpm's:\n{}",
        difference_items.len(),
        difference_items.join("\n")
    );
    drop(php_server);
    drop(nphp_server);
    let _ = std::fs::remove_dir_all(&test_dir);
}

#[test]
fn check_keep_conn_and_get_values() {
    let test_dir = make_test_dir("keep");
    let document_root = test_dir.join("www");
    write_script(
        &document_root,
        "count.php",
        "<?php\nstatic $calls = 0;\necho ++$calls, ' ', $_GET['n'];\n",
    );
    let nphp_server = start_nphp_fpm(&test_dir, &["--workers", "3"], true);
    let mut client_stream = connect_client(&nphp_server.server_address).unwrap();
    // FCGI_GET_VALUES on the connection first.
    let mut values_bytes = Vec::new();
    append_name_value(&mut values_bytes, b"FCGI_MAX_CONNS", b"");
    append_name_value(&mut values_bytes, b"FCGI_MPXS_CONNS", b"");
    append_name_value(&mut values_bytes, b"UNKNOWN", b"");
    let mut record_bytes = Vec::new();
    append_record(&mut record_bytes, FCGI_GET_VALUES, 0, &values_bytes);
    client_stream.write_all(&record_bytes).unwrap();
    let mut header_bytes = [0u8; 8];
    client_stream.read_exact(&mut header_bytes).unwrap();
    assert_eq!(header_bytes[1], FCGI_GET_VALUES_RESULT);
    let content_length = usize::from(u16::from_be_bytes([header_bytes[4], header_bytes[5]]));
    let mut content_bytes = vec![0u8; content_length + usize::from(header_bytes[6])];
    client_stream.read_exact(&mut content_bytes).unwrap();
    content_bytes.truncate(content_length);
    let mut expected_bytes = Vec::new();
    append_name_value(&mut expected_bytes, b"FCGI_MPXS_CONNS", b"0");
    append_name_value(&mut expected_bytes, b"FCGI_MAX_CONNS", b"3");
    assert_eq!(content_bytes, expected_bytes);
    // Three requests on one kept connection, each from a clean state.
    for request_number in 1..=3u16 {
        let parameter_items =
            build_nginx_params(&document_root, &format!("/count.php?n={request_number}"));
        client_stream
            .write_all(&encode_request(request_number, &parameter_items, b"", true))
            .unwrap();
        let fast_cgi_answer = read_answer(&mut client_stream);
        assert_eq!(fast_cgi_answer.end_status, Some((0, 0)));
        assert_eq!(
            fast_cgi_answer.read_body_text(),
            format!("1 {request_number}")
        );
    }
}

#[test]
fn check_request_state_never_leaks() {
    let test_dir = make_test_dir("leak");
    let document_root = test_dir.join("www");
    std::fs::write(
        document_root.join("leak_class.php"),
        "<?php\nclass LeakedClass {}\n",
    )
    .unwrap();
    write_script(
        &document_root,
        "leak.php",
        r#"<?php
function count_calls() { static $call_count = 0; return ++$call_count; }
$report_items = [
    'global' => isset($GLOBALS['leaked_global']),
    'static' => count_calls(),
    'class' => class_exists('LeakedClass', false),
    'function' => function_exists('leaked_function'),
    'constant' => defined('LEAKED_CONSTANT'),
    'precision' => ini_get('precision'),
    'memory_limit' => ini_get('memory_limit'),
    'time_limit' => ini_get('max_execution_time'),
    'include_path' => get_include_path(),
    'ob_level' => ob_get_level(),
    'session' => session_status(),
    'session_id' => session_id(),
    'cwd' => getcwd() === __DIR__,
    'umask' => umask(),
    'env' => getenv('LEAKED_ENV'),
    'timezone' => date_default_timezone_get(),
    'error_handler' => set_error_handler(null) !== null,
    'exception_handler' => set_exception_handler(null) !== null,
    'autoload' => count(spl_autoload_functions()),
    'headers' => headers_list(),
    'status' => http_response_code(),
    'included' => count(get_included_files()),
    'new_resource' => (int) fopen('php://memory', 'r'),
    'error_reporting' => error_reporting(),
    'locale' => setlocale(LC_ALL, 0),
    'shutdown_ran' => file_exists(__DIR__ . '/shutdown.txt') ? file_get_contents(__DIR__ . '/shutdown.txt') : '',
    'peak' => memory_get_peak_usage() < 64 * 1024 * 1024,
];
echo json_encode($report_items), "\n";
if (($_GET['step'] ?? '') === 'pollute') {
    $GLOBALS['leaked_global'] = 1;
    count_calls(); count_calls();
    require __DIR__ . '/leak_class.php';
    function leaked_function() {}
    define('LEAKED_CONSTANT', 1);
    ini_set('precision', '3');
    ini_set('memory_limit', '512M');
    set_time_limit(100);
    set_include_path('/tmp');
    ob_start();
    session_start();
    $_SESSION['secret'] = 'leaked';
    $kept_file = fopen(__FILE__, 'r');
    chdir('/');
    umask(077);
    putenv('LEAKED_ENV=1');
    date_default_timezone_set('Asia/Tokyo');
    set_error_handler(function () { return true; });
    set_exception_handler(function () {});
    spl_autoload_register(function ($class_name) {});
    header('X-Leaked: 1');
    http_response_code(201);
    error_reporting(0);
    setlocale(LC_ALL, 'C');
    register_shutdown_function(function () { file_put_contents(__DIR__ . '/shutdown.txt', 'once'); });
    $big_items = str_repeat('x', 32 * 1024 * 1024);
    echo "polluted\n";
}
"#,
    );
    // One worker: every request runs on the same thread.
    let session_dir = test_dir.join("sessions");
    std::fs::create_dir_all(&session_dir).unwrap();
    let session_setting = format!("session.save_path={}", session_dir.display());
    let nphp_server = start_nphp_fpm(
        &test_dir,
        &["--workers", "1", "-d", &session_setting],
        false,
    );
    let request_with = |request_uri: &str| {
        let parameter_items = build_nginx_params(&document_root, request_uri);
        send_request(&nphp_server.server_address, &parameter_items, b"")
    };
    let clean_answer = request_with("/leak.php");
    let clean_report = clean_answer.read_body_text();
    let polluted_answer = request_with("/leak.php?step=pollute");
    assert!(
        polluted_answer.read_body_text().contains("polluted"),
        "{}",
        polluted_answer.read_stdout_text()
    );
    let _ = std::fs::remove_file(document_root.join("shutdown.txt"));
    let after_answer = request_with("/leak.php");
    assert_eq!(
        after_answer.read_body_text(),
        clean_report,
        "a request saw what an earlier one left"
    );
    assert!(!after_answer.read_stdout_text().contains("X-Leaked"));
}

#[test]
fn check_panic_ends_only_its_worker() {
    let test_dir = make_test_dir("panic");
    let document_root = test_dir.join("www");
    write_script(
        &document_root,
        "panic.php",
        "<?php\necho 'before';\nnphp_fpm_test_panic();\n",
    );
    write_script(&document_root, "ok.php", "<?php\necho 'fine ', PHP_SAPI;\n");
    let nphp_server = start_nphp_fpm(&test_dir, &["--workers", "2"], false);
    for _ in 0..3 {
        let panic_answer = send_request(
            &nphp_server.server_address,
            &build_nginx_params(&document_root, "/panic.php"),
            b"",
        );
        // The connection closes without an answer's end, as when a
        // php-fpm child crashes (nginx answers 502).
        assert_eq!(panic_answer.end_status, None);
        for _ in 0..4 {
            let ok_answer = send_request(
                &nphp_server.server_address,
                &build_nginx_params(&document_root, "/ok.php"),
                b"",
            );
            assert_eq!(ok_answer.read_body_text(), "fine fpm-fcgi");
        }
    }
    assert!(nphp_server.read_log_text().contains("panicked"));
}

#[test]
fn check_max_requests_replaces_workers() {
    let test_dir = make_test_dir("max-requests");
    let document_root = test_dir.join("www");
    write_script(&document_root, "ok.php", "<?php\necho 'ok';\n");
    let nphp_server = start_nphp_fpm(&test_dir, &["--workers", "1", "--max-requests", "2"], false);
    for _ in 0..5 {
        let ok_answer = send_request(
            &nphp_server.server_address,
            &build_nginx_params(&document_root, "/ok.php"),
            b"",
        );
        assert_eq!(ok_answer.read_body_text(), "ok");
    }
    assert!(nphp_server.read_log_text().contains("pm.max_requests"));
}

#[test]
fn check_limits_stop_only_their_request() {
    let test_dir = make_test_dir("limits");
    let document_root = test_dir.join("www");
    write_script(
        &document_root,
        "spin.php",
        "<?php\nregister_shutdown_function(function () { echo \"\\nshutdown ran\"; });\nset_time_limit(1);\nwhile (true) { }\n",
    );
    write_script(
        &document_root,
        "sleep.php",
        "<?php\nset_time_limit(1);\nusleep(1500000);\necho 'slept';\n",
    );
    write_script(
        &document_root,
        "memory.php",
        "<?php\nini_set('memory_limit', '16M');\n$items = [];\nwhile (true) { $items[] = str_repeat('x', 1024); }\n",
    );
    write_script(
        &document_root,
        "ok.php",
        "<?php\necho 'ok ', ini_get('memory_limit');\n",
    );
    let nphp_server = start_nphp_fpm(&test_dir, &["--workers", "2", "-d", "html_errors=0"], false);
    let spin_answer = send_request(
        &nphp_server.server_address,
        &build_nginx_params(&document_root, "/spin.php"),
        b"",
    );
    let spin_text = spin_answer.read_body_text();
    assert!(
        spin_text.contains("Fatal error: Maximum execution time of 1 second exceeded"),
        "{spin_text}"
    );
    assert!(spin_text.contains("shutdown ran"), "{spin_text}");
    // Time spent waiting isn't CPU time.
    let sleep_answer = send_request(
        &nphp_server.server_address,
        &build_nginx_params(&document_root, "/sleep.php"),
        b"",
    );
    assert_eq!(sleep_answer.read_body_text(), "slept");
    let memory_answer = send_request(
        &nphp_server.server_address,
        &build_nginx_params(&document_root, "/memory.php"),
        b"",
    );
    assert!(
        memory_answer
            .read_body_text()
            .contains("Fatal error: Allowed memory size of 16777216 bytes exhausted"),
        "{}",
        memory_answer.read_stdout_text()
    );
    for _ in 0..4 {
        let ok_answer = send_request(
            &nphp_server.server_address,
            &build_nginx_params(&document_root, "/ok.php"),
            b"",
        );
        assert_eq!(ok_answer.read_body_text(), "ok 128M");
    }
}

/// php-fpm's `request_terminate_timeout`: the request ends where it is
/// (no shutdown function, no `FCGI_END_REQUEST`: the connection closes),
/// php-fpm's two log lines are written, and the pool goes on serving. A
/// body past `--max-body-size` is answered 413 without running the script.
#[test]
fn check_terminate_timeout_and_body_limit() {
    let test_dir = make_test_dir("terminate");
    let document_root = test_dir.join("www");
    write_script(
        &document_root,
        "spin.php",
        "<?php\nregister_shutdown_function(function () { echo \"shutdown ran\"; });\necho \"start\";\nflush();\nwhile (true) { }\n",
    );
    write_script(
        &document_root,
        "sleep.php",
        "<?php\nregister_shutdown_function(function () { echo \"shutdown ran\"; });\nsleep(30);\necho 'slept';\n",
    );
    write_script(&document_root, "ok.php", "<?php\necho 'ok';\n");
    let config_path = test_dir.join("pool.conf");
    std::fs::write(&config_path, "[www]\nrequest_terminate_timeout = 1s\n").unwrap();
    let config_text = config_path.display().to_string();
    let nphp_server = start_nphp_fpm(
        &test_dir,
        &[
            "--workers",
            "2",
            "-y",
            &config_text,
            "--max-body-size",
            "1K",
        ],
        false,
    );
    for script_name in ["/spin.php", "/sleep.php"] {
        let start_time = Instant::now();
        let terminated_answer = send_request(
            &nphp_server.server_address,
            &build_nginx_params(&document_root, script_name),
            b"",
        );
        assert!(
            start_time.elapsed() < Duration::from_secs(10),
            "{script_name}"
        );
        assert_eq!(terminated_answer.end_status, None, "{script_name}");
        assert!(
            !terminated_answer
                .read_stdout_text()
                .contains("shutdown ran"),
            "{script_name}"
        );
    }
    let log_text = nphp_server.read_log_text();
    assert!(
        log_text.contains("/spin.php' (request: \"GET /spin.php\") execution timed out ("),
        "{log_text}"
    );
    assert!(
        log_text.contains("exited on signal 15 (SIGTERM) after"),
        "{log_text}"
    );
    for _ in 0..4 {
        let ok_answer = send_request(
            &nphp_server.server_address,
            &build_nginx_params(&document_root, "/ok.php"),
            b"",
        );
        assert_eq!(ok_answer.read_body_text(), "ok");
    }
    let large_body = vec![b'x'; 4096];
    let large_answer = send_request(
        &nphp_server.server_address,
        &build_post_params(
            &document_root,
            "/ok.php",
            "application/x-www-form-urlencoded",
            &large_body,
        ),
        &large_body,
    );
    assert!(
        large_answer
            .read_stdout_text()
            .starts_with("Status: 413 Request Entity Too Large\r\n"),
        "{}",
        large_answer.read_stdout_text()
    );
    drop(nphp_server);
    let _ = std::fs::remove_dir_all(&test_dir);
}

/// The session files handler locks the session's file for the request
/// (php-src's `flock(LOCK_EX)`): two requests with one session id run
/// one after the other and neither loses the other's write, while
/// `session_write_close()` lets the next one in at once.
#[test]
fn check_session_lock_serializes_requests() {
    let test_dir = make_test_dir("session");
    let document_root = test_dir.join("www");
    let session_dir = test_dir.join("session");
    std::fs::create_dir_all(&session_dir).unwrap();
    write_script(
        &document_root,
        "count.php",
        "<?php\nsession_start();\n$_SESSION['count'] = ($_SESSION['count'] ?? 0) + 1;\nusleep(400000);\necho $_SESSION['count'];\n",
    );
    write_script(
        &document_root,
        "early.php",
        "<?php\nsession_start();\nsession_write_close();\nusleep(400000);\necho 'done';\n",
    );
    let save_path_option = format!("session.save_path={}", session_dir.display());
    let nphp_server = start_nphp_fpm(
        &test_dir,
        &["--workers", "4", "-d", &save_path_option],
        false,
    );
    let send_parallel = |script_name: &str| {
        let start_time = Instant::now();
        let thread_items: Vec<_> = (0..2)
            .map(|_| {
                let server_address = nphp_server.server_address.clone();
                let mut parameter_items = build_nginx_params(&document_root, script_name);
                parameter_items.push((
                    "HTTP_COOKIE".to_string(),
                    "PHPSESSID=nphplocktest0123456789abcd".to_string(),
                ));
                std::thread::spawn(move || {
                    send_request(&server_address, &parameter_items, b"").read_body_text()
                })
            })
            .collect();
        let mut body_items: Vec<String> = thread_items
            .into_iter()
            .map(|thread_handle| thread_handle.join().unwrap())
            .collect();
        body_items.sort();
        (body_items, start_time.elapsed())
    };
    let (count_items, locked_time) = send_parallel("/count.php");
    assert_eq!(count_items, ["1", "2"]);
    assert!(locked_time >= Duration::from_millis(800), "{locked_time:?}");
    let (done_items, released_time) = send_parallel("/early.php");
    assert_eq!(done_items, ["done", "done"]);
    assert!(
        released_time < Duration::from_millis(790),
        "{released_time:?}"
    );
    drop(nphp_server);
    let _ = std::fs::remove_dir_all(&test_dir);
}

/// finfo in parallel workers: libmagic's per-call state (the stream it
/// seeks, the fatal-error jump) once was shared by all threads, so one
/// request read another's stream ("Stream does not support seeking") or
/// corrupted the heap.
#[test]
fn check_parallel_finfo_stays_per_request() {
    let test_dir = make_test_dir("finfo");
    let document_root = test_dir.join("www");
    write_script(
        &document_root,
        "finfo.php",
        "<?php\n$finfo = new finfo(FILEINFO_MIME_TYPE);\n$path = tempnam(sys_get_temp_dir(), 'nphpfinfo');\n$prefix = ['', \"\\x89PNG\\r\\n\\x1a\\n\", \"\\x1f\\x8b\\x08\", 'MZ'][$_GET['seed'] % 4];\nfile_put_contents($path, $prefix . random_bytes(1024 * 1024));\n$warning_text = 'ok';\nset_error_handler(function ($error_number, $error_text) use (&$warning_text) { $warning_text = $error_text; return true; });\nfor ($round = 0; $round < 4; $round++) {\n    $mime_type = $finfo->file($path);\n}\nrestore_error_handler();\nunlink($path);\necho $warning_text, ' ', $mime_type;\n",
    );
    let nphp_server = start_nphp_fpm(&test_dir, &["--workers", "4"], false);
    let thread_items: Vec<_> = (0..4)
        .map(|thread_number| {
            let server_address = nphp_server.server_address.clone();
            let document_root = document_root.clone();
            std::thread::spawn(move || {
                (0..12)
                    .map(|round_number| {
                        let request_uri =
                            format!("/finfo.php?seed={}", thread_number * 12 + round_number);
                        let parameter_items = build_nginx_params(&document_root, &request_uri);
                        send_request(&server_address, &parameter_items, b"").read_body_text()
                    })
                    .collect::<Vec<String>>()
            })
        })
        .collect();
    for thread_handle in thread_items {
        for body_text in thread_handle.join().unwrap() {
            assert!(body_text.starts_with("ok "), "{body_text}");
        }
    }
    drop(nphp_server);
    let _ = std::fs::remove_dir_all(&test_dir);
}

#[test]
fn check_flush_and_finish_reach_client_early() {
    let test_dir = make_test_dir("flush");
    let document_root = test_dir.join("www");
    write_script(
        &document_root,
        "flush.php",
        "<?php\necho 'first';\nflush();\nusleep(800000);\necho 'second';\n",
    );
    write_script(
        &document_root,
        "finish.php",
        "<?php\necho 'answer';\nfastcgi_finish_request();\nusleep(800000);\nfile_put_contents(__DIR__ . '/after.txt', 'went on');\n",
    );
    let nphp_server = start_nphp_fpm(&test_dir, &["--workers", "2"], false);
    let mut client_stream = connect_client(&nphp_server.server_address).unwrap();
    client_stream
        .write_all(&encode_request(
            1,
            &build_nginx_params(&document_root, "/flush.php"),
            b"",
            false,
        ))
        .unwrap();
    // The first part comes when the script flushes, well before the end
    // (the script sleeps in between).
    let mut header_bytes = [0u8; 8];
    client_stream.read_exact(&mut header_bytes).unwrap();
    let first_time = Instant::now();
    assert_eq!(header_bytes[1], FCGI_STDOUT);
    let content_length = usize::from(u16::from_be_bytes([header_bytes[4], header_bytes[5]]));
    let mut content_bytes = vec![0u8; content_length + usize::from(header_bytes[6])];
    client_stream.read_exact(&mut content_bytes).unwrap();
    assert!(String::from_utf8_lossy(&content_bytes[..content_length]).ends_with("first"));
    let rest_answer = read_answer(&mut client_stream);
    assert!(
        first_time.elapsed() >= Duration::from_millis(500),
        "flush() didn't send the output at once"
    );
    assert_eq!(rest_answer.read_stdout_text(), "second");
    // The answer is complete before the script goes on.
    let finish_answer = send_request(
        &nphp_server.server_address,
        &build_nginx_params(&document_root, "/finish.php"),
        b"",
    );
    assert!(!document_root.join("after.txt").exists());
    assert_eq!(finish_answer.read_body_text(), "answer");
    assert_eq!(finish_answer.end_status, Some((0, 0)));
    let wait_start = Instant::now();
    while !document_root.join("after.txt").exists() {
        assert!(
            wait_start.elapsed() < Duration::from_secs(10),
            "the script didn't go on"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn check_aborted_connection_is_seen() {
    let test_dir = make_test_dir("abort");
    let document_root = test_dir.join("www");
    write_script(
        &document_root,
        "abort.php",
        "<?php\nignore_user_abort(true);\nfor ($round = 0; $round < 40; $round++) {\n    echo str_repeat('x', 65536);\n    flush();\n    usleep(50000);\n}\nfile_put_contents(__DIR__ . '/aborted.txt', connection_aborted() . ' ' . connection_status());\n",
    );
    let nphp_server = start_nphp_fpm(&test_dir, &["--workers", "1"], false);
    {
        let mut client_stream = connect_client(&nphp_server.server_address).unwrap();
        client_stream
            .write_all(&encode_request(
                1,
                &build_nginx_params(&document_root, "/abort.php"),
                b"",
                false,
            ))
            .unwrap();
        let mut first_bytes = [0u8; 1024];
        client_stream.read_exact(&mut first_bytes).unwrap();
    }
    let wait_start = Instant::now();
    while !document_root.join("aborted.txt").exists() {
        assert!(
            wait_start.elapsed() < Duration::from_secs(20),
            "the script didn't end"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        std::fs::read_to_string(document_root.join("aborted.txt")).unwrap(),
        "1 1"
    );
}

#[test]
fn check_workers_run_in_parallel() {
    let test_dir = make_test_dir("parallel");
    let document_root = test_dir.join("www");
    write_script(
        &document_root,
        "slow.php",
        "<?php\nusleep(500000);\necho 'done';\n",
    );
    let nphp_server = start_nphp_fpm(&test_dir, &["--workers", "4"], false);
    let start_time = Instant::now();
    let thread_items: Vec<_> = (0..4)
        .map(|_| {
            let server_address = nphp_server.server_address.clone();
            let parameter_items = build_nginx_params(&document_root, "/slow.php");
            std::thread::spawn(move || send_request(&server_address, &parameter_items, b""))
        })
        .collect();
    for request_thread in thread_items {
        assert_eq!(request_thread.join().unwrap().read_body_text(), "done");
    }
    assert!(
        start_time.elapsed() < Duration::from_millis(1500),
        "the requests ran one after another"
    );
}

/// A worker's memory stays the same however many requests it serves
/// (epic 9's soak, in small): each request makes 200 rounds of objects,
/// cycles through generators and closures, included and eval'd code and
/// exceptions, and uses an output buffer and a session, so anything a
/// round or a request leaves behind shows in the server's resident memory.
/// `memory_get_usage()` starts every request at the same size, as in a
/// php-fpm worker, and a top-level `static` restarts with each include.
#[test]
fn check_worker_memory_stays_flat() {
    let test_dir = make_test_dir("memory");
    let document_root = test_dir.join("www");
    write_script(
        &document_root,
        "settings.php",
        "<?php\nstatic $load_count = 0;\nreturn ['loaded' => ++$load_count, 'list' => range(1, 50)];\n",
    );
    write_script(
        &document_root,
        "work.php",
        "<?php\n$start_usage = memory_get_usage();\n\
         class CycleHolder { public $held_value; public array $listener_items = []; }\n\
         ob_start();\n\
         for ($round_index = 0; $round_index < 200; $round_index++) {\n\
         $loaded_settings = require __DIR__ . '/settings.php';\n\
         $cycle_holder = new CycleHolder();\n\
         $cycle_holder->listener_items[] = function () use ($cycle_holder) { return $cycle_holder; };\n\
         $held_generator = (function () use ($cycle_holder) { yield 1; yield 2; })();\n\
         $held_generator->current();\n\
         $cycle_holder->held_value = [$held_generator, new ArrayObject([$cycle_holder]), eval('return $round_index;')];\n\
         try { throw new RuntimeException('kept'); } catch (RuntimeException $caught_exception) { $cycle_holder->listener_items[] = $caught_exception; }\n\
         }\n\
         session_start();\n\
         $_SESSION['count'] = ($_SESSION['count'] ?? 0) + 1;\n\
         echo str_repeat('x', 1000);\n\
         ob_end_clean();\n\
         echo $start_usage, ' ', $loaded_settings['loaded'];\n",
    );
    let session_dir = test_dir.join("sessions");
    std::fs::create_dir_all(&session_dir).unwrap();
    let session_setting = format!("session.save_path={}", session_dir.display());
    let nphp_server = start_nphp_fpm(
        &test_dir,
        &["--workers", "1", "-d", &session_setting],
        false,
    );
    let parameter_items = build_nginx_params(&document_root, "/work.php");
    let read_start_usage = || {
        let body_text =
            send_request(&nphp_server.server_address, &parameter_items, b"").read_body_text();
        let (usage_text, loaded_text) = body_text.split_once(' ').expect(&body_text);
        assert_eq!(loaded_text, "1", "the included file's static restarts");
        usage_text.parse::<i64>().expect(&body_text)
    };
    let server_pid = nphp_server.server_process.id();
    for _ in 0..30 {
        read_start_usage();
    }
    let warm_usage = read_start_usage();
    let warm_resident_size = read_resident_size(server_pid);
    for _ in 0..300 {
        read_start_usage();
    }
    let later_usage = read_start_usage();
    let later_resident_size = read_resident_size(server_pid);
    drop(nphp_server);
    let _ = std::fs::remove_dir_all(&test_dir);
    assert!(
        warm_usage.abs_diff(later_usage) < 64 * 1024,
        "memory_get_usage() at a request's start went from {warm_usage} to {later_usage}"
    );
    // 60,000 rounds: 4 MiB is less than 70 bytes a round.
    if let (Some(warm_resident_size), Some(later_resident_size)) =
        (warm_resident_size, later_resident_size)
    {
        assert!(
            later_resident_size.saturating_sub(warm_resident_size) < 4 * 1024 * 1024,
            "the server grew from {warm_resident_size} to {later_resident_size} bytes in 300 requests"
        );
    }
}

/// A process's resident memory in bytes (`VmRSS` in its status file);
/// `None` where there is no such file (not Linux).
fn read_resident_size(process_id: u32) -> Option<u64> {
    let status_path = PathBuf::from("/proc")
        .join(process_id.to_string())
        .join("status");
    let status_text = std::fs::read_to_string(status_path).ok()?;
    let size_text = status_text
        .lines()
        .find_map(|status_line| status_line.strip_prefix("VmRSS:"))?;
    let size_kib: u64 = size_text
        .trim()
        .trim_end_matches("kB")
        .trim()
        .parse()
        .ok()?;
    Some(size_kib * 1024)
}

/// The issue's test: a PHP file changed while the server runs is run
/// again as it is now, by the timestamp check or by `opcache_invalidate()`.
#[test]
fn check_changed_file_runs_new_code() {
    let test_dir = make_test_dir("opcache");
    let document_root = test_dir.join("www");
    write_script(&document_root, "page.php", "<?php\necho 'version 1';\n");
    write_script(
        &document_root,
        "invalidate.php",
        "<?php\nvar_dump(opcache_invalidate(__DIR__ . '/page.php', (bool) ($_GET['force'] ?? false)));\n",
    );
    write_script(
        &document_root,
        "status.php",
        "<?php\n$status = opcache_get_status();\nvar_dump($status['opcache_enabled'], $status['cache_full'], $status['opcache_statistics']['num_cached_scripts'] >= 1, $status['opcache_statistics']['opcache_hit_rate'] > 0, $status['memory_usage']['used_memory'] > 0, $status['memory_usage']['free_memory'] > 0, $status['interned_strings_usage']['buffer_size'], isset($status['scripts'][__DIR__ . '/page.php']), opcache_is_script_cached(__DIR__ . '/page.php'), opcache_get_configuration()['directives']['opcache.revalidate_freq']);\nvar_dump(opcache_reset(), opcache_is_script_cached(__DIR__ . '/page.php'), opcache_compile_file(__DIR__ . '/page.php'), opcache_is_script_cached(__DIR__ . '/page.php'));\n",
    );
    let fetch_page = |server_address: &ServerAddress, page_uri: &str| {
        send_request(
            server_address,
            &build_nginx_params(&document_root, page_uri),
            b"",
        )
        .read_body_text()
    };
    // Timestamps checked on every request.
    let nphp_server = start_nphp_fpm(
        &test_dir,
        &["--workers", "2", "-d", "opcache.revalidate_freq=0"],
        false,
    );
    for _ in 0..3 {
        assert_eq!(
            fetch_page(&nphp_server.server_address, "/page.php"),
            "version 1"
        );
    }
    write_script(
        &document_root,
        "page.php",
        "<?php\necho 'version 2 (longer)';\n",
    );
    assert_eq!(
        fetch_page(&nphp_server.server_address, "/page.php"),
        "version 2 (longer)"
    );
    let status_text = fetch_page(&nphp_server.server_address, "/status.php");
    assert_eq!(
        status_text,
        "bool(true)\nbool(false)\nbool(true)\nbool(true)\nbool(true)\nbool(true)\nint(8388608)\nbool(true)\nbool(true)\nint(0)\nbool(true)\nbool(false)\nbool(true)\nbool(true)\n"
    );
    drop(nphp_server);
    // Timestamps never checked: only `opcache_invalidate()` brings the
    // change in.
    write_script(&document_root, "page.php", "<?php\necho 'version 3';\n");
    let nphp_server = start_nphp_fpm(
        &test_dir,
        &["--workers", "1", "-d", "opcache.validate_timestamps=0"],
        false,
    );
    assert_eq!(
        fetch_page(&nphp_server.server_address, "/page.php"),
        "version 3"
    );
    write_script(
        &document_root,
        "page.php",
        "<?php\necho 'version 4 is here';\n",
    );
    assert_eq!(
        fetch_page(&nphp_server.server_address, "/page.php"),
        "version 3"
    );
    assert_eq!(
        fetch_page(&nphp_server.server_address, "/invalidate.php"),
        "bool(true)\n"
    );
    assert_eq!(
        fetch_page(&nphp_server.server_address, "/page.php"),
        "version 4 is here"
    );
    // Not forced, with timestamps checked: only a changed file is dropped.
    drop(nphp_server);
    let nphp_server = start_nphp_fpm(
        &test_dir,
        &["--workers", "1", "-d", "opcache.revalidate_freq=60"],
        false,
    );
    assert_eq!(
        fetch_page(&nphp_server.server_address, "/page.php"),
        "version 4 is here"
    );
    write_script(&document_root, "page.php", "<?php\necho 'version 5';\n");
    // Within `revalidate_freq` the cached unit still runs.
    assert_eq!(
        fetch_page(&nphp_server.server_address, "/page.php"),
        "version 4 is here"
    );
    assert_eq!(
        fetch_page(&nphp_server.server_address, "/invalidate.php"),
        "bool(true)\n"
    );
    assert_eq!(
        fetch_page(&nphp_server.server_address, "/page.php"),
        "version 5"
    );
}

/// `.user.ini` files (#20), as php-fpm reads them (php-src's
/// `php_cgi_ini_activate_user_config()`): from the document root down to
/// the script's folder, a file further down winning; only settings a
/// folder may change; never over PHP_ADMIN_VALUE; kept for
/// `user_ini.cache_ttl` seconds. The JSON settings of `--settings` come
/// under all of them, and `-d` over the JSON.
#[test]
fn check_user_ini_files_apply() {
    let test_dir = make_test_dir("user-ini");
    let document_root = test_dir.join("www");
    std::fs::create_dir_all(document_root.join("a/b")).unwrap();
    std::fs::write(
        document_root.join(".user.ini"),
        "precision = 6\nhighlight.string = \"#111111\"\n",
    )
    .unwrap();
    std::fs::write(
        document_root.join("a/.user.ini"),
        "precision = 4\n; INI_SYSTEM: left out\nexpose_php = Off\nnot_a_setting = 1\n[PATH=/x]\narg_separator.output = \"#\"\n",
    )
    .unwrap();
    std::fs::write(
        document_root.join("a/b/.user.ini"),
        "arg_separator.output = \";\"\nerror_reporting = E_ALL & ~E_NOTICE\n",
    )
    .unwrap();
    let show_source = "<?php\necho implode('|', [ini_get('precision'), ini_get('highlight.string'), ini_get('arg_separator.output'), var_export(ini_get('not_a_setting'), true), ini_get('expose_php'), ini_get('error_reporting'), ini_get('memory_limit'), ini_get('default_charset')]);\n";
    write_script(&document_root, "a/b/show.php", show_source);
    write_script(&document_root, "top.php", show_source);
    std::fs::create_dir_all(document_root.join("a/c")).unwrap();
    std::fs::write(
        document_root.join("a/c/.user.ini"),
        "highlight.string = \"#333333\"\n",
    )
    .unwrap();
    write_script(&document_root, "a/c/show.php", show_source);
    std::fs::write(
        test_dir.join("site.json"),
        r#"{"memory_limit": "64M", "default_charset": "ISO-8859-1", "precision": 10}"#,
    )
    .unwrap();
    let settings_path = test_dir.join("site.json").display().to_string();
    let nphp_server = start_nphp_fpm(
        &test_dir,
        &[
            "--workers",
            "1",
            "--settings",
            &settings_path,
            "-d",
            "default_charset=UTF-8",
        ],
        false,
    );
    let send_show = |request_uri: &str, extra_items: &[(&str, &str)]| {
        let mut parameter_items = build_nginx_params(&document_root, request_uri);
        for (parameter_name, parameter_value) in extra_items {
            set_parameter(&mut parameter_items, parameter_name, parameter_value);
        }
        send_request(&nphp_server.server_address, &parameter_items, b"")
    };
    let nested_answer = send_show("/a/b/show.php", &[]);
    assert_eq!(
        nested_answer.read_body_text(),
        "4|#111111|;|false|1|30711|64M|UTF-8"
    );
    assert!(
        nested_answer
            .read_stdout_text()
            .contains("X-Powered-By: PHP/"),
        "expose_php is INI_SYSTEM, so .user.ini can't turn it off"
    );
    assert_eq!(
        send_show("/top.php", &[]).read_body_text(),
        "6|#111111|&|false|1||64M|UTF-8"
    );
    assert_eq!(
        send_show(
            "/a/b/show.php",
            &[
                ("PHP_ADMIN_VALUE", "precision=9"),
                ("PHP_VALUE", "highlight.string=#222222")
            ]
        )
        .read_body_text(),
        "9|#111111|;|false|1|30711|64M|UTF-8",
        "PHP_VALUE comes under .user.ini, PHP_ADMIN_VALUE over it"
    );
    // A script outside the document root reads its own folder's file
    // only (each folder's result is cached, so this one is new).
    assert_eq!(
        send_show("/a/c/show.php", &[("DOCUMENT_ROOT", "/nowhere")]).read_body_text(),
        "10|#333333|&|false|1||64M|UTF-8"
    );
    // Kept for user_ini.cache_ttl (300 seconds): a change isn't seen yet.
    std::fs::write(document_root.join("a/b/.user.ini"), "precision = 2\n").unwrap();
    assert_eq!(
        send_show("/a/b/show.php", &[]).read_body_text(),
        "4|#111111|;|false|1|30711|64M|UTF-8"
    );
    drop(nphp_server);
    // An empty user_ini.filename turns them off.
    let plain_server = start_nphp_fpm(
        &test_dir,
        &["--workers", "1", "-d", "user_ini.filename="],
        false,
    );
    let plain_answer = send_request(
        &plain_server.server_address,
        &build_nginx_params(&document_root, "/a/b/show.php"),
        b"",
    );
    assert_eq!(
        plain_answer.read_body_text(),
        "14|#DD0000|&|false|1||128M|UTF-8"
    );
    drop(plain_server);
    let _ = std::fs::remove_dir_all(&test_dir);
}

/// A settings file with an unknown key stops `nphp fpm` at startup.
#[test]
fn check_bad_settings_stop_startup() {
    let test_dir = make_test_dir("bad-settings");
    let settings_path = test_dir.join("site.json");
    std::fs::write(&settings_path, "{\n  \"memory_limt\": \"1G\"\n}").unwrap();
    let fpm_output = Command::new(env!("CARGO_BIN_EXE_nphp"))
        .args(["fpm", "-n", "--settings"])
        .arg(&settings_path)
        .output()
        .expect("nphp fpm runs");
    assert_eq!(fpm_output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&fpm_output.stderr),
        format!(
            "nphp fpm: the settings file {}: \"memory_limt\" is not a PHP setting this nphp knows\n",
            settings_path.display()
        )
    );
    let _ = std::fs::remove_dir_all(&test_dir);
}
