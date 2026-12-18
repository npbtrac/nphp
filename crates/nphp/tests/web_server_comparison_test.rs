//! `script-web.php` behind nginx and Apache, compared with PHP 8.5.13 behind the
//! same web server (epic 13, #97). Each web server answers through these
//! routes, all with the same web server configuration but the backend:
//!
//! | Route | nginx | Apache |
//! |---|---|---|
//! | PHP, the reference | `fastcgi_pass` to PHP-FPM | `mod_proxy_fcgi` to PHP-FPM |
//! | nphp over FastCGI | `fastcgi_pass` to `--fastcgi` | `mod_proxy_fcgi` to `--fastcgi` |
//! | nphp over HTTP | `proxy_pass` to `--http` | `mod_proxy_http` (by mod_rewrite's `[P]`) to `--http` |
//!
//! and nphp runs in both modes, `nphp serve` and the compiled program: four
//! nphp routes per web server. Each request is sent to PHP's route and to
//! every nphp route, and each nphp answer must be PHP's: the same status
//! line, the same headers (but `Date`, which changes every second, and
//! `X-Powered-By`, PHP's own advertising, which nphp doesn't send; in any
//! order) and the same body, byte for byte.
//!
//! The script adds two `rand(1, 100)`, so its sum changes from one answer to
//! the next: its page is compared with the sum taken out, once checked to
//! be from 2 to 200. A copy whose `rand()` calls have one possible value
//! each (`rand(49, 49)`) is compared byte for byte, whole.
//!
//! Not compared, on purpose: `view.php` alone (PHP warns about `$sum` and
//! prints the page; nphp stops with a 500, as the overview says) and
//! methods other than GET (nphp serves only GET).
//!
//! It needs PHP-FPM 8.5.13, nginx and Apache with `mod_proxy_fcgi`,
//! `mod_proxy_http` and `mod_rewrite`, so it runs only when asked, in the comparison image
//! (CI does this on every pull request) or on any Linux machine with them:
//!
//! ```text
//! cargo test --release --test web_server_comparison_test -- --ignored --nocapture
//! ```
//!
//! `PHP_FPM_BINARY` names another PHP-FPM than `php-fpm` or `php-fpm8.5`.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;
use common::RunLimit;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::{Duration, Instant};

/// The PHP every answer is compared with.
const PHP_VERSION_TEXT: &str = "8.5.13";
/// The requests sent to every route.
const REQUEST_TARGET_ITEMS: [&str; 6] = [
    "/",
    "/index.php",
    "/index.php?name=value&other=1",
    "/missing.php",
    "/.hidden.php",
    "/folder/index.php",
];
/// How many times each request is sent: the sum changes every time.
const ROUND_COUNT: usize = 3;
/// Headers that may differ (their names in lower case).
const IGNORED_HEADER_ITEMS: [&str; 2] = ["date", "x-powered-by"];
const PAGE_PREFIX: &[u8] = b"<strong> Value is ";
const RANDOM_RAND_CALL: &str = "rand(1, 100) + rand(1, 100)";
const FIXED_RAND_CALL: &str = "rand(49, 49) + rand(49, 49)";
/// The FastCGI parameters nginx sends, the same for PHP-FPM and nphp
/// (those of Debian's `fastcgi_params`).
const NGINX_FASTCGI_PARAMS: &str = "\
      fastcgi_param QUERY_STRING $query_string;\n\
      fastcgi_param REQUEST_METHOD $request_method;\n\
      fastcgi_param CONTENT_TYPE $content_type;\n\
      fastcgi_param CONTENT_LENGTH $content_length;\n\
      fastcgi_param SCRIPT_NAME $fastcgi_script_name;\n\
      fastcgi_param SCRIPT_FILENAME $document_root$fastcgi_script_name;\n\
      fastcgi_param REQUEST_URI $request_uri;\n\
      fastcgi_param DOCUMENT_URI $document_uri;\n\
      fastcgi_param DOCUMENT_ROOT $document_root;\n\
      fastcgi_param SERVER_PROTOCOL $server_protocol;\n\
      fastcgi_param GATEWAY_INTERFACE CGI/1.1;\n\
      fastcgi_param SERVER_SOFTWARE nginx/$nginx_version;\n\
      fastcgi_param REMOTE_ADDR $remote_addr;\n\
      fastcgi_param REMOTE_PORT $remote_port;\n\
      fastcgi_param SERVER_ADDR $server_addr;\n\
      fastcgi_param SERVER_PORT $server_port;\n\
      fastcgi_param SERVER_NAME $server_name;\n\
      fastcgi_param REDIRECT_STATUS 200;\n";

/// A process this test started, stopped when it is dropped.
struct RunningProcess {
    child_process: Child,
    process_name: String,
}

