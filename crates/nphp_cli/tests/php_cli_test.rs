//! `nphp` as a drop-in `php` command: the same command lines run with
//! real PHP and with nphp must print the same and exit the same (PHP's
//! options, `-r`, `-l`, `-d`, `-B`/`-R`/`-E`, standard input, the
//! shebang line). Skipped without PHP 8.5, unless `NPHP_REQUIRE_PHP=1`.
//! The built-in web server (`-S`) is checked on its own.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// A command line and what it reads on standard input.
struct CliCase {
    arg_items: &'static [&'static str],
    stdin_text: &'static str,
}

const CLI_CASE_ITEMS: &[CliCase] = &[
    CliCase {
        arg_items: &[
            "-n",
            "-r",
            "var_dump($argc, $argv, $_SERVER['PHP_SELF'], __FILE__);",
            "--",
            "a",
            "-b",
        ],
        stdin_text: "",
    },
    CliCase {
        arg_items: &["-n", "-r", "undefined_function();"],
        stdin_text: "",
    },
    CliCase {
        arg_items: &["-n", "-r", "exit(7);"],
        stdin_text: "",
    },
    CliCase {
        arg_items: &[
            "-n",
            "-d",
            "precision=3",
            "-dserialize_precision=5",
            "--define",
            "memory_limit=64M",
            "-d",
            "html_errors",
            "-r",
            "var_dump(ini_get('precision'), ini_get('serialize_precision'), ini_get('memory_limit'), ini_get('html_errors'), get_cfg_var('precision'), 1/3);",
        ],
        stdin_text: "",
    },
    CliCase {
        arg_items: &[
            "-n",
            "-d",
            "error_reporting=E_ALL & ~E_DEPRECATED",
            "-d",
            "include_path=.:/tmp",
            "-r",
            "var_dump(ini_get('error_reporting'), error_reporting(), get_include_path());",
        ],
        stdin_text: "",
    },
    CliCase {
        arg_items: &[
            "-n",
            "-r",
            "var_dump(php_ini_loaded_file(), php_ini_scanned_files(), get_cfg_var('cfg_file_path'), ini_get('html_errors'), ini_get('implicit_flush'), ini_get('max_execution_time'), ini_get('display_errors'), get_cfg_var('display_errors'));",
        ],
        stdin_text: "",
    },
    CliCase {
        arg_items: &["-n", "missing_script.php"],
        stdin_text: "",
    },
    CliCase {
        arg_items: &["-n", "-l", "missing_script.php"],
        stdin_text: "",
    },
    CliCase {
        arg_items: &["-n", "-l", "shebang_script.php"],
        stdin_text: "",
    },
    CliCase {
        arg_items: &["-n", "-l", "compile_error.php"],
        stdin_text: "",
    },
    CliCase {
        arg_items: &["-n", "shebang_script.php", "first", "--second"],
        stdin_text: "",
    },
    CliCase {
        arg_items: &["-n", "-f", "shebang_script.php", "--", "-x"],
        stdin_text: "",
    },
    CliCase {
        arg_items: &["-n"],
        stdin_text: "<?php echo __FILE__, ' ', $argv[0], ' ', $argc, \"\\n\";",
    },
    CliCase {
        arg_items: &["-n", "--", "a"],
        stdin_text: "<?php var_dump($argv);",
    },
    CliCase {
        arg_items: &["-n", "-l"],
        stdin_text: "<?php echo 1;",
    },
    CliCase {
        arg_items: &[
            "-n",
            "-B",
            "echo 'begin', PHP_EOL;",
            "-R",
            "echo $argi, ':', $argn, PHP_EOL;",
            "-E",
            "echo 'end ', $argi, PHP_EOL;",
        ],
        stdin_text: "one\ntwo\r\nthree",
    },
    CliCase {
        arg_items: &["-n", "-r", "echo 1;", "-f", "x.php"],
        stdin_text: "",
    },
    CliCase {
        arg_items: &["-n", "-r", "echo 1;", "-r", "echo 2;"],
        stdin_text: "",
    },
    CliCase {
        arg_items: &["-n", "-X"],
        stdin_text: "",
    },
    CliCase {
        arg_items: &["-n", "-r"],
        stdin_text: "",
    },
    CliCase {
        arg_items: &["-n", "--ini=nope"],
        stdin_text: "",
    },
];