impl Drop for RunningProcess {
    fn drop(&mut self) {
        // SIGTERM first, so a server stops its own children.
        let _ = Command::new("kill")
            .arg(self.child_process.id().to_string())
            .status();
        let start_time = Instant::now();
        while start_time.elapsed() < Duration::from_secs(5) {
            if let Ok(Some(_)) = self.child_process.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child_process.kill();
        let _ = self.child_process.wait();
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum ServeMode {
    Interpreter,
    Compiled,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum BackendProtocol {
    FastCgi,
    PlainHttp,
}

/// A folder of scripts the web servers serve.
struct ScriptFolder {
    folder_name: &'static str,
    folder_path: PathBuf,
    is_sum_random: bool,
}

/// Where a web server sends PHP requests.
#[derive(Clone, Copy)]
struct WebBackend {
    backend_protocol: BackendProtocol,
    backend_port: u16,
}

/// One route through a web server: what it is called and its port.
struct WebRoute {
    route_name: String,
    web_port: u16,
}

/// An answer, as it is compared: the status line, the headers that
/// count (as `name: value`, the name in lower case, sorted) and the body.
#[derive(Debug, PartialEq)]
struct WebAnswer {
    status_line: String,
    header_items: Vec<String>,
    body_bytes: Vec<u8>,
}

/// A free port no other part of this run takes, from a counter (as in
/// server_mode_test.rs), below Linux's ephemeral ports.
fn find_free_port() -> u16 {
    static NEXT_PORT: AtomicU16 = AtomicU16::new(0);
    let _ = NEXT_PORT.compare_exchange(
        0,
        10_000 + (std::process::id() % 20_000) as u16,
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

/// The path of `program_name` when it is installed (in PATH or sbin).
fn find_installed_program(program_name: &str) -> Option<PathBuf> {
    let path_text = std::env::var("PATH").unwrap_or_default();
    path_text
        .split(':')
        .chain(["/usr/sbin", "/usr/local/sbin", "/sbin"])
        .map(|folder_text| Path::new(folder_text).join(program_name))
        .find(|program_path| program_path.is_file())
}

fn find_required_program(program_name_items: &[&str], what_text: &str) -> PathBuf {
    program_name_items
        .iter()
        .find_map(|program_name| find_installed_program(program_name))
        .unwrap_or_else(|| panic!("{what_text} is not installed ({program_name_items:?})"))
}

fn find_php_fpm_binary() -> PathBuf {
    match std::env::var("PHP_FPM_BINARY") {
        Ok(binary_path) => PathBuf::from(binary_path),
        Err(_) => find_required_program(&["php-fpm", "php-fpm8.5"], "PHP-FPM"),
    }
}

/// The folder of Apache's modules, which must have mod_proxy_fcgi,
/// mod_proxy_http and mod_rewrite.
fn find_apache_module_folder() -> PathBuf {
    [
        "/usr/lib/apache2/modules",
        "/usr/lib64/httpd/modules",
        "/usr/lib/httpd/modules",
        "/usr/libexec/apache2",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|module_folder| {
        module_folder.join("mod_proxy_fcgi.so").is_file()
            && module_folder.join("mod_proxy_http.so").is_file()
            && module_folder.join("mod_rewrite.so").is_file()
    })
    .expect("Apache's modules, with mod_proxy_fcgi, mod_proxy_http and mod_rewrite")
}

/// Waits until something listens on `server_port`; when the process ends
/// first or nothing listens within 10 seconds, fails with its log.
fn wait_for_listening(running_process: &mut RunningProcess, server_port: u16, log_path: &Path) {
    let start_time = Instant::now();
    while TcpStream::connect(("127.0.0.1", server_port)).is_err() {
        let exit_status = running_process.child_process.try_wait().ok().flatten();
        if exit_status.is_some() || start_time.elapsed() > Duration::from_secs(10) {
            panic!(
                "{} does not listen on {server_port} (exit: {exit_status:?}):\n{}",
                running_process.process_name,
                read_log_file(log_path)
            );
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn read_log_file(log_path: &Path) -> String {
    let log_text = std::fs::read_to_string(log_path).unwrap_or_default();
    format!("--- {}:\n{log_text}", log_path.display())
}

/// Starts `server_command`, its output going to `log_path`, and waits
/// until it listens on `server_port`.
fn start_listening_process(
    mut server_command: Command,
    process_name: String,
    server_port: u16,
    log_path: &Path,
) -> RunningProcess {
    let log_file = std::fs::File::create(log_path).expect("a log file");
    let child_process = server_command
        .stdin(Stdio::null())
        .stdout(log_file.try_clone().expect("a log file"))
        .stderr(log_file)
        .spawn()
        .unwrap_or_else(|spawn_error| panic!("{process_name} starts: {spawn_error}"));
    let mut running_process = RunningProcess {
        child_process,
        process_name,
    };
    wait_for_listening(&mut running_process, server_port, log_path);
    running_process
}

/// The two folders, each with `script-web.php` as its `index.php`: as it
/// is, and with a fixed sum.
fn create_script_folders(work_folder: &Path) -> Vec<ScriptFolder> {
    let source_folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../comparison");
    let mut folder_items = Vec::new();
    for (folder_name, is_sum_random) in [("script-web", true), ("script-web-fixed-sum", false)] {
        let folder_path = work_folder.join(folder_name);
        std::fs::create_dir_all(&folder_path).expect("a folder");
        for (source_name, file_name) in [("script-web.php", "index.php"), ("view.php", "view.php")]
        {
            let mut file_text =
                std::fs::read_to_string(source_folder.join(source_name)).expect("the script");
            if !is_sum_random && file_name == "index.php" {
                assert!(file_text.contains(RANDOM_RAND_CALL), "{file_text}");
                file_text = file_text.replace(RANDOM_RAND_CALL, FIXED_RAND_CALL);
            }
            std::fs::write(folder_path.join(file_name), file_text).expect("a script");
        }
        folder_items.push(ScriptFolder {
            folder_name,
            folder_path,
            is_sum_random,
        });
    }
    folder_items
}

/// Checks that `php_fpm_binary` is PHP-FPM 8.5.13.
fn check_php_fpm_version(php_fpm_binary: &Path) {
    let version_output = Command::new(php_fpm_binary)
        .args(["-n", "-v"])
        .output_within_limit()
        .unwrap_or_else(|run_error| panic!("{}: {run_error}", php_fpm_binary.display()));
    let version_text = String::from_utf8_lossy(&version_output.stdout);
    assert!(
        version_text.starts_with(&format!("PHP {PHP_VERSION_TEXT} (fpm-fcgi)")),
        "{} is not PHP-FPM {PHP_VERSION_TEXT}: {version_text}",
        php_fpm_binary.display()
    );
    println!("{}", version_text.lines().next().unwrap_or_default());
}

/// PHP-FPM with no php.ini (`-n`: no OPcache, no JIT), as `php -n` in
/// php_comparison_test.rs; it serves any folder, by SCRIPT_FILENAME.
fn start_php_fpm(php_fpm_binary: &Path, work_folder: &Path) -> (RunningProcess, u16) {
    let fpm_folder = work_folder.join("php-fpm");
    std::fs::create_dir_all(&fpm_folder).expect("a folder");
    let fpm_port = find_free_port();
    let config_text = format!(
        "[global]\nerror_log = {fpm}/error.log\npid = {fpm}/php-fpm.pid\ndaemonize = no\n\
         [comparison]\nlisten = 127.0.0.1:{fpm_port}\npm = static\npm.max_children = 4\n",
        fpm = fpm_folder.display(),
    );
    let config_path = fpm_folder.join("php-fpm.conf");
    std::fs::write(&config_path, config_text).expect("PHP-FPM's configuration");
    let mut fpm_command = Command::new(php_fpm_binary);
    fpm_command.arg("-n").arg("-F").arg("-y").arg(&config_path);
    let running_process = start_listening_process(
        fpm_command,
        "PHP-FPM".to_string(),
        fpm_port,
        &fpm_folder.join("stderr.log"),
    );
    (running_process, fpm_port)
}

/// Compiles the folder's `index.php` to `program_name` in `work_folder`,
/// outside the folder the web servers serve.
fn compile_index(script_folder: &ScriptFolder, work_folder: &Path, program_name: &str) -> PathBuf {
    let program_path = work_folder.join(program_name);
    let compile_output = Command::new(env!("CARGO_BIN_EXE_nphp"))
        // No ini file of the machine: the tests set what they read.
        .env_remove("PHPRC")
        .env_remove("PHP_INI_SCAN_DIR")
        .current_dir(&script_folder.folder_path)
        .arg("compile")
        .arg("index.php")
        .arg("-o")
        .arg(&program_path)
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

/// Starts nphp on `script_folder` in `serve_mode` over `backend_protocol`.
fn start_nphp_backend(
    script_folder: &ScriptFolder,
    serve_mode: ServeMode,
    backend_protocol: BackendProtocol,
    work_folder: &Path,
) -> (RunningProcess, WebBackend) {
    let backend_port = find_free_port();
    let mut nphp_command = match serve_mode {
        ServeMode::Interpreter => {
            let mut nphp_command = Command::new(env!("CARGO_BIN_EXE_nphp"));
            nphp_command
                .env_remove("PHPRC")
                .env_remove("PHP_INI_SCAN_DIR");
            nphp_command.arg("serve").arg(&script_folder.folder_path);
            nphp_command
        }
        ServeMode::Compiled => Command::new(compile_index(
            script_folder,
            work_folder,
            &format!("{}-{backend_protocol:?}", script_folder.folder_name),
        )),
    };
    let protocol_option = match backend_protocol {
        BackendProtocol::FastCgi => "--fastcgi",
        BackendProtocol::PlainHttp => "--http",
    };
    nphp_command.args([protocol_option, &format!("127.0.0.1:{backend_port}")]);
    let process_name = format!(
        "nphp {serve_mode:?} {protocol_option} {}",
        script_folder.folder_name
    );
    let log_path = work_folder.join(format!(
        "nphp-{}-{serve_mode:?}-{backend_protocol:?}.log",
        script_folder.folder_name
    ));
    let running_process =
        start_listening_process(nphp_command, process_name, backend_port, &log_path);
    let web_backend = WebBackend {
        backend_protocol,
        backend_port,
    };
    (running_process, web_backend)
}

/// The name of a route through `web_name` to `serve_mode` over
/// `backend_protocol`, or to PHP-FPM when `serve_mode` is `None`.
fn make_route_name(
    web_name: &str,
    serve_mode: Option<ServeMode>,
    backend_protocol: BackendProtocol,
) -> String {
    let backend_text = match serve_mode {
        None => "PHP-FPM".to_string(),
        Some(ServeMode::Interpreter) => "nphp serve".to_string(),
        Some(ServeMode::Compiled) => "compiled nphp".to_string(),
    };
    let protocol_text = match backend_protocol {
        BackendProtocol::FastCgi => "FastCGI",
        BackendProtocol::PlainHttp => "HTTP",
    };
    format!("{web_name} to {backend_text} over {protocol_text}")
}

/// nginx's `server` block for one route: the same for PHP-FPM and nphp
/// over FastCGI (kept connections), `proxy_pass` for nphp over HTTP.
fn create_nginx_server_block(web_port: u16, root_folder: &Path, web_backend: WebBackend) -> String {
    let location_text = match web_backend.backend_protocol {
        BackendProtocol::FastCgi => format!(
            "      fastcgi_keep_conn on;\n{NGINX_FASTCGI_PARAMS}      fastcgi_pass backend_{web_port};\n"
        ),
        BackendProtocol::PlainHttp => format!("      proxy_pass http://backend_{web_port};\n"),
    };
    let keepalive_text = match web_backend.backend_protocol {
        BackendProtocol::FastCgi => " keepalive 4;",
        BackendProtocol::PlainHttp => "",
    };
    format!(
        "  upstream backend_{web_port} {{ server 127.0.0.1:{backend_port};{keepalive_text} }}\n\
         \x20 server {{\n    listen 127.0.0.1:{web_port};\n    root {root};\n    index index.php;\n\
         \x20   location ~ \\.php$ {{\n{location_text}    }}\n  }}\n",
        backend_port = web_backend.backend_port,
        root = root_folder.display(),
    )
}

/// Apache's virtual host for one route: the same `SetHandler` to
/// mod_proxy_fcgi for PHP-FPM and nphp over FastCGI. For nphp over HTTP,
/// mod_rewrite's `[P]` to mod_proxy_http picks the same requests: those
/// whose file name, once Apache has mapped the path to the folder, ends
/// in `.php`, whether the file is there or not (a missing folder, as in
/// `/folder/index.php`, is answered by Apache itself on both routes).
/// `SetHandler "proxy:http://..."` would send the file's path on disk.
fn create_apache_virtual_host(
    web_port: u16,
    root_folder: &Path,
    web_backend: WebBackend,
) -> String {
    let handler_text = match web_backend.backend_protocol {
        BackendProtocol::FastCgi => format!(
            "    <FilesMatch \"\\.php$\">\n      SetHandler \"proxy:fcgi://127.0.0.1:{}\"\n    </FilesMatch>\n",
            web_backend.backend_port
        ),
        BackendProtocol::PlainHttp => format!(
            "    RewriteEngine On\n    RewriteCond %{{REQUEST_FILENAME}} \\.php$\n\
             \x20   RewriteRule ^ \"http://127.0.0.1:{}%{{REQUEST_URI}}\" [P]\n",
            web_backend.backend_port
        ),
    };
    format!(
        "Listen 127.0.0.1:{web_port}\n<VirtualHost 127.0.0.1:{web_port}>\n\
         \x20 DocumentRoot {root}\n  DirectoryIndex index.php\n  <Directory {root}>\n\
         \x20   Require all granted\n{handler_text}  </Directory>\n</VirtualHost>\n",
        root = root_folder.display(),
    )
}

fn start_nginx(server_block_items: &[String], work_folder: &Path) -> RunningProcess {
    let nginx_binary = find_required_program(&["nginx"], "nginx");
    let nginx_folder = work_folder.join("nginx");
    std::fs::create_dir_all(&nginx_folder).expect("a folder");
    let config_text = format!(
        "daemon off;\nmaster_process off;\nworker_processes 1;\npid {nginx}/nginx.pid;\n\
         error_log {nginx}/error.log;\nevents {{ worker_connections 256; }}\n\
         http {{\n  access_log off;\n  client_body_temp_path {nginx}/body;\n\
         \x20 proxy_temp_path {nginx}/proxy;\n  fastcgi_temp_path {nginx}/fastcgi;\n\
         \x20 uwsgi_temp_path {nginx}/uwsgi;\n  scgi_temp_path {nginx}/scgi;\n{blocks}}}\n",
        nginx = nginx_folder.display(),
        blocks = server_block_items.concat(),
    );
    let config_path = nginx_folder.join("nginx.conf");
    std::fs::write(&config_path, config_text).expect("nginx's configuration");
    let mut nginx_command = Command::new(nginx_binary);
    nginx_command
        .arg("-p")
        .arg(&nginx_folder)
        .arg("-c")
        .arg(&config_path)
        .arg("-e")
        .arg(nginx_folder.join("error.log"));
    let first_port = find_listen_port(&server_block_items[0]);
    start_listening_process(
        nginx_command,
        "nginx".to_string(),
        first_port,
        &nginx_folder.join("stderr.log"),
    )
}

fn start_apache(virtual_host_items: &[String], work_folder: &Path) -> RunningProcess {
    let apache_binary = find_required_program(&["apache2", "httpd"], "Apache");
    let module_folder = find_apache_module_folder();
    let apache_folder = work_folder.join("apache");
    std::fs::create_dir_all(&apache_folder).expect("a folder");
    let mut config_text = String::new();
    for module_name in [
        "mpm_event",
        "authz_core",
        "dir",
        "unixd",
        "proxy",
        "proxy_fcgi",
        "proxy_http",
        "rewrite",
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
        "ServerRoot {apache}\nServerName localhost\nPidFile {apache}/apache.pid\n\
         DefaultRuntimeDir {apache}\nErrorLog {apache}/error.log\n{hosts}",
        apache = apache_folder.display(),
        hosts = virtual_host_items.concat(),
    ));
    let config_path = apache_folder.join("apache.conf");
    std::fs::write(&config_path, config_text).expect("Apache's configuration");
    let mut apache_command = Command::new(apache_binary);
    apache_command
        .arg("-f")
        .arg(&config_path)
        .arg("-DFOREGROUND");
    let first_port = find_listen_port(&virtual_host_items[0]);
    start_listening_process(
        apache_command,
        "Apache".to_string(),
        first_port,
        &apache_folder.join("stderr.log"),
    )
}

/// The port of the first `listen 127.0.0.1:` or `Listen 127.0.0.1:` in
/// a piece of configuration.
fn find_listen_port(config_text: &str) -> u16 {
    let port_text = config_text
        .split_once("isten 127.0.0.1:")
        .map(|(_, rest_text)| rest_text)
        .and_then(|rest_text| {
            rest_text
                .split(|port_char: char| !port_char.is_ascii_digit())
                .next()
        })
        .expect("a listen line");
    port_text.parse().expect("a port")
}

/// A GET request over HTTP/1.0 (so no web server sends the body in
/// chunks), read until the server closes the connection.
fn send_http_get(web_port: u16, request_target: &str) -> Vec<u8> {
    let mut tcp_stream = TcpStream::connect(("127.0.0.1", web_port))
        .unwrap_or_else(|connect_error| panic!("connects to {web_port}: {connect_error}"));
    tcp_stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .expect("a timeout");
    let request_text =
        format!("GET {request_target} HTTP/1.0\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    tcp_stream
        .write_all(request_text.as_bytes())
        .expect("sends");
    let mut answer_bytes = Vec::new();
    tcp_stream
        .read_to_end(&mut answer_bytes)
        .unwrap_or_else(|read_error| panic!("reads from {web_port}: {read_error}"));
    answer_bytes
}

/// Splits an HTTP answer into what is compared; the headers lose
/// [`IGNORED_HEADER_ITEMS`], get their names in lower case and are sorted.
fn parse_web_answer(answer_bytes: &[u8]) -> Result<WebAnswer, String> {
    let head_end = answer_bytes
        .windows(4)
        .position(|byte_quad| byte_quad == b"\r\n\r\n")
        .ok_or_else(|| {
            format!(
                "no end of head: {:?}",
                String::from_utf8_lossy(answer_bytes)
            )
        })?;
    let head_text = std::str::from_utf8(&answer_bytes[..head_end])
        .map_err(|_| "a head that is not UTF-8".to_string())?;
    let mut head_lines = head_text.split("\r\n");
    let status_line = head_lines.next().unwrap_or_default().to_string();
    let mut header_items = Vec::new();
    for header_line in head_lines {
        let (header_name, header_value) = header_line
            .split_once(':')
            .ok_or_else(|| format!("a header line without ':': {header_line:?}"))?;
        let header_name = header_name.trim().to_ascii_lowercase();
        if !IGNORED_HEADER_ITEMS.contains(&header_name.as_str()) {
            header_items.push(format!("{header_name}: {}", header_value.trim()));
        }
    }
    header_items.sort();
    Ok(WebAnswer {
        status_line,
        header_items,
        body_bytes: answer_bytes[head_end + 4..].to_vec(),
    })
}

/// Takes the sum out of the script's page, `<strong> Value is N1` with N from
/// 2 to 200, so pages with different sums compare equal; any other body
/// is left as it is, so it shows in the difference.
fn mask_script_two_sum(body_bytes: &[u8]) -> Vec<u8> {
    let sum_bytes = body_bytes
        .strip_prefix(PAGE_PREFIX)
        .and_then(|rest_bytes| rest_bytes.strip_suffix(b"1"));
    let sum_value = sum_bytes
        .filter(|sum_bytes| {
            !sum_bytes.is_empty()
                && sum_bytes.len() <= 3
                && sum_bytes.iter().all(u8::is_ascii_digit)
        })
        .and_then(|sum_bytes| std::str::from_utf8(sum_bytes).ok())
        .and_then(|sum_text| sum_text.parse::<i64>().ok());
    match sum_value {
        Some(sum_value) if (2..=200).contains(&sum_value) => {
            [PAGE_PREFIX, b"<sum from 2 to 200>1"].concat()
        }
        _ => body_bytes.to_vec(),
    }
}

/// What differs between PHP's answer and nphp's, or `None` when they
/// are the same.
fn describe_difference(php_answer: &WebAnswer, nphp_answer: &WebAnswer) -> Option<String> {
    let mut difference_text = String::new();
    if php_answer.status_line != nphp_answer.status_line {
        difference_text.push_str(&format!(
            "  status: PHP {:?}, nphp {:?}\n",
            php_answer.status_line, nphp_answer.status_line
        ));
    }
    for header_item in &php_answer.header_items {
        if !nphp_answer.header_items.contains(header_item) {
            difference_text.push_str(&format!("  header only from PHP: {header_item:?}\n"));
        }
    }
    for header_item in &nphp_answer.header_items {
        if !php_answer.header_items.contains(header_item) {
            difference_text.push_str(&format!("  header only from nphp: {header_item:?}\n"));
        }
    }
    if php_answer.body_bytes != nphp_answer.body_bytes {
        let first_offset = php_answer
            .body_bytes
            .iter()
            .zip(&nphp_answer.body_bytes)
            .position(|(php_byte, nphp_byte)| php_byte != nphp_byte)
            .unwrap_or_else(|| {
                php_answer
                    .body_bytes
                    .len()
                    .min(nphp_answer.body_bytes.len())
            });
        difference_text.push_str(&format!(
            "  body differs from byte {first_offset}:\n    PHP:  {:?}\n    nphp: {:?}\n",
            String::from_utf8_lossy(&php_answer.body_bytes),
            String::from_utf8_lossy(&nphp_answer.body_bytes),
        ));
    }
    (!difference_text.is_empty()).then_some(difference_text)
}

/// Gets `request_target` through `web_route` and gives it as compared.
fn fetch_compared_answer(
    web_route: &WebRoute,
    request_target: &str,
    is_sum_random: bool,
) -> WebAnswer {
    let answer_bytes = send_http_get(web_route.web_port, request_target);
    let mut web_answer = parse_web_answer(&answer_bytes)
        .unwrap_or_else(|parse_error| panic!("{}: {parse_error}", web_route.route_name));
    if is_sum_random {
        web_answer.body_bytes = mask_script_two_sum(&web_answer.body_bytes);
    }
    web_answer
}

/// Sends every request to PHP's route and to each nphp route; gives the
/// differences found, and prints one line per nphp route.
fn compare_web_routes(
    php_route: &WebRoute,
    nphp_route_items: &[WebRoute],
    script_folder: &ScriptFolder,
) -> Vec<String> {
    let mut difference_items = Vec::new();
    for nphp_route in nphp_route_items {
        let mut answer_count = 0;
        let mut route_difference_count = 0;
        for request_target in REQUEST_TARGET_ITEMS {
            for _ in 0..ROUND_COUNT {
                let php_answer =
                    fetch_compared_answer(php_route, request_target, script_folder.is_sum_random);
                let nphp_answer =
                    fetch_compared_answer(nphp_route, request_target, script_folder.is_sum_random);
                answer_count += 1;
                if let Some(difference_text) = describe_difference(&php_answer, &nphp_answer) {
                    route_difference_count += 1;
                    difference_items.push(format!(
                        "{} ({}), GET {request_target}, against {}:\n{difference_text}",
                        nphp_route.route_name, script_folder.folder_name, php_route.route_name
                    ));
                }
            }
        }
        println!(
            "{}: {} ({}): {} of {answer_count} answers are PHP's",
            if route_difference_count == 0 {
                "ok"
            } else {
                "DIFFERENT"
            },
            nphp_route.route_name,
            script_folder.folder_name,
            answer_count - route_difference_count,
        );
    }
    difference_items
}

#[test]
#[ignore = "needs PHP-FPM 8.5.13, nginx and Apache: run with --ignored, in the comparison image"]
fn compare_script_two_behind_web_servers() {
    let php_fpm_binary = find_php_fpm_binary();
    check_php_fpm_version(&php_fpm_binary);
    let work_folder =
        std::env::temp_dir().join(format!("nphp-web-comparison-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work_folder);
    std::fs::create_dir_all(&work_folder).expect("a folder");
    let script_folder_items = create_script_folders(&work_folder);
    let mut process_items = Vec::new();
    let (fpm_process, fpm_port) = start_php_fpm(&php_fpm_binary, &work_folder);
    process_items.push(fpm_process);
    let fpm_backend = WebBackend {
        backend_protocol: BackendProtocol::FastCgi,
        backend_port: fpm_port,
    };
    // For each web server, each folder: PHP's route, then nphp's four.
    let mut route_plan_items = Vec::new();
    for script_folder in &script_folder_items {
        let mut backend_items = vec![(None, fpm_backend)];
        for serve_mode in [ServeMode::Interpreter, ServeMode::Compiled] {
            for backend_protocol in [BackendProtocol::FastCgi, BackendProtocol::PlainHttp] {
                let (nphp_process, nphp_backend) =
                    start_nphp_backend(script_folder, serve_mode, backend_protocol, &work_folder);
                process_items.push(nphp_process);
                backend_items.push((Some(serve_mode), nphp_backend));
            }
        }
        route_plan_items.push((script_folder, backend_items));
    }
    let mut difference_items = Vec::new();
    for web_name in ["nginx", "Apache"] {
        let mut config_items = Vec::new();
        let mut folder_route_items = Vec::new();
        for (script_folder, backend_items) in &route_plan_items {
            let mut route_items = Vec::new();
            for (serve_mode, web_backend) in backend_items {
                let web_port = find_free_port();
                config_items.push(if web_name == "nginx" {
                    create_nginx_server_block(web_port, &script_folder.folder_path, *web_backend)
                } else {
                    create_apache_virtual_host(web_port, &script_folder.folder_path, *web_backend)
                });
                route_items.push(WebRoute {
                    route_name: make_route_name(
                        web_name,
                        *serve_mode,
                        web_backend.backend_protocol,
                    ),
                    web_port,
                });
            }
            folder_route_items.push((*script_folder, route_items));
        }
        let web_process = if web_name == "nginx" {
            start_nginx(&config_items, &work_folder)
        } else {
            start_apache(&config_items, &work_folder)
        };
        for (script_folder, mut route_items) in folder_route_items {
            let php_route = route_items.remove(0);
            difference_items.extend(compare_web_routes(&php_route, &route_items, script_folder));
        }
        drop(web_process);
    }
    drop(process_items);
    if !difference_items.is_empty() {
        let mut log_text = String::new();
        for log_path in [
            work_folder.join("php-fpm/error.log"),
            work_folder.join("nginx/error.log"),
            work_folder.join("apache/error.log"),
        ] {
            log_text.push_str(&read_log_file(&log_path));
        }
        panic!(
            "{} answers differ from PHP's:\n{}\n{log_text}",
            difference_items.len(),
            difference_items.concat()
        );
    }
    let _ = std::fs::remove_dir_all(&work_folder);
}

#[test]
fn parse_answer_keeps_what_counts() {
    let web_answer = parse_web_answer(
        b"HTTP/1.1 200 OK\r\nServer: nginx\r\nDate: Thu, 10 Dec 2026 04:52:52 GMT\r\n\
          Content-Type: text/html; charset=UTF-8\r\nX-Powered-By: PHP/8.5.13\r\n\
          Connection: close\r\n\r\n<strong> Value is 981",
    )
    .expect("an answer");
    assert_eq!(
        web_answer,
        WebAnswer {
            status_line: "HTTP/1.1 200 OK".to_string(),
            header_items: vec![
                "connection: close".to_string(),
                "content-type: text/html; charset=UTF-8".to_string(),
                "server: nginx".to_string(),
            ],
            body_bytes: b"<strong> Value is 981".to_vec(),
        }
    );
    assert!(parse_web_answer(b"HTTP/1.1 200 OK\r\nServer: nginx\r\n").is_err());
    assert!(parse_web_answer(b"HTTP/1.1 200 OK\r\nno colon\r\n\r\n").is_err());
}

#[test]
fn mask_only_script_two_sums() {
    let masked_page = b"<strong> Value is <sum from 2 to 200>1".to_vec();
    for page_text in [
        "<strong> Value is 21",
        "<strong> Value is 981",
        "<strong> Value is 2001",
    ] {
        assert_eq!(
            mask_script_two_sum(page_text.as_bytes()),
            masked_page,
            "{page_text}"
        );
    }
    for page_text in [
        "<strong> Value is 11",
        "<strong> Value is 2011",
        "<strong> Value is 98",
        "<strong> Value is -51",
        "<strong> Value is 1",
        "File not found.\n",
    ] {
        assert_eq!(
            mask_script_two_sum(page_text.as_bytes()),
            page_text.as_bytes(),
            "{page_text}"
        );
    }
}

#[test]
fn describe_every_difference() {
    let php_answer = WebAnswer {
        status_line: "HTTP/1.1 404 Not Found".to_string(),
        header_items: vec!["content-type: text/html; charset=UTF-8".to_string()],
        body_bytes: b"File not found.\n".to_vec(),
    };
    let same_answer = WebAnswer {
        status_line: php_answer.status_line.clone(),
        header_items: php_answer.header_items.clone(),
        body_bytes: php_answer.body_bytes.clone(),
    };
    assert_eq!(describe_difference(&php_answer, &same_answer), None);
    let nphp_answer = WebAnswer {
        status_line: "HTTP/1.1 500 Internal Server Error".to_string(),
        header_items: vec!["content-type: text/plain; charset=UTF-8".to_string()],
        body_bytes: b"File not found\n".to_vec(),
    };
    let difference_text = describe_difference(&php_answer, &nphp_answer).expect("differences");
    for expected_text in [
        "status: PHP \"HTTP/1.1 404 Not Found\", nphp \"HTTP/1.1 500 Internal Server Error\"",
        "header only from PHP: \"content-type: text/html; charset=UTF-8\"",
        "header only from nphp: \"content-type: text/plain; charset=UTF-8\"",
        "body differs from byte 14:",
    ] {
        assert!(difference_text.contains(expected_text), "{difference_text}");
    }
    // A body that is a beginning of the other differs where it ends.
    let short_answer = WebAnswer {
        body_bytes: b"File".to_vec(),
        ..same_answer
    };
    let difference_text = describe_difference(&php_answer, &short_answer).expect("differences");
    assert!(
        difference_text.contains("from byte 4:"),
        "{difference_text}"
    );
}

#[test]
fn write_matching_web_configs() {
    let root_folder = Path::new("/srv/script-web");
    let fastcgi_backend = WebBackend {
        backend_protocol: BackendProtocol::FastCgi,
        backend_port: 9001,
    };
    let http_backend = WebBackend {
        backend_protocol: BackendProtocol::PlainHttp,
        backend_port: 9002,
    };
    // PHP-FPM's and nphp's FastCGI routes differ only in the port.
    let nginx_fastcgi = create_nginx_server_block(8001, root_folder, fastcgi_backend);
    assert!(nginx_fastcgi.contains("server 127.0.0.1:9001; keepalive 4;"));
    assert!(nginx_fastcgi.contains("fastcgi_pass backend_8001;"));
    assert!(nginx_fastcgi.contains("fastcgi_keep_conn on;"));
    assert!(nginx_fastcgi.contains("SCRIPT_FILENAME $document_root$fastcgi_script_name;"));
    assert_eq!(find_listen_port(&nginx_fastcgi), 8001);
    let nginx_http = create_nginx_server_block(8002, root_folder, http_backend);
    assert!(nginx_http.contains("proxy_pass http://backend_8002;"));
    assert!(!nginx_http.contains("fastcgi"));
    assert_eq!(find_listen_port(&nginx_http), 8002);
    let apache_fastcgi = create_apache_virtual_host(8003, root_folder, fastcgi_backend);
    assert!(apache_fastcgi.contains("SetHandler \"proxy:fcgi://127.0.0.1:9001\""));
    assert!(apache_fastcgi.contains("DocumentRoot /srv/script-web\n"));
    assert_eq!(find_listen_port(&apache_fastcgi), 8003);
    let apache_http = create_apache_virtual_host(8004, root_folder, http_backend);
    assert!(apache_http.contains("RewriteCond %{REQUEST_FILENAME} \\.php$\n"));
    assert!(apache_http.contains("RewriteRule ^ \"http://127.0.0.1:9002%{REQUEST_URI}\" [P]\n"));
    assert_eq!(find_listen_port(&apache_http), 8004);
    assert_eq!(
        make_route_name(
            "nginx",
            Some(ServeMode::Compiled),
            BackendProtocol::PlainHttp
        ),
        "nginx to compiled nphp over HTTP"
    );
    assert_eq!(
        make_route_name("Apache", None, BackendProtocol::FastCgi),
        "Apache to PHP-FPM over FastCGI"
    );
}