/// The scripts the cases run, written to a temporary folder.
const SCRIPT_FILE_ITEMS: &[(&str, &str)] = &[
    (
        "shebang_script.php",
        "#!/usr/bin/env php\n<?php\ndeclare(strict_types=1);\necho __LINE__, ' ', basename($argv[0]), ' ', json_encode(array_slice($argv, 1)), \"\\n\";\n",
    ),
    ("compile_error.php", "<?php\nbreak;\n"),
];

#[test]
fn check_nphp_command_line_matches_php() {
    let Some(php_binary) = find_php_binary() else {
        assert!(
            std::env::var_os("NPHP_REQUIRE_PHP").is_none(),
            "no PHP 8.5 binary (php or php8.5) found on PATH"
        );
        eprintln!("skipped: no PHP 8.5 binary found on PATH");
        return;
    };
    let work_dir = create_work_dir("cli");
    for (file_name, file_text) in SCRIPT_FILE_ITEMS {
        std::fs::write(work_dir.join(file_name), file_text).expect("the script is written");
    }
    let mut mismatch_items = Vec::new();
    for cli_case in CLI_CASE_ITEMS {
        let php_output = run_cli_case(Command::new(&php_binary), cli_case, &work_dir);
        let nphp_output = run_cli_case(
            Command::new(env!("CARGO_BIN_EXE_nphp")),
            cli_case,
            &work_dir,
        );
        let is_same = php_output.status.code() == nphp_output.status.code()
            && normalize_usage_text(&php_output.stdout)
                == normalize_usage_text(&nphp_output.stdout)
            && normalize_usage_text(&php_output.stderr)
                == normalize_usage_text(&nphp_output.stderr);
        if !is_same {
            mismatch_items.push(format!(
                "{:?}:\n  php:  {:?} {:?} {:?}\n  nphp: {:?} {:?} {:?}",
                cli_case.arg_items,
                php_output.status.code(),
                String::from_utf8_lossy(&php_output.stdout),
                String::from_utf8_lossy(&php_output.stderr),
                nphp_output.status.code(),
                String::from_utf8_lossy(&nphp_output.stdout),
                String::from_utf8_lossy(&nphp_output.stderr),
            ));
        }
    }
    let _ = std::fs::remove_dir_all(&work_dir);
    assert!(
        mismatch_items.is_empty(),
        "{} command lines differ from PHP:\n\n{}",
        mismatch_items.len(),
        mismatch_items.join("\n\n")
    );
}

#[test]
fn check_version_and_module_lines() {
    let version_output = Command::new(env!("CARGO_BIN_EXE_nphp"))
        .arg("-v")
        .output()
        .expect("nphp runs");
    let version_text = String::from_utf8_lossy(&version_output.stdout);
    assert!(
        version_text.starts_with("PHP 8.5.13 (cli) (built: "),
        "{version_text}"
    );
    let module_output = Command::new(env!("CARGO_BIN_EXE_nphp"))
        .args(["-n", "-m"])
        .output()
        .expect("nphp runs");
    let module_text = String::from_utf8_lossy(&module_output.stdout);
    assert!(
        module_text.starts_with("[PHP Modules]\nCore\n"),
        "{module_text}"
    );
    assert!(
        module_text.contains("\nzlib\nZend OPcache\n\n[Zend Modules]\nZend OPcache\n\n")
            || module_text.ends_with("\n[Zend Modules]\nZend OPcache\n\n"),
        "{module_text}"
    );
    let binary_output = Command::new(env!("CARGO_BIN_EXE_nphp"))
        .args(["-n", "-r", "echo PHP_BINARY;"])
        .output()
        .expect("nphp runs");
    let binary_path = std::fs::canonicalize(env!("CARGO_BIN_EXE_nphp")).expect("the binary exists");
    assert_eq!(
        String::from_utf8_lossy(&binary_output.stdout),
        binary_path.display().to_string()
    );
}

#[test]
fn check_built_in_web_server() {
    let work_dir = create_work_dir("server");
    std::fs::write(
        work_dir.join("index.php"),
        "<?php header('X-Test: yes'); http_response_code(201); echo $_SERVER['REQUEST_METHOD'], ' ', $_SERVER['SCRIPT_NAME'], ' ', json_encode($_GET), ' ', json_encode($_POST), ' ', file_get_contents('php://input'), ' ', php_sapi_name();",
    )
    .expect("the script is written");
    std::fs::write(work_dir.join("style.css"), "body {}\n").expect("the file is written");
    // A folder without an index: a missing file in it is a 404 (elsewhere
    // the request goes to index.php, with the rest as PATH_INFO).
    std::fs::create_dir_all(work_dir.join("assets")).expect("the folder is created");
    let port_number = 20000 + (std::process::id() % 20000) as u16;
    let mut server_guard = ServerProcessGuard {
        server_process: Command::new(env!("CARGO_BIN_EXE_nphp"))
            .args(["-n", "-S", &format!("127.0.0.1:{port_number}"), "-t"])
            .arg(&work_dir)
            .stderr(Stdio::piped())
            .spawn()
            .expect("the server starts"),
    };
    let get_response =
        send_http_request(port_number, "GET /?a=1&b[]=2 HTTP/1.1\r\nHost: x\r\n\r\n");
    let post_response = send_http_request(
        port_number,
        "POST /index.php HTTP/1.1\r\nHost: x\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: 7\r\n\r\np=1&q=2",
    );
    let static_response =
        send_http_request(port_number, "GET /style.css HTTP/1.1\r\nHost: x\r\n\r\n");
    let missing_response = send_http_request(
        port_number,
        "GET /assets/missing.txt HTTP/1.1\r\nHost: x\r\n\r\n",
    );
    let _ = server_guard.server_process.kill();
    let mut log_text = String::new();
    if let Some(mut server_stderr) = server_guard.server_process.stderr.take() {
        let _ = server_stderr.read_to_string(&mut log_text);
    }
    drop(server_guard);
    let _ = std::fs::remove_dir_all(&work_dir);
    assert!(
        get_response.starts_with("HTTP/1.1 201 Created\r\nHost: x\r\n"),
        "{get_response}"
    );
    assert!(get_response.contains("\r\nX-Powered-By: PHP/8.5.13\r\nX-Test: yes\r\nContent-type: text/html; charset=UTF-8\r\n\r\n"), "{get_response}");
    assert!(
        get_response.ends_with("\r\n\r\nGET /index.php {\"a\":\"1\",\"b\":[\"2\"]} []  cli-server"),
        "{get_response}"
    );
    assert!(
        post_response.ends_with("POST /index.php [] {\"p\":\"1\",\"q\":\"2\"} p=1&q=2 cli-server"),
        "{post_response}"
    );
    assert!(
        static_response.starts_with("HTTP/1.1 200 OK\r\n"),
        "{static_response}"
    );
    assert!(
        static_response.contains(
            "\r\nContent-Type: text/css; charset=UTF-8\r\nContent-Length: 8\r\n\r\nbody {}\n"
        ),
        "{static_response}"
    );
    assert!(
        missing_response.starts_with("HTTP/1.1 404 Not Found\r\n"),
        "{missing_response}"
    );
    assert!(missing_response.contains("The requested resource <code class=\"url\">/assets/missing.txt</code> was not found on this server."), "{missing_response}");
    assert!(
        log_text.contains(&format!(
            "PHP 8.5.13 Development Server (http://127.0.0.1:{port_number}) started"
        )),
        "{log_text}"
    );
    assert!(log_text.contains("[201]: GET /?a=1&b[]=2\n"), "{log_text}");
    assert!(
        log_text.contains("[404]: GET /assets/missing.txt - No such file or directory\n"),
        "{log_text}"
    );
}

/// With `PHP_CLI_SERVER_WORKERS`, a script can call its own server (a
/// single process would wait for itself forever).
#[test]
fn check_server_workers_answer_loopback_requests() {
    let work_dir = create_work_dir("server_workers");
    let port_number = 40000 + (std::process::id() % 20000) as u16;
    std::fs::write(
        work_dir.join("index.php"),
        format!(
            "<?php if (isset($_GET['inner'])) {{ echo 'inner ok'; return; }} \
             $curlHandle = curl_init('http://127.0.0.1:{port_number}/?inner=1'); \
             curl_setopt($curlHandle, CURLOPT_RETURNTRANSFER, true); \
             curl_setopt($curlHandle, CURLOPT_TIMEOUT, 5); \
             echo 'outer: ', curl_exec($curlHandle);"
        ),
    )
    .expect("the script is written");
    let mut server_guard = ServerProcessGuard {
        server_process: Command::new(env!("CARGO_BIN_EXE_nphp"))
            .args(["-n", "-S", &format!("127.0.0.1:{port_number}"), "-t"])
            .arg(&work_dir)
            .env("PHP_CLI_SERVER_WORKERS", "2")
            .stderr(Stdio::null())
            .spawn()
            .expect("the server starts"),
    };
    let loopback_response = send_http_request(port_number, "GET / HTTP/1.1\r\nHost: x\r\n\r\n");
    let _ = server_guard.server_process.kill();
    drop(server_guard);
    let _ = std::fs::remove_dir_all(&work_dir);
    assert!(
        loopback_response.ends_with("\r\n\r\nouter: inner ok"),
        "{loopback_response}"
    );
}

/// A server keeps the compiled files between requests (the unit cache):
/// each request still starts with nothing of the last one (functions,
/// classes, constants, globals, static variables), and a file changed on
/// disk is compiled again.
#[test]
fn check_server_reuses_compiled_files_without_leaks() {
    let work_dir = create_work_dir("server_unit_cache");
    let library_path = work_dir.join("library.php");
    std::fs::write(
        work_dir.join("index.php"),
        "<?php require __DIR__ . '/library.php';\n\
         $GLOBALS['request_count'] = ($GLOBALS['request_count'] ?? 0) + 1;\n\
         echo describe_library(), ' ', count_calls(), ' ', count_calls(), ' ', $GLOBALS['request_count'], ' ',\n\
             defined('LIBRARY_LOADED') ? 'defined' : 'undefined', ' ', LibraryItem::$itemCount++, ' ', ini_get('precision');\n\
         ini_set('precision', '5');\n",
    )
    .expect("the script is written");
    let write_library = |version_text: &str| {
        std::fs::write(
            &library_path,
            format!(
                "<?php define('LIBRARY_LOADED', true);\n\
                 class LibraryItem {{ public static $itemCount = 0; }}\n\
                 function describe_library() {{ return '{version_text}'; }}\n\
                 function count_calls() {{ static $callCount = 0; return ++$callCount; }}\n"
            ),
        )
        .expect("the library is written");
    };
    write_library("first");
    let port_number = 60000 + (std::process::id() % 5000) as u16;
    let mut server_guard = ServerProcessGuard {
        server_process: Command::new(env!("CARGO_BIN_EXE_nphp"))
            .args(["-n", "-S", &format!("127.0.0.1:{port_number}"), "-t"])
            .arg(&work_dir)
            .stderr(Stdio::null())
            .spawn()
            .expect("the server starts"),
    };
    let request_text = "GET / HTTP/1.1\r\nHost: x\r\n\r\n";
    let first_response = send_http_request(port_number, request_text);
    let second_response = send_http_request(port_number, request_text);
    // Another length, so the change shows even within the same second.
    write_library("second version");
    let third_response = send_http_request(port_number, request_text);
    let _ = server_guard.server_process.kill();
    drop(server_guard);
    let _ = std::fs::remove_dir_all(&work_dir);
    for response_text in [&first_response, &second_response] {
        assert!(
            response_text.ends_with("\r\n\r\nfirst 1 2 1 defined 0 14"),
            "{response_text}"
        );
    }
    assert!(
        third_response.ends_with("\r\n\r\nsecond version 1 2 1 defined 0 14"),
        "{third_response}"
    );
}

#[test]
fn check_request_runner_matches_php_server() {
    let Some(php_binary) = find_php_binary() else {
        assert!(
            std::env::var("NPHP_REQUIRE_PHP").as_deref() != Ok("1"),
            "PHP 8.5 is required (NPHP_REQUIRE_PHP=1)"
        );
        return;
    };
    let work_dir = create_work_dir("request");
    std::fs::write(
        work_dir.join("index.php"),
        "<?php setcookie('seen_value', 'yes'); header('X-Method: ' . $_SERVER['REQUEST_METHOD']);\n\
         foreach (['REQUEST_URI', 'SCRIPT_NAME', 'PATH_INFO', 'QUERY_STRING', 'CONTENT_TYPE', 'HTTP_X_CUSTOM', 'SERVER_NAME', 'SERVER_PORT', 'REMOTE_ADDR'] as $serverKey) {\n\
             echo $serverKey, '=', $_SERVER[$serverKey] ?? '(none)', \"\\n\";\n\
         }\n\
         echo json_encode([$_GET, $_POST, $_COOKIE, $_REQUEST, php_sapi_name()]), \"\\n\";\n\
         foreach ($_FILES as $fileKey => $fileEntry) {\n\
             echo $fileKey, ' ', $fileEntry['name'], ' ', $fileEntry['type'], ' ', $fileEntry['size'], ' ', $fileEntry['error'], ' ', file_get_contents($fileEntry['tmp_name']), \"\\n\";\n\
             $tempPath = $fileEntry['tmp_name'];\n\
             set_error_handler(function ($errorLevel, $errorMessage) use ($tempPath) { echo str_replace($tempPath, 'TEMP', $errorMessage), \"\\n\"; return true; });\n\
             var_dump(is_uploaded_file($tempPath), is_uploaded_file(__FILE__), move_uploaded_file(__FILE__, __DIR__ . '/copied.php'));\n\
             var_dump(move_uploaded_file($tempPath, __DIR__ . '/missing_dir/moved.txt'));\n\
             var_dump(move_uploaded_file($tempPath, __DIR__ . '/moved.txt'), file_exists($tempPath), is_uploaded_file($tempPath));\n\
             var_dump(file_get_contents(__DIR__ . '/moved.txt'), decoct(fileperms(__DIR__ . '/moved.txt') & 0777), move_uploaded_file($tempPath, __DIR__ . '/again.txt'));\n\
             unlink(__DIR__ . '/moved.txt');\n\
             restore_error_handler();\n\
         }\n\
         echo file_get_contents('php://input');\n",
    )
    .expect("the script is written");
    let multipart_body = "--edge\r\nContent-Disposition: form-data; name=\"field_name\"\r\n\r\nfield value\r\n\
        --edge\r\nContent-Disposition: form-data; name=\"upload_file\"; filename=\"note.txt\"\r\nContent-Type: text/plain\r\n\r\nfile text\r\n--edge--\r\n";
    let request_items = [
        "GET /index.php/extra/path?a=1&b[]=2 HTTP/1.1\r\nHost: x\r\nCookie: first_cookie=1; second_cookie=two\r\nX-Custom: custom value\r\n\r\n".to_string(),
        "POST /?q=3 HTTP/1.1\r\nHost: x\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: 10\r\n\r\np=1&q[x]=2".to_string(),
        format!(
            "POST /index.php HTTP/1.1\r\nHost: x\r\nContent-Type: multipart/form-data; boundary=edge\r\nContent-Length: {}\r\n\r\n{multipart_body}",
            multipart_body.len()
        ),
        "GET /missing.txt HTTP/1.1\r\nHost: x\r\n\r\n".to_string(),
    ];
    let port_number = 20000 + ((std::process::id() + 7919) % 20000) as u16;
    let server_address = format!("127.0.0.1:{port_number}");
    let php_guard = ServerProcessGuard {
        server_process: Command::new(&php_binary)
            .args(["-n", "-S", &server_address, "-t"])
            .arg(&work_dir)
            .stderr(Stdio::null())
            .spawn()
            .expect("php's server starts"),
    };
    let mut php_response_items = Vec::new();
    for request_text in &request_items {
        php_response_items.push(send_http_request(port_number, request_text));
    }
    drop(php_guard);
    for (request_text, php_response) in request_items.iter().zip(&php_response_items) {
        let mut runner_process = Command::new(env!("CARGO_BIN_EXE_nphp"))
            .args(["request", "-n", "-S", &server_address, "-t"])
            .arg(&work_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("nphp request runs");
        if let Some(mut runner_stdin) = runner_process.stdin.take() {
            runner_stdin
                .write_all(request_text.as_bytes())
                .expect("the request is written");
        }
        let runner_output = runner_process
            .wait_with_output()
            .expect("nphp request finishes");
        let runner_response = String::from_utf8_lossy(&runner_output.stdout).into_owned();
        assert_eq!(
            remove_date_header(&runner_response),
            remove_date_header(php_response),
            "{request_text}"
        );
    }
    let _ = std::fs::remove_dir_all(&work_dir);
}

/// A web server the test started: it is stopped when the guard is
/// dropped, also when the test panics, so a failing test leaves no
/// server running.
struct ServerProcessGuard {
    server_process: std::process::Child,
}

impl Drop for ServerProcessGuard {
    fn drop(&mut self) {
        let _ = self.server_process.kill();
        let _ = self.server_process.wait();
    }
}

/// A response without its `Date:` header, which changes every second.
fn remove_date_header(response_text: &str) -> String {
    response_text
        .split("\r\n")
        .filter(|header_line| !header_line.starts_with("Date: "))
        .collect::<Vec<_>>()
        .join("\r\n")
}

/// Sends a raw request, retrying while the server starts; the whole
/// response.
fn send_http_request(port_number: u16, request_text: &str) -> String {
    for _ in 0..100 {
        if let Ok(mut client_stream) = std::net::TcpStream::connect(("127.0.0.1", port_number)) {
            client_stream
                .write_all(request_text.as_bytes())
                .expect("the request is sent");
            let mut response_bytes = Vec::new();
            let _ = client_stream.read_to_end(&mut response_bytes);
            return String::from_utf8_lossy(&response_bytes).into_owned();
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("the server didn't start on port {port_number}");
}

/// The usage text names the program after its path; the rest must match.
fn normalize_usage_text(stderr_bytes: &[u8]) -> String {
    String::from_utf8_lossy(stderr_bytes).replace("nphp ", "php ")
}

fn run_cli_case(mut engine_command: Command, cli_case: &CliCase, work_dir: &Path) -> Output {
    let mut child_process = engine_command
        .args(cli_case.arg_items)
        .current_dir(work_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|spawn_error| panic!("cannot run {engine_command:?}: {spawn_error}"));
    if let Some(mut child_stdin) = child_process.stdin.take() {
        let _ = child_stdin.write_all(cli_case.stdin_text.as_bytes());
    }
    child_process
        .wait_with_output()
        .expect("the command finishes")
}

fn create_work_dir(dir_label: &str) -> PathBuf {
    let work_dir =
        std::env::temp_dir().join(format!("nphp_php_cli_{dir_label}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work_dir);
    std::fs::create_dir_all(&work_dir).expect("the folder is created");
    std::fs::canonicalize(&work_dir).expect("the folder exists")
}

/// `php` or `php8.5`, if it is PHP 8.5.
fn find_php_binary() -> Option<String> {
    ["php", "php8.5"].iter().find_map(|binary_name| {
        let command_output = Command::new(binary_name)
            .args([
                "-n",
                "-r",
                "echo PHP_MAJOR_VERSION, '.', PHP_MINOR_VERSION;",
            ])
            .output()
            .ok()?;
        (command_output.stdout == b"8.5").then(|| binary_name.to_string())
    })
}
