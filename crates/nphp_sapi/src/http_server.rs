//! HTTP/1.1 for `nphp serve` (a production web server) and `nphp -S`
//! (PHP's built-in web server, php-src's `sapi/cli/php_cli_server.c`).
//!
//! Every connection gets a light thread of its own that reads its
//! requests and sends static files; a request for a PHP script goes to
//! the worker pool (the same pool and bytecode cache as `nphp fpm`), and
//! the worker streams the response to the client as the script writes it.
//! A connection waiting for its next request (keep-alive) or for a static
//! file never holds a worker, so a script can call its own server
//! (WordPress's cron and Site Health do) as long as another worker is
//! free.
//!
//! The two flavors differ where php's server is a development tool:
//!
//! - `php -S` ([`HttpFlavor::BuiltinServer`]) answers one request per
//!   connection (`Connection: close`), sends files whole, logs every
//!   connection and request on standard error, and is byte for byte
//!   php's;
//! - `nphp serve` ([`HttpFlavor::ProductionServer`]) keeps connections
//!   alive, frames responses with `Content-Length` or chunked transfer
//!   encoding, answers `Expect: 100-continue`, sends files with
//!   `ETag`/`Last-Modified` (and `304 Not Modified`), byte ranges and
//!   `HEAD`, never serves hidden files (`.env`, `.git/`, `.htaccess`), and
//!   has `fastcgi_finish_request()`.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};

use nphp_ext_api::sapi_request::SapiRequest;
use nphp_vm::VmSetting;

use crate::access_log::{HttpAccessRecord, HttpLogFormat, LogFile, format_http_access_line};
use crate::cgi_gateway::{decode_basic_authorization, read_configured_flag};
use crate::http_status::find_status_text;
use crate::locale_state::restore_start_locale;
use crate::mime_type_map::find_mime_type;
use crate::read_pacing::{PacedStream, PacingSetting, ReadPacing};
use crate::request_runner::run_script_file;
use crate::response_channel::{OUTPUT_BUFFER_SIZE, ResponseChannel, ResponseHead, ResponseSink};
use crate::server_scoreboard::{RequestDescription, ServerScoreboard, round_memory_peak};
use crate::status_page::StatusSetting;
use crate::worker_pool::{
    ConnectionStream, JobEnd, JobQueue, JobTake, PoolControl, PoolSetting, PoolWork, WaitOutcome,
    WorkerEvent, WorkerState, spawn_worker_pool,
};

/// Which server's behaviour to follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpFlavor {
    /// `php -S`.
    BuiltinServer,
    /// `nphp serve`.
    ProductionServer,
}

/// A server's settings.
pub struct HttpSetting {
    pub http_flavor: HttpFlavor,
    /// `SERVER_NAME`: the address the server listens on.
    pub server_name: String,
    pub port_number: u16,
    pub document_root: PathBuf,
    /// A script that every request runs first (`php -S`'s router); the
    /// request goes on to the file when it returns `false`.
    pub router_path: Option<PathBuf>,
    /// `php -S` with several workers puts the process id in its log lines.
    pub is_logging_pid: bool,
    /// The client's address, when the connection has none (`nphp
    /// request`).
    pub client_address_override: Option<String>,
    /// The largest request head, the most headers and the largest body.
    pub request_limit: HttpRequestLimit,
    /// How long a kept-alive connection waits for its next request.
    pub keep_alive_timeout: Duration,
    /// Whether every request is logged (the access log of `php -S`).
    pub is_logging_requests: bool,
    /// The most connections served at once (0: no limit). The next ones
    /// wait in the listening socket's backlog, as with nginx's
    /// `worker_connections` reached, until one closes.
    pub max_connection_count: usize,
    /// How long a request's head and body may take to arrive once its
    /// first byte did: a slow client gets `408 Request Timeout` (nginx's
    /// `client_header_timeout` and `client_body_timeout`).
    pub request_timeout: Duration,
    /// The status and ping pages (`--status-path`, `--ping-path`).
    pub status_setting: Option<StatusSetting>,
    /// The access log (`--access-log`).
    pub access_log: Option<HttpAccessLog>,
}

/// Where and how `nphp serve` logs each request.
pub struct HttpAccessLog {
    pub log_file: Arc<LogFile>,
    pub log_format: HttpLogFormat,
}

/// A running server: its settings, its workers' pool and its counts.
pub struct HttpServer {
    http_setting: Arc<HttpSetting>,
    pool_setting: PoolSetting,
    create_base_setting: Arc<dyn Fn() -> VmSetting + Send + Sync>,
    /// The pool new requests go to (a reload replaces it).
    current_pool: Mutex<Arc<HttpPool>>,
    server_scoreboard: Arc<ServerScoreboard>,
    /// Stopped when the server stops accepting connections.
    accept_control: Arc<PoolControl>,
    /// The connections open.
    connection_gate: CountGate,
    /// The requests being answered.
    busy_gate: CountGate,
}

/// A generation of workers and the queue they take requests from.
struct HttpPool {
    job_queue: Arc<JobQueue<HttpJob>>,
}

/// A count that can be waited on.
#[derive(Default)]
struct CountGate {
    gate_count: Mutex<usize>,
    count_changed: Condvar,
}

impl CountGate {
    fn change_count(&self, is_adding: bool) {
        let mut count_guard = self
            .gate_count
            .lock()
            .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner());
        if is_adding {
            *count_guard += 1;
        } else {
            *count_guard = count_guard.saturating_sub(1);
        }
        self.count_changed.notify_all();
    }

    /// Waits until the count is below `count_limit`, at most
    /// `wait_limit`; whether it is.
    fn wait_below(&self, count_limit: usize, wait_limit: Duration) -> bool {
        let deadline = Instant::now() + wait_limit;
        let mut count_guard = self
            .gate_count
            .lock()
            .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner());
        while *count_guard >= count_limit {
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            count_guard = self
                .count_changed
                .wait_timeout(count_guard, deadline - now)
                .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner())
                .0;
        }
        true
    }

    /// Counts one until the hold is dropped.
    fn hold_count(&self) -> CountHold<'_> {
        self.change_count(true);
        CountHold { count_gate: self }
    }
}

/// One counted in a [`CountGate`] while it lives.
struct CountHold<'gate> {
    count_gate: &'gate CountGate,
}

impl Drop for CountHold<'_> {
    fn drop(&mut self) {
        self.count_gate.change_count(false);
    }
}

/// Starts the worker pool of a server. `create_base_setting` makes the
/// setting a worker's requests start from (in the worker's thread).
pub fn start_http_server(
    http_setting: HttpSetting,
    mut pool_setting: PoolSetting,
    create_base_setting: Arc<dyn Fn() -> VmSetting + Send + Sync>,
) -> Arc<HttpServer> {
    let http_setting = Arc::new(http_setting);
    let server_scoreboard = pool_setting
        .server_scoreboard
        .clone()
        .unwrap_or_else(|| ServerScoreboard::create_scoreboard("www"));
    pool_setting.server_scoreboard = Some(server_scoreboard.clone());
    let first_pool = spawn_http_pool(&http_setting, &pool_setting, &create_base_setting);
    Arc::new(HttpServer {
        http_setting,
        pool_setting,
        create_base_setting,
        current_pool: Mutex::new(first_pool),
        server_scoreboard,
        accept_control: PoolControl::create_control(),
        connection_gate: CountGate::default(),
        busy_gate: CountGate::default(),
    })
}

fn spawn_http_pool(
    http_setting: &Arc<HttpSetting>,
    pool_setting: &PoolSetting,
    create_base_setting: &Arc<dyn Fn() -> VmSetting + Send + Sync>,
) -> Arc<HttpPool> {
    let job_queue = Arc::new(JobQueue::default());
    let http_work = Arc::new(HttpWork {
        http_setting: http_setting.clone(),
        job_queue: job_queue.clone(),
        create_base_setting: create_base_setting.clone(),
    });
    // The pool ends by itself once its queue is closed and drained.
    let _ = spawn_worker_pool(http_work, pool_setting.clone());
    Arc::new(HttpPool { job_queue })
}

impl HttpServer {
    pub fn get_setting(&self) -> &HttpSetting {
        &self.http_setting
    }

    /// The workers' scoreboard (the status page's).
    pub fn get_scoreboard(&self) -> &Arc<ServerScoreboard> {
        &self.server_scoreboard
    }

    /// A graceful reload (`SIGUSR2`): new workers, which read the
    /// configuration again, take the next requests; the old ones finish
    /// the requests they have, then end. The listening socket stays.
    pub fn reload_workers(&self) {
        self.server_scoreboard.restart_counters();
        let new_pool = spawn_http_pool(
            &self.http_setting,
            &self.pool_setting,
            &self.create_base_setting,
        );
        let old_pool = std::mem::replace(
            &mut *self
                .current_pool
                .lock()
                .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner()),
            new_pool,
        );
        old_pool.job_queue.close_queue();
    }

    /// Stops accepting connections: [`Self::run_accept_loop`] returns.
    pub fn stop_accepting(&self) {
        self.accept_control.stop_pool();
    }

    /// A graceful stop (`SIGQUIT`): no more connections, and the requests
    /// being answered finish, for at most `wait_limit`. True when they
    /// all did.
    pub fn finish_requests(&self, wait_limit: Duration) -> bool {
        self.stop_accepting();
        let is_finished = self.busy_gate.wait_below(1, wait_limit);
        self.current_pool
            .lock()
            .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner())
            .job_queue
            .close_queue();
        is_finished
    }

    /// Accepts connections until [`Self::stop_accepting`]; each one is
    /// served on a thread of its own. At the connection cap, the next
    /// connections wait in the socket's backlog.
    pub fn run_accept_loop(self: &Arc<Self>, tcp_listener: std::net::TcpListener) {
        let listen_fd = tcp_listener.as_raw_fd();
        let _ = tcp_listener.set_nonblocking(true);
        let max_connection_count = self.http_setting.max_connection_count;
        loop {
            if max_connection_count > 0 {
                while !self
                    .connection_gate
                    .wait_below(max_connection_count, Duration::from_millis(200))
                {
                    if self.accept_control.is_stopping() {
                        return;
                    }
                }
            }
            match self.accept_control.wait_for_readable(listen_fd, -1) {
                WaitOutcome::Stopped => return,
                WaitOutcome::TimedOut => continue,
                WaitOutcome::Failed(_) => {
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                }
                WaitOutcome::Readable => {}
            }
            let tcp_stream = match tcp_listener.accept() {
                Ok((tcp_stream, _)) => tcp_stream,
                Err(accept_error)
                    if matches!(
                        accept_error.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
                    ) =>
                {
                    continue;
                }
                Err(_) => {
                    // No more descriptors: wait for connections to close.
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                }
            };
            let _ = tcp_stream.set_nonblocking(false);
            let http_server = self.clone();
            self.connection_gate.change_count(true);
            let spawn_result = std::thread::Builder::new()
                .name("nphp-connection".to_string())
                .stack_size(256 * 1024)
                .spawn(move || {
                    http_server.serve_connection(ConnectionStream::Tcp(tcp_stream));
                    http_server.connection_gate.change_count(false);
                });
            if spawn_result.is_err() {
                self.connection_gate.change_count(false);
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }

    /// Serves the requests of one connection, on this thread.
    pub fn serve_connection(&self, connection_stream: ConnectionStream) {
        let http_setting = &*self.http_setting;
        let client_address = http_setting
            .client_address_override
            .clone()
            .unwrap_or_else(|| connection_stream.describe_peer());
        let Ok(write_stream) = connection_stream.clone_stream() else {
            return;
        };
        let is_builtin = http_setting.http_flavor == HttpFlavor::BuiltinServer;
        if is_builtin && http_setting.is_logging_requests {
            write_server_log(http_setting, &format!("{client_address} Accepted"));
        }
        let mut connection_reader = BufReader::with_capacity(
            16 * 1024,
            PacedStream::create_stream(
                connection_stream,
                PacingSetting {
                    idle_timeout: Some(Duration::from_secs(30)),
                    head_timeout: http_setting.request_timeout,
                    body_timeout: http_setting.request_timeout,
                },
            ),
        );
        let mut is_first_request = true;
        loop {
            connection_reader
                .get_mut()
                .begin_idle_phase(Some(if is_first_request || is_builtin {
                    Duration::from_secs(30)
                } else {
                    http_setting.keep_alive_timeout
                }));
            is_first_request = false;
            let mut send_continue = || {
                let _ = (&write_stream).write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
            };
            let read_result = read_http_request(
                &mut connection_reader,
                http_setting.http_flavor,
                &http_setting.request_limit,
                &mut send_continue,
            );
            let http_request = match read_result {
                Ok(Some(http_request)) => http_request,
                Ok(None) => break,
                Err(status_code) => {
                    let response_bytes =
                        build_error_page(http_setting, None, status_code, "", false);
                    let _ = (&write_stream).write_all(&response_bytes);
                    if is_builtin && http_setting.is_logging_requests {
                        write_server_log(
                            http_setting,
                            &format!("{client_address} Invalid request (Malformed HTTP request)"),
                        );
                    }
                    break;
                }
            };
            let is_keeping = {
                let _busy_hold = self.busy_gate.hold_count();
                self.dispatch_request(http_request, &write_stream, &client_address)
            };
            // A server that stops serves no more requests on the
            // connections it has.
            if !is_keeping || self.accept_control.is_stopping() {
                break;
            }
        }
        write_stream.shut_write();
        if is_builtin && http_setting.is_logging_requests {
            write_server_log(http_setting, &format!("{client_address} Closing"));
        }
    }

    /// Answers a request: the router, a script, or a file. Returns whether
    /// the connection can carry another request.
    fn dispatch_request(
        &self,
        http_request: HttpRequest,
        write_stream: &ConnectionStream,
        client_address: &str,
    ) -> bool {
        let http_setting = &*self.http_setting;
        let request_uri = http_request.request_uri.clone();
        let (uri_path, query_string) = match request_uri.split_once('?') {
            Some((uri_path, query_string)) => (uri_path, Some(query_string)),
            None => (request_uri.as_str(), None),
        };
        let uri_path = uri_path.split('#').next().unwrap_or_default();
        if let Some(status_setting) = &http_setting.status_setting
            && status_setting.is_status_uri(uri_path)
        {
            return self.send_status_page(
                status_setting,
                &http_request,
                uri_path,
                query_string.unwrap_or_default(),
                client_address,
                write_stream,
            );
        }
        let virtual_path = normalize_virtual_path(uri_path);
        // `nphp serve`: a folder asked for without its slash is redirected
        // to it, as nginx does, so the page's relative links work.
        if http_setting.http_flavor == HttpFlavor::ProductionServer
            && http_setting.router_path.is_none()
            && !uri_path.ends_with('/')
            && virtual_path != "/"
            && http_setting
                .document_root
                .join(virtual_path.trim_start_matches('/'))
                .is_dir()
        {
            let mut location_text = format!("{uri_path}/");
            if let Some(query_string) = query_string {
                location_text.push('?');
                location_text.push_str(query_string);
            }
            return send_redirect(
                http_setting,
                &http_request,
                &location_text,
                client_address,
                write_stream,
            );
        }
        let translated_path = translate_virtual_path(&http_setting.document_root, &virtual_path);
        let file_extension = translated_path
            .file_path
            .as_ref()
            .and_then(|file_path| file_path.extension())
            .map(|file_extension| file_extension.to_string_lossy().into_owned())
            .unwrap_or_default();
        let is_script =
            translated_path.file_path.is_some() && file_extension.eq_ignore_ascii_case("php");
        let http_request = Arc::new(http_request);
        let query_string = query_string.unwrap_or_default().to_string();
        let translated_path = Arc::new(translated_path);
        if let Some(router_path) = &http_setting.router_path {
            let job_reply = self.run_script_job(ScriptJob {
                http_request: http_request.clone(),
                query_string: query_string.clone(),
                translated_path: translated_path.clone(),
                script_path: router_path.clone(),
                client_address: client_address.to_string(),
                is_router: true,
                write_stream,
            });
            match job_reply {
                Some(JobReply::Answered { is_reusable, .. }) => return is_reusable,
                Some(JobReply::Declined) => {}
                None => return false,
            }
        }
        if is_script && let Some(script_path) = &translated_path.file_path {
            let job_reply = self.run_script_job(ScriptJob {
                http_request: http_request.clone(),
                query_string,
                translated_path: translated_path.clone(),
                script_path: script_path.clone(),
                client_address: client_address.to_string(),
                is_router: false,
                write_stream,
            });
            return match job_reply {
                Some(JobReply::Answered {
                    is_reusable,
                    response_code,
                    body_size,
                }) => {
                    log_response(
                        http_setting,
                        client_address,
                        response_code,
                        &http_request,
                        None,
                        body_size,
                    );
                    is_reusable
                }
                _ => false,
            };
        }
        send_static_file(
            http_setting,
            &http_request,
            &translated_path,
            &file_extension,
            client_address,
            write_stream,
        )
    }

    /// The status or ping page (php-fpm's `pm.status_path` and
    /// `ping.path`, for this server's workers).
    fn send_status_page(
        &self,
        status_setting: &StatusSetting,
        http_request: &HttpRequest,
        uri_path: &str,
        query_string: &str,
        client_address: &str,
        write_stream: &ConnectionStream,
    ) -> bool {
        let is_head = http_request.request_method == "HEAD";
        let Some(status_answer) =
            status_setting.answer_status_request(uri_path, query_string, is_head, "UTF-8", &|| {
                self.server_scoreboard.take_snapshot()
            })
        else {
            return false;
        };
        let is_keeping = http_request.is_keep_alive_wanted();
        let mut response_bytes =
            format!("HTTP/1.1 200 OK\r\nDate: {} GMT\r\n", format_http_date()).into_bytes();
        for header_line in &status_answer.header_items {
            response_bytes.extend_from_slice(header_line.as_bytes());
            response_bytes.extend_from_slice(b"\r\n");
        }
        response_bytes.extend_from_slice(
            format!("Content-Length: {}\r\n", status_answer.body_text.len()).as_bytes(),
        );
        if !is_keeping {
            response_bytes.extend_from_slice(b"Connection: close\r\n");
        }
        response_bytes.extend_from_slice(b"\r\n");
        response_bytes.extend_from_slice(status_answer.body_text.as_bytes());
        log_response(
            &self.http_setting,
            client_address,
            200,
            http_request,
            None,
            status_answer.body_text.len() as u64,
        );
        let mut write_stream = write_stream;
        write_stream.write_all(&response_bytes).is_ok() && is_keeping
    }

    /// Hands a script to a worker and waits for it to have answered.
    /// `None` when the worker went away (a panic).
    fn run_script_job(&self, script_job: ScriptJob) -> Option<JobReply> {
        let write_stream = script_job.write_stream.clone_stream().ok()?;
        // A one-slot channel: its slot is allocated here, so the worker's
        // send allocates nothing that this thread then frees (a block
        // freed on another thread than the one that allocated it stays
        // counted in the worker thread's allocation count; an unbounded
        // channel's first send allocates a block of 31 slots).
        let (reply_sender, reply_receiver) = mpsc::sync_channel(1);
        let mut http_job = HttpJob {
            write_stream,
            http_request: script_job.http_request,
            query_string: script_job.query_string,
            translated_path: script_job.translated_path,
            script_path: script_job.script_path,
            client_address: script_job.client_address,
            is_router: script_job.is_router,
            reply_sender,
        };
        loop {
            let current_pool = self
                .current_pool
                .lock()
                .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner())
                .clone();
            match current_pool.job_queue.push_job(http_job) {
                Ok(()) => break,
                Err(returned_job) => {
                    if self.accept_control.is_stopping() {
                        // The server stops: no worker takes new requests.
                        let response_bytes = build_error_page(
                            &self.http_setting,
                            Some(&returned_job.http_request),
                            503,
                            &returned_job.http_request.request_uri,
                            false,
                        );
                        let _ = (&returned_job.write_stream).write_all(&response_bytes);
                        return Some(JobReply::Answered {
                            is_reusable: false,
                            response_code: 503,
                            body_size: measure_page_body(&response_bytes),
                        });
                    }
                    // A reload closed the queue: the new pool takes it.
                    http_job = returned_job;
                    std::thread::yield_now();
                }
            }
        }
        reply_receiver.recv().ok()
    }
}

/// The status for a request that couldn't be read: `408` when the
/// client was too slow.
fn map_read_error(read_error: &std::io::Error) -> i64 {
    match read_error.kind() {
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => 408,
        _ => 400,
    }
}

/// The size of an error page's body (after its head).
fn measure_page_body(response_bytes: &[u8]) -> u64 {
    response_bytes
        .windows(4)
        .position(|byte_window| byte_window == b"\r\n\r\n")
        .map_or(0, |head_end| (response_bytes.len() - head_end - 4) as u64)
}

/// A script to run for a request, before it goes to a worker.
struct ScriptJob<'stream> {
    http_request: Arc<HttpRequest>,
    query_string: String,
    translated_path: Arc<TranslatedPath>,
    script_path: PathBuf,
    client_address: String,
    is_router: bool,
    write_stream: &'stream ConnectionStream,
}

/// A request for a worker.
pub struct HttpJob {
    write_stream: ConnectionStream,
    http_request: Arc<HttpRequest>,
    query_string: String,
    translated_path: Arc<TranslatedPath>,
    script_path: PathBuf,
    client_address: String,
    is_router: bool,
    reply_sender: mpsc::SyncSender<JobReply>,
}

/// What a worker tells the connection's thread.
enum JobReply {
    Answered {
        is_reusable: bool,
        response_code: i64,
        /// The bytes of the body sent, for the access log.
        body_size: u64,
    },
    /// The router returned `false` without output: the request goes on
    /// to the file.
    Declined,
}

/// What an HTTP server's workers do: run scripts for the connections'
/// threads.
struct HttpWork {
    http_setting: Arc<HttpSetting>,
    job_queue: Arc<JobQueue<HttpJob>>,
    create_base_setting: Arc<dyn Fn() -> VmSetting + Send + Sync>,
}

impl PoolWork for HttpWork {
    type WorkJob = HttpJob;

    fn take_job(&self, _pool_control: &PoolControl) -> JobTake<HttpJob> {
        self.job_queue.pop_job()
    }

    fn create_base_setting(&self) -> VmSetting {
        (self.create_base_setting)()
    }

    fn serve_job(&self, http_job: HttpJob, worker_state: &mut WorkerState) -> JobEnd {
        let reply_sender = http_job.reply_sender.clone();
        if let Some(worker_slot) = &worker_state.worker_slot {
            worker_slot.begin_request();
            worker_slot.describe_request(describe_http_job(&http_job));
            worker_slot.mark_executing();
        }
        let job_reply = run_http_job(http_job, &self.http_setting, &worker_state.base_setting);
        if let Some(worker_slot) = &worker_state.worker_slot {
            worker_slot.end_request(round_memory_peak(
                nphp_ext_api::nphp_runtime::allocation_counter::read_reported_peak_size()
                    .unwrap_or(0),
            ));
        }
        worker_state.finish_request();
        restore_start_locale();
        let _ = reply_sender.send(job_reply);
        if worker_state.is_retiring() {
            JobEnd::WorkerRetired
        } else {
            JobEnd::Done
        }
    }

    fn report_worker_event(&self, worker_event: &WorkerEvent) {
        if let WorkerEvent::Panicked {
            worker_number,
            panic_text,
        } = worker_event
        {
            write_server_log(
                &self.http_setting,
                &format!(
                    "worker {worker_number} panicked ({panic_text}); its state is discarded and a new worker started"
                ),
            );
        }
    }
}

/// What the status page shows of a request.
fn describe_http_job(http_job: &HttpJob) -> RequestDescription {
    let http_request = &*http_job.http_request;
    RequestDescription {
        request_method: http_request.request_method.clone(),
        request_uri: http_request.request_uri.clone(),
        query_string: http_job.query_string.clone(),
        auth_user: find_auth_user(http_request),
        script_filename: http_job.script_path.to_string_lossy().into_owned(),
        content_length: http_request.request_body.len() as u64,
    }
}

/// The user of `Authorization: Basic ...`, or nothing.
fn find_auth_user(http_request: &HttpRequest) -> String {
    http_request
        .find_header("authorization")
        .and_then(decode_basic_authorization)
        .map(|(user_name, _)| String::from_utf8_lossy(&user_name).into_owned())
        .unwrap_or_default()
}

/// Runs a request's script on a worker, the response streaming to the
/// client.
fn run_http_job(
    http_job: HttpJob,
    http_setting: &HttpSetting,
    base_setting: &VmSetting,
) -> JobReply {
    let HttpJob {
        write_stream,
        http_request,
        query_string,
        translated_path,
        script_path,
        client_address,
        is_router,
        reply_sender: _,
    } = http_job;
    let is_head_request = http_request.request_method == "HEAD";
    let error_stream = write_stream.clone_stream().ok();
    let sent_code = std::rc::Rc::new(std::cell::Cell::new(200));
    let sent_size = std::rc::Rc::new(std::cell::Cell::new(0u64));
    let http_sink = HttpSink {
        write_stream,
        http_flavor: http_setting.http_flavor,
        protocol_version: http_request.protocol_version,
        host_header: http_request.find_header("host").map(<[u8]>::to_vec),
        is_keep_alive_wanted: http_setting.http_flavor == HttpFlavor::ProductionServer
            && http_request.is_keep_alive_wanted(),
        is_head_request,
        body_framing: BodyFraming::Unsent,
        is_complete: false,
        is_released: false,
        is_logging_pid: http_setting.is_logging_pid,
        sent_code: sent_code.clone(),
        sent_size: sent_size.clone(),
    };
    let (response_channel, sapi_response) =
        ResponseChannel::create_channel(Box::new(http_sink), OUTPUT_BUFFER_SIZE);
    response_channel.set_headers_only(is_head_request);
    let mut vm_setting = base_setting.clone();
    {
        let mut response_state = sapi_response.borrow_mut();
        response_state.response_code = Some(200);
        if read_configured_flag(base_setting, "expose_php", true) {
            response_state
                .header_items
                .push(b"X-Powered-By: PHP/8.5.13".to_vec());
        }
    }
    vm_setting.sapi_request = build_sapi_request(
        http_setting,
        &RequestPart {
            http_request: &http_request,
            translated_path: &translated_path,
            query_string: &query_string,
            script_path: &script_path,
            client_address: &client_address,
        },
        base_setting,
    );
    vm_setting.sapi_response = sapi_response.clone();
    let mut response_writer = response_channel.create_writer();
    let run_result = run_script_file(&script_path, &vm_setting, &mut response_writer, !is_router);
    let are_headers_sent = sapi_response.borrow().are_headers_sent;
    let job_reply = match run_result {
        Ok(run_outcome) if is_router && run_outcome.returned_false && !are_headers_sent => {
            JobReply::Declined
        }
        Ok(_) => {
            response_channel.end_response();
            JobReply::Answered {
                is_reusable: response_channel.is_reusable(),
                response_code: sent_code.get(),
                body_size: sent_size.get(),
            }
        }
        Err(_) => {
            // The file went away between the check and the run.
            let response_bytes = build_error_page(
                http_setting,
                Some(&http_request),
                404,
                &http_request.request_uri,
                false,
            );
            if let Some(mut error_stream) = error_stream {
                let _ = error_stream.write_all(&response_bytes);
            }
            JobReply::Answered {
                is_reusable: false,
                response_code: 404,
                body_size: measure_page_body(&response_bytes),
            }
        }
    };
    drop(response_writer);
    drop(vm_setting);
    drop(sapi_response);
    drop(response_channel);
    job_reply
}

/// What a request's variables are made from.
struct RequestPart<'job> {
    http_request: &'job HttpRequest,
    translated_path: &'job TranslatedPath,
    query_string: &'job str,
    script_path: &'job Path,
    client_address: &'job str,
}

/// How a response's body is framed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BodyFraming {
    /// The head isn't sent yet.
    Unsent,
    /// `Content-Length`: the length is known.
    Length,
    /// `Transfer-Encoding: chunked`.
    Chunked,
    /// The body ends when the connection closes.
    Closing,
    /// No body (`HEAD`, 204, 304).
    Empty,
}

/// A response on an HTTP connection.
struct HttpSink {
    write_stream: ConnectionStream,
    http_flavor: HttpFlavor,
    protocol_version: (u32, u32),
    host_header: Option<Vec<u8>>,
    is_keep_alive_wanted: bool,
    is_head_request: bool,
    body_framing: BodyFraming,
    /// The whole body was sent with its end.
    is_complete: bool,
    /// `fastcgi_finish_request()` let the client go.
    is_released: bool,
    /// `php -S` with several workers puts the process id in its log.
    is_logging_pid: bool,
    /// The status code sent, for the log.
    sent_code: std::rc::Rc<std::cell::Cell<i64>>,
    /// The bytes of the body sent, for the access log.
    sent_size: std::rc::Rc<std::cell::Cell<u64>>,
}

impl HttpSink {
    fn format_builtin_head(&self, response_head: &ResponseHead) -> Vec<u8> {
        let response_code = response_head.response_code;
        // php-src's `sapi_cli_server_send_headers()`: a status line the
        // script set goes as it is.
        let mut head_bytes = match &response_head.status_line {
            Some(status_line) => {
                let mut head_bytes = status_line.clone();
                head_bytes.extend_from_slice(b"\r\n");
                head_bytes
            }
            None => format!(
                "HTTP/{}.{} {response_code} {}\r\n",
                self.protocol_version.0,
                self.protocol_version.1,
                find_status_text(response_code)
            )
            .into_bytes(),
        };
        let has_date = response_head
            .header_items
            .iter()
            .any(|header_line| is_header_named(header_line, b"date"));
        append_builtin_essentials(self.host_header.as_deref(), !has_date, &mut head_bytes);
        let mut has_content_type = false;
        for header_line in &response_head.header_items {
            if header_line.is_empty() {
                continue;
            }
            has_content_type |= is_header_named(header_line, b"content-type");
            head_bytes.extend_from_slice(header_line);
            head_bytes.extend_from_slice(b"\r\n");
        }
        if !has_content_type && response_code != 304 {
            head_bytes.extend_from_slice(b"Content-type: text/html; charset=UTF-8\r\n");
        }
        head_bytes.extend_from_slice(b"\r\n");
        head_bytes
    }

    /// `nphp serve`'s head: the framing follows what is known of the body.
    fn format_production_head(
        &mut self,
        response_head: &ResponseHead,
        body_size: usize,
        is_last: bool,
    ) -> Vec<u8> {
        let response_code = response_head.response_code;
        let mut head_bytes = format!(
            "HTTP/1.1 {response_code} {}\r\n",
            find_status_text(response_code)
        )
        .into_bytes();
        let mut has_date = false;
        let mut has_content_type = false;
        let mut has_length = false;
        let mut is_closing_asked = false;
        for header_line in &response_head.header_items {
            has_date |= is_header_named(header_line, b"date");
            has_content_type |= is_header_named(header_line, b"content-type");
            has_length |= is_header_named(header_line, b"content-length");
            if is_header_named(header_line, b"connection") {
                is_closing_asked |= find_header_value(header_line)
                    .to_ascii_lowercase()
                    .windows(5)
                    .any(|value_window| value_window == b"close");
            }
        }
        if !has_date {
            head_bytes
                .extend_from_slice(format!("Date: {} GMT\r\n", format_http_date()).as_bytes());
        }
        let has_no_body = self.is_head_request
            || response_code == 204
            || response_code == 304
            || (100..200).contains(&response_code);
        self.body_framing = if has_no_body {
            BodyFraming::Empty
        } else if has_length || is_last {
            BodyFraming::Length
        } else if self.protocol_version >= (1, 1) {
            BodyFraming::Chunked
        } else {
            BodyFraming::Closing
        };
        let is_keeping = self.is_keep_alive_wanted
            && !is_closing_asked
            && self.body_framing != BodyFraming::Closing;
        if !is_keeping {
            self.is_keep_alive_wanted = false;
            if !is_closing_asked {
                head_bytes.extend_from_slice(b"Connection: close\r\n");
            }
        } else if self.protocol_version < (1, 1) {
            head_bytes.extend_from_slice(b"Connection: keep-alive\r\n");
        }
        for header_line in &response_head.header_items {
            if header_line.is_empty()
                || is_header_named(header_line, b"transfer-encoding")
                || (!has_length && is_header_named(header_line, b"content-length"))
            {
                continue;
            }
            head_bytes.extend_from_slice(header_line);
            head_bytes.extend_from_slice(b"\r\n");
        }
        if !has_content_type && response_code != 304 && response_code != 204 {
            head_bytes.extend_from_slice(b"Content-Type: text/html; charset=UTF-8\r\n");
        }
        match self.body_framing {
            BodyFraming::Length if !has_length => {
                head_bytes.extend_from_slice(format!("Content-Length: {body_size}\r\n").as_bytes())
            }
            BodyFraming::Empty
                if self.is_head_request && is_last && !has_length && response_code != 304 =>
            {
                head_bytes.extend_from_slice(format!("Content-Length: {body_size}\r\n").as_bytes())
            }
            BodyFraming::Chunked => head_bytes.extend_from_slice(b"Transfer-Encoding: chunked\r\n"),
            _ => {}
        }
        head_bytes.extend_from_slice(b"\r\n");
        head_bytes
    }
}

impl ResponseSink for HttpSink {
    fn send_output(
        &mut self,
        response_head: Option<&ResponseHead>,
        body_bytes: &[u8],
        is_last: bool,
    ) -> bool {
        let mut output_bytes = Vec::new();
        if let Some(response_head) = response_head {
            self.sent_code.set(response_head.response_code);
            match self.http_flavor {
                HttpFlavor::BuiltinServer => {
                    self.body_framing = if self.is_head_request {
                        BodyFraming::Empty
                    } else {
                        BodyFraming::Closing
                    };
                    output_bytes = self.format_builtin_head(response_head);
                }
                HttpFlavor::ProductionServer => {
                    output_bytes =
                        self.format_production_head(response_head, body_bytes.len(), is_last);
                }
            }
        }
        match self.body_framing {
            BodyFraming::Chunked => {
                if !body_bytes.is_empty() {
                    output_bytes
                        .extend_from_slice(format!("{:x}\r\n", body_bytes.len()).as_bytes());
                    output_bytes.extend_from_slice(body_bytes);
                    output_bytes.extend_from_slice(b"\r\n");
                }
                if is_last {
                    output_bytes.extend_from_slice(b"0\r\n\r\n");
                }
            }
            BodyFraming::Empty | BodyFraming::Unsent => {}
            BodyFraming::Length | BodyFraming::Closing => {
                output_bytes.extend_from_slice(body_bytes)
            }
        }
        if !matches!(self.body_framing, BodyFraming::Empty | BodyFraming::Unsent) {
            self.sent_size
                .set(self.sent_size.get() + body_bytes.len() as u64);
        }
        if is_last {
            self.is_complete = true;
        }
        if output_bytes.is_empty() {
            return true;
        }
        self.write_stream.write_all(&output_bytes).is_ok() && self.write_stream.flush().is_ok()
    }

    /// php-src's `sapi_cli_server_log_message()`: `[time] message` in the
    /// server's log.
    fn send_log_message(&mut self, message_text: &str) {
        write_log_text(self.is_logging_pid, message_text);
    }

    fn release_client(&mut self) {
        self.is_released = true;
        if self.body_framing == BodyFraming::Closing || !self.is_keep_alive_wanted {
            self.write_stream.shut_write();
        }
    }

    fn is_reusable(&self) -> bool {
        self.is_keep_alive_wanted
            && self.is_complete
            && !self.is_released
            && self.body_framing != BodyFraming::Closing
    }
}

/// A request as read.
pub struct HttpRequest {
    pub request_method: String,
    pub request_uri: String,
    pub protocol_version: (u32, u32),
    /// The headers in order, names as sent.
    pub header_items: Vec<(String, Vec<u8>)>,
    pub request_body: Vec<u8>,
}

impl HttpRequest {
    fn find_header(&self, header_name: &str) -> Option<&[u8]> {
        self.header_items
            .iter()
            .find(|(item_name, _)| item_name.eq_ignore_ascii_case(header_name))
            .map(|(_, header_value)| header_value.as_slice())
    }

    /// HTTP/1.1 keeps a connection unless `Connection: close`; HTTP/1.0
    /// only with `Connection: keep-alive`.
    fn is_keep_alive_wanted(&self) -> bool {
        let connection_value = self
            .find_header("connection")
            .map(<[u8]>::to_ascii_lowercase)
            .unwrap_or_default();
        let has_token = |token_text: &[u8]| {
            connection_value
                .split(|value_byte| *value_byte == b',')
                .any(|value_part| value_part.trim_ascii() == token_text)
        };
        if self.protocol_version >= (1, 1) {
            !has_token(b"close")
        } else {
            has_token(b"keep-alive")
        }
    }
}

/// The limits on a request's size (`nphp serve`'s `--max-header-size`,
/// `--max-header-count` and `--max-body-size`): past them the request is
/// answered `431 Request Header Fields Too Large` or `413 Content Too
/// Large` and the connection closes.
#[derive(Debug, Clone, Copy)]
pub struct HttpRequestLimit {
    /// The largest head (request line and headers, with their line
    /// breaks).
    pub max_head_size: usize,
    /// The most header lines.
    pub max_header_count: usize,
    /// The largest body (chunked or not).
    pub max_body_size: usize,
}

impl Default for HttpRequestLimit {
    fn default() -> Self {
        Self {
            max_head_size: DEFAULT_MAX_HEAD_SIZE,
            max_header_count: DEFAULT_MAX_HEADER_COUNT,
            max_body_size: 8 * 1024 * 1024,
        }
    }
}

/// [`HttpRequestLimit::max_head_size`]'s default: 64 KiB.
pub const DEFAULT_MAX_HEAD_SIZE: usize = 64 * 1024;
/// [`HttpRequestLimit::max_header_count`]'s default: Apache's
/// `LimitRequestFields`.
pub const DEFAULT_MAX_HEADER_COUNT: usize = 100;

/// Reads a request: its head, then its body (`Content-Length`, or chunked
/// transfer encoding). `Ok(None)` when the client sent nothing (or went
/// away, or let the idle timeout pass), `Err(status)` for a request that
/// can't be answered (`408` when it was too slow). `send_continue` answers
/// `Expect: 100-continue` before the body is read.
pub fn read_http_request<ReaderType: BufRead + ReadPacing>(
    connection_reader: &mut ReaderType,
    http_flavor: HttpFlavor,
    request_limit: &HttpRequestLimit,
    send_continue: &mut dyn FnMut(),
) -> Result<Option<HttpRequest>, i64> {
    // The request's first byte (a kept-alive connection waits for it):
    // from then on, its head has the head timeout to arrive.
    match connection_reader.fill_buf() {
        Ok(buffered_bytes) if !buffered_bytes.is_empty() => {}
        _ => return Ok(None),
    }
    connection_reader.begin_head_phase();
    let max_head_size = request_limit.max_head_size;
    let mut head_size = 0usize;
    let mut request_line = Vec::new();
    // Empty lines before a request are allowed (RFC 9112), within the
    // head's size.
    loop {
        request_line.clear();
        match connection_reader
            .by_ref()
            .take((max_head_size - head_size.min(max_head_size)) as u64 + 1)
            .read_until(b'\n', &mut request_line)
        {
            Ok(0) => return Ok(None),
            Err(read_error) if map_read_error(&read_error) == 408 => return Err(408),
            Err(_) => return Ok(None),
            Ok(line_size) => head_size += line_size,
        }
        if head_size > max_head_size {
            return Err(431);
        }
        if !request_line.ends_with(b"\n") {
            return Err(400);
        }
        if request_line != b"\r\n" && request_line != b"\n" {
            break;
        }
    }
    let request_line = String::from_utf8_lossy(&request_line)
        .trim_end_matches(['\r', '\n'])
        .to_string();
    let mut line_parts = request_line.split(' ');
    let request_method = line_parts.next().unwrap_or_default().to_string();
    let mut request_uri = line_parts.next().ok_or(400)?.to_string();
    let protocol_text = line_parts.next().unwrap_or("HTTP/1.0");
    let protocol_version = protocol_text
        .strip_prefix("HTTP/")
        .and_then(|version_text| version_text.split_once('.'))
        .and_then(|(major_text, minor_text)| {
            Some((
                parse_decimal_digits(major_text)? as u32,
                parse_decimal_digits(minor_text)? as u32,
            ))
        })
        .ok_or(400)?;
    let is_production = http_flavor == HttpFlavor::ProductionServer;
    // The absolute form (`GET http://host/path`), which proxies send.
    if is_production
        && let Some(after_scheme) = request_uri
            .strip_prefix("http://")
            .or_else(|| request_uri.strip_prefix("https://"))
    {
        request_uri = match after_scheme.find('/') {
            Some(slash_index) => after_scheme[slash_index..].to_string(),
            None => "/".to_string(),
        };
    }
    if request_method.is_empty() || !request_uri.starts_with('/') && request_uri != "*" {
        return Err(400);
    }
    if is_production && !request_method.bytes().all(is_token_byte) {
        return Err(400);
    }
    let mut header_items: Vec<(String, Vec<u8>)> = Vec::new();
    loop {
        let mut header_line = Vec::new();
        match connection_reader
            .by_ref()
            .take((max_head_size - head_size.min(max_head_size)) as u64 + 1)
            .read_until(b'\n', &mut header_line)
        {
            // The end of the stream ends the head (`nphp request` reads
            // one from standard input).
            Ok(0) => break,
            Ok(line_size) => head_size += line_size,
            Err(read_error) => return Err(map_read_error(&read_error)),
        }
        if head_size > max_head_size {
            return Err(431);
        }
        let header_line = header_line
            .strip_suffix(b"\n")
            .map(|line_bytes| line_bytes.strip_suffix(b"\r").unwrap_or(line_bytes))
            .unwrap_or(&header_line);
        if header_line.is_empty() {
            break;
        }
        if header_items.len() >= request_limit.max_header_count {
            return Err(431);
        }
        let Some(colon_index) = header_line.iter().position(|line_byte| *line_byte == b':') else {
            return Err(400);
        };
        // A name that isn't a token (`Transfer-Encoding : chunked`, a
        // folded line) is refused, as RFC 9112 asks: proxies in front may
        // read it differently (request smuggling).
        let name_bytes = &header_line[..colon_index];
        if is_production
            && (name_bytes.is_empty() || !name_bytes.iter().copied().all(is_token_byte))
        {
            return Err(400);
        }
        let header_name = String::from_utf8_lossy(name_bytes).into_owned();
        let header_value = header_line[colon_index + 1..].trim_ascii().to_vec();
        header_items.push((header_name, header_value));
    }
    let mut transfer_coding_items = Vec::new();
    let mut length_items = Vec::new();
    for (header_name, header_value) in &header_items {
        if header_name.eq_ignore_ascii_case("transfer-encoding") {
            transfer_coding_items.extend(
                header_value
                    .split(|value_byte| *value_byte == b',')
                    .map(|coding_bytes| coding_bytes.trim_ascii().to_ascii_lowercase())
                    .filter(|coding_bytes| !coding_bytes.is_empty()),
            );
        } else if header_name.eq_ignore_ascii_case("content-length") {
            length_items.push(header_value.clone());
        }
    }
    // Transfer-Encoding: its last coding must be chunked (else the body's
    // end can't be found: 400, RFC 9112 section 6.3), and it wins over a
    // Content-Length.
    let is_chunked = match transfer_coding_items.last() {
        None => false,
        Some(last_coding) if last_coding.as_slice() == b"chunked" => true,
        Some(_) => return Err(400),
    };
    // Content-Length: digits only, and several must agree.
    let mut content_length = None;
    for length_value in &length_items {
        let length_text = std::str::from_utf8(length_value).map_err(|_| 400)?;
        let parsed_length = parse_decimal_digits(length_text).ok_or(400)?;
        if content_length.is_some_and(|known_length| known_length != parsed_length) {
            return Err(400);
        }
        content_length = Some(parsed_length);
    }
    let content_length = if is_chunked {
        0
    } else {
        content_length.unwrap_or(0)
    };
    if content_length > request_limit.max_body_size as u64 {
        return Err(413);
    }
    let has_body = is_chunked || content_length > 0;
    let find_value = |header_name: &str| {
        header_items
            .iter()
            .find(|(item_name, _)| item_name.eq_ignore_ascii_case(header_name))
            .map(|(_, header_value)| header_value.clone())
    };
    if has_body
        && is_production
        && protocol_version >= (1, 1)
        && find_value("expect")
            .is_some_and(|expect_value| expect_value.eq_ignore_ascii_case(b"100-continue"))
    {
        send_continue();
    }
    connection_reader.begin_body_phase();
    let mut request_body = Vec::new();
    if is_chunked {
        read_chunked_body(
            connection_reader,
            &mut request_body,
            request_limit.max_body_size,
        )?;
    } else if content_length > 0 {
        // Read as it arrives: memory follows what the client sent, not
        // what it announced.
        let read_size = connection_reader
            .by_ref()
            .take(content_length)
            .read_to_end(&mut request_body)
            .map_err(|read_error| map_read_error(&read_error))?;
        if (read_size as u64) < content_length {
            return Err(400);
        }
    }
    Ok(Some(HttpRequest {
        request_method,
        request_uri,
        protocol_version,
        header_items,
        request_body,
    }))
}

/// RFC 9110's `tchar`: the bytes of a token (a method, a header's name).
fn is_token_byte(token_byte: u8) -> bool {
    token_byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&token_byte)
}

/// A number of decimal digits only (no sign, no space), as HTTP writes
/// lengths and versions; `None` when it isn't one or doesn't fit.
fn parse_decimal_digits(digit_text: &str) -> Option<u64> {
    if digit_text.is_empty()
        || !digit_text
            .bytes()
            .all(|digit_byte| digit_byte.is_ascii_digit())
    {
        return None;
    }
    digit_text.parse::<u64>().ok()
}

/// A chunked body (`size\r\ndata\r\n`... `0\r\n`, trailers, `\r\n`). The
/// chunk-size lines and the trailers count against the limit too, so a
/// client can't send an endless stream of tiny chunks or trailers.
fn read_chunked_body<ReaderType: BufRead>(
    connection_reader: &mut ReaderType,
    request_body: &mut Vec<u8>,
    max_body_size: usize,
) -> Result<(), i64> {
    let overhead_limit = max_body_size.saturating_add(DEFAULT_MAX_HEAD_SIZE);
    let mut overhead_size = 0usize;
    loop {
        let mut size_line = Vec::new();
        match connection_reader
            .by_ref()
            .take(1024)
            .read_until(b'\n', &mut size_line)
        {
            Ok(0) => return Err(400),
            Err(read_error) => return Err(map_read_error(&read_error)),
            Ok(line_size) => overhead_size = overhead_size.saturating_add(line_size),
        }
        if !size_line.ends_with(b"\n") {
            return Err(400);
        }
        if overhead_size > overhead_limit {
            return Err(413);
        }
        let size_text = String::from_utf8_lossy(&size_line);
        let size_text = size_text.split(';').next().unwrap_or_default().trim();
        if size_text.is_empty()
            || size_text.len() > 16
            || !size_text
                .bytes()
                .all(|size_byte| size_byte.is_ascii_hexdigit())
        {
            return Err(400);
        }
        let chunk_size = u64::from_str_radix(size_text, 16).map_err(|_| 400)?;
        if chunk_size == 0 {
            // Trailers, up to the empty line.
            loop {
                let mut trailer_line = Vec::new();
                match connection_reader
                    .by_ref()
                    .take(DEFAULT_MAX_HEAD_SIZE as u64)
                    .read_until(b'\n', &mut trailer_line)
                {
                    Ok(0) => return Err(400),
                    Err(read_error) => return Err(map_read_error(&read_error)),
                    Ok(line_size) => overhead_size = overhead_size.saturating_add(line_size),
                }
                if overhead_size > overhead_limit {
                    return Err(413);
                }
                if !trailer_line.ends_with(b"\n") {
                    return Err(400);
                }
                if trailer_line.trim_ascii().is_empty() {
                    return Ok(());
                }
            }
        }
        if (request_body.len() as u64).saturating_add(chunk_size) > max_body_size as u64 {
            return Err(413);
        }
        let read_size = connection_reader
            .by_ref()
            .take(chunk_size)
            .read_to_end(request_body)
            .map_err(|read_error| map_read_error(&read_error))?;
        if (read_size as u64) < chunk_size {
            return Err(400);
        }
        let mut line_end = [0u8; 2];
        connection_reader
            .read_exact(&mut line_end)
            .map_err(|read_error| map_read_error(&read_error))?;
        if &line_end != b"\r\n" {
            return Err(400);
        }
    }
}

/// php-src's `normalize_vpath()`: the decoded path without `.`, `..` and
/// repeated slashes.
fn normalize_virtual_path(path_text: &str) -> String {
    let decoded_bytes = crate::cgi_gateway::decode_raw_url(path_text.as_bytes());
    let decoded_text = String::from_utf8_lossy(&decoded_bytes).into_owned();
    let mut segment_items: Vec<&str> = Vec::new();
    for path_segment in decoded_text.split('/') {
        match path_segment {
            "" | "." => {}
            ".." => {
                segment_items.pop();
            }
            _ => segment_items.push(path_segment),
        }
    }
    let mut normalized_path = String::from("/");
    normalized_path.push_str(&segment_items.join("/"));
    if decoded_text.ends_with('/') && !segment_items.is_empty() {
        normalized_path.push('/');
    }
    normalized_path
}

/// Where a request's path leads (php-src's
/// `php_cli_server_request_translate_vpath()`): the file (a folder's
/// `index.php` or `index.html`), the script's virtual path and the
/// path info after it. A path that doesn't exist goes up, folder by
/// folder, to the first index file (so a front controller at the root
/// answers every request).
pub struct TranslatedPath {
    file_path: Option<PathBuf>,
    virtual_path: String,
    path_info: Option<String>,
}

fn translate_virtual_path(document_root: &Path, virtual_path: &str) -> TranslatedPath {
    let mut current_path = virtual_path.trim_end_matches('/').to_string();
    let mut path_info = String::new();
    loop {
        let candidate_path = document_root.join(current_path.trim_start_matches('/'));
        if let Ok(candidate_metadata) = std::fs::metadata(&candidate_path) {
            if candidate_metadata.is_dir() {
                for index_name in ["index.php", "index.html"] {
                    let index_path = candidate_path.join(index_name);
                    if index_path.is_file() {
                        let mut index_virtual = current_path.clone();
                        index_virtual.push('/');
                        index_virtual.push_str(index_name);
                        return TranslatedPath {
                            file_path: Some(index_path),
                            virtual_path: index_virtual,
                            path_info: (!path_info.is_empty()).then_some(path_info),
                        };
                    }
                }
                return TranslatedPath {
                    file_path: None,
                    virtual_path: virtual_path.to_string(),
                    path_info: None,
                };
            }
            return TranslatedPath {
                file_path: Some(candidate_path),
                virtual_path: if current_path.is_empty() {
                    "/".to_string()
                } else {
                    current_path
                },
                path_info: (!path_info.is_empty()).then_some(path_info),
            };
        }
        match current_path.rfind('/') {
            Some(slash_index) if !current_path.is_empty() => {
                path_info = format!("{}{path_info}", &current_path[slash_index..]);
                current_path.truncate(slash_index);
            }
            _ => {
                return TranslatedPath {
                    file_path: None,
                    virtual_path: virtual_path.to_string(),
                    path_info: None,
                };
            }
        }
    }
}

/// The request's variables, as php-src's
/// `sapi_cli_server_register_variables()` makes them.
fn build_sapi_request(
    http_setting: &HttpSetting,
    request_part: &RequestPart,
    base_setting: &VmSetting,
) -> SapiRequest {
    let http_request = request_part.http_request;
    let translated_path = request_part.translated_path;
    let mut server_items: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    let mut add_item = |item_name: &str, item_value: &[u8]| {
        server_items.push((item_name.as_bytes().to_vec(), item_value.to_vec()));
    };
    add_item(
        "DOCUMENT_ROOT",
        http_setting.document_root.display().to_string().as_bytes(),
    );
    let (remote_address, remote_port) = match request_part.client_address.rsplit_once(':') {
        Some((remote_address, remote_port)) => (
            remote_address.trim_start_matches('[').trim_end_matches(']'),
            remote_port,
        ),
        None => (request_part.client_address, ""),
    };
    add_item("REMOTE_ADDR", remote_address.as_bytes());
    add_item("REMOTE_PORT", remote_port.as_bytes());
    match http_setting.http_flavor {
        HttpFlavor::BuiltinServer => {
            add_item("SERVER_SOFTWARE", b"PHP/8.5.13 (Development Server)")
        }
        HttpFlavor::ProductionServer => add_item(
            "SERVER_SOFTWARE",
            format!("nphp/{}", env!("CARGO_PKG_VERSION")).as_bytes(),
        ),
    }
    add_item(
        "SERVER_PROTOCOL",
        format!(
            "HTTP/{}.{}",
            http_request.protocol_version.0, http_request.protocol_version.1
        )
        .as_bytes(),
    );
    add_item("SERVER_NAME", http_setting.server_name.as_bytes());
    add_item(
        "SERVER_PORT",
        http_setting.port_number.to_string().as_bytes(),
    );
    add_item("REQUEST_URI", http_request.request_uri.as_bytes());
    add_item("REQUEST_METHOD", http_request.request_method.as_bytes());
    let script_name = translated_path.virtual_path.clone();
    add_item("SCRIPT_NAME", script_name.as_bytes());
    let script_filename = translated_path
        .file_path
        .as_ref()
        .map(|file_path| file_path.display().to_string())
        .unwrap_or_else(|| request_part.script_path.display().to_string());
    add_item("SCRIPT_FILENAME", script_filename.as_bytes());
    if let Some(path_info) = &translated_path.path_info {
        add_item("PATH_INFO", path_info.as_bytes());
        add_item("PHP_SELF", format!("{script_name}{path_info}").as_bytes());
    } else {
        add_item("PHP_SELF", script_name.as_bytes());
    }
    if !request_part.query_string.is_empty() || http_request.request_uri.contains('?') {
        add_item("QUERY_STRING", request_part.query_string.as_bytes());
    }
    for (header_name, header_value) in &http_request.header_items {
        let variable_name = match header_name.to_ascii_lowercase().as_str() {
            "content-type" => "CONTENT_TYPE".to_string(),
            "content-length" => "CONTENT_LENGTH".to_string(),
            _ => format!(
                "HTTP_{}",
                header_name.to_ascii_uppercase().replace('-', "_")
            ),
        };
        add_item(&variable_name, header_value);
    }
    SapiRequest {
        sapi_name: base_setting.sapi_request.sapi_name.clone(),
        argv_items: Vec::new(),
        server_variable_items: server_items,
        query_string: request_part.query_string.as_bytes().to_vec(),
        cookie_header: http_request
            .find_header("cookie")
            .unwrap_or_default()
            .to_vec(),
        content_type: http_request
            .find_header("content-type")
            .unwrap_or_default()
            .to_vec(),
        request_method: http_request.request_method.as_bytes().to_vec(),
        request_body: http_request.request_body.clone(),
        upload_dir: None,
        request_header_items: http_request
            .header_items
            .iter()
            .map(|(header_name, header_value)| {
                (header_name.as_bytes().to_vec(), header_value.clone())
            })
            .collect(),
        ..SapiRequest::default()
    }
}

/// `Host`, `Date` and `Connection` (php-src's `append_essential_headers()`).
fn append_builtin_essentials(host_header: Option<&[u8]>, has_date: bool, head_bytes: &mut Vec<u8>) {
    if let Some(host_value) = host_header {
        head_bytes.extend_from_slice(b"Host: ");
        head_bytes.extend_from_slice(host_value);
        head_bytes.extend_from_slice(b"\r\n");
    }
    if has_date {
        head_bytes.extend_from_slice(format!("Date: {} GMT\r\n", format_http_date()).as_bytes());
    }
    head_bytes.extend_from_slice(b"Connection: close\r\n");
}

/// Sends a file of the document root as it is. Returns whether the
/// connection can carry another request.
fn send_static_file(
    http_setting: &HttpSetting,
    http_request: &HttpRequest,
    translated_path: &TranslatedPath,
    file_extension: &str,
    client_address: &str,
    write_stream: &ConnectionStream,
) -> bool {
    let mut write_stream = write_stream;
    let is_production = http_setting.http_flavor == HttpFlavor::ProductionServer;
    let is_keeping = is_production && http_request.is_keep_alive_wanted();
    let send_error = |status_code: i64, message_text: Option<&str>| {
        let response_bytes = build_error_page(
            http_setting,
            Some(http_request),
            status_code,
            &http_request.request_uri,
            is_keeping,
        );
        log_response(
            http_setting,
            client_address,
            status_code,
            http_request,
            message_text,
            measure_page_body(&response_bytes),
        );
        let mut write_stream = write_stream;
        write_stream.write_all(&response_bytes).is_ok() && is_keeping
    };
    let method_text = http_request.request_method.as_str();
    if is_production {
        if !matches!(method_text, "GET" | "HEAD") {
            return send_error(405, Some("Success"));
        }
        // Hidden files (`.env`, `.git/`, `.htaccess`) are never sent;
        // `.well-known/` is.
        if http_request
            .request_uri
            .split(['?', '#'])
            .next()
            .unwrap_or_default()
            .split('/')
            .map(|path_segment| crate::cgi_gateway::decode_raw_url(path_segment.as_bytes()))
            .any(|path_segment| path_segment.starts_with(b".") && path_segment != b".well-known")
        {
            return send_error(403, None);
        }
    } else if matches!(method_text, "DELETE" | "PUT" | "PATCH") {
        return send_error(405, Some("Success"));
    }
    let opened_file = translated_path
        .file_path
        .as_ref()
        .and_then(|file_path| std::fs::File::open(file_path).ok())
        .and_then(|file_handle| {
            let file_metadata = file_handle.metadata().ok()?;
            file_metadata
                .is_file()
                .then_some((file_handle, file_metadata))
        });
    let Some((mut file_handle, file_metadata)) = opened_file else {
        return send_error(404, Some("No such file or directory"));
    };
    let file_size = file_metadata.len();
    let mime_type = find_mime_type(&file_extension.to_ascii_lowercase());
    let mut head_bytes = Vec::new();
    let mut status_code = 200;
    let mut body_range = (0, file_size);
    if is_production {
        let modified_time = file_metadata
            .modified()
            .ok()
            .and_then(|modified_time| modified_time.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |elapsed_time| elapsed_time.as_secs());
        // nginx's ETag: the modification time and size in hex.
        let entity_tag = format!("\"{modified_time:x}-{file_size:x}\"");
        let last_modified = format_http_date_at(modified_time as i64);
        let is_not_modified = match http_request.find_header("if-none-match") {
            Some(match_value) => String::from_utf8_lossy(match_value)
                .split(',')
                .any(|tag_text| {
                    let tag_text = tag_text.trim();
                    tag_text == "*" || tag_text.trim_start_matches("W/") == entity_tag
                }),
            None => http_request
                .find_header("if-modified-since")
                .and_then(parse_http_date)
                .is_some_and(|since_time| modified_time as i64 <= since_time),
        };
        if is_not_modified {
            status_code = 304;
        } else if let Some(range_value) = http_request.find_header("range") {
            let is_range_current = http_request.find_header("if-range").is_none_or(|if_range| {
                String::from_utf8_lossy(if_range).trim() == entity_tag
                    || String::from_utf8_lossy(if_range).trim() == format!("{last_modified} GMT")
            });
            if is_range_current {
                match parse_byte_range(range_value, file_size) {
                    Some(Some((range_start, range_end))) => {
                        status_code = 206;
                        body_range = (range_start, range_end + 1);
                    }
                    Some(None) => status_code = 416,
                    None => {}
                }
            }
        }
        head_bytes.extend_from_slice(
            format!(
                "HTTP/1.1 {status_code} {}\r\nDate: {} GMT\r\n",
                find_status_text(status_code),
                format_http_date()
            )
            .as_bytes(),
        );
        if !is_keeping {
            head_bytes.extend_from_slice(b"Connection: close\r\n");
        } else if http_request.protocol_version < (1, 1) {
            head_bytes.extend_from_slice(b"Connection: keep-alive\r\n");
        }
        if status_code != 416 {
            if let Some(mime_type) = mime_type {
                head_bytes.extend_from_slice(b"Content-Type: ");
                head_bytes.extend_from_slice(mime_type.as_bytes());
                if mime_type.starts_with("text/") {
                    head_bytes.extend_from_slice(b"; charset=UTF-8");
                }
                head_bytes.extend_from_slice(b"\r\n");
            }
            head_bytes.extend_from_slice(
                format!("Last-Modified: {last_modified} GMT\r\nETag: {entity_tag}\r\n").as_bytes(),
            );
        }
        head_bytes.extend_from_slice(b"Accept-Ranges: bytes\r\n");
        match status_code {
            304 => {}
            416 => head_bytes.extend_from_slice(
                format!("Content-Range: bytes */{file_size}\r\nContent-Length: 0\r\n").as_bytes(),
            ),
            206 => head_bytes.extend_from_slice(
                format!(
                    "Content-Range: bytes {}-{}/{file_size}\r\nContent-Length: {}\r\n",
                    body_range.0,
                    body_range.1 - 1,
                    body_range.1 - body_range.0
                )
                .as_bytes(),
            ),
            _ => {
                head_bytes.extend_from_slice(format!("Content-Length: {file_size}\r\n").as_bytes())
            }
        }
        head_bytes.extend_from_slice(b"\r\n");
    } else {
        head_bytes.extend_from_slice(
            format!(
                "HTTP/{}.{} 200 OK\r\n",
                http_request.protocol_version.0, http_request.protocol_version.1
            )
            .as_bytes(),
        );
        append_builtin_essentials(http_request.find_header("host"), true, &mut head_bytes);
        if let Some(mime_type) = mime_type {
            head_bytes.extend_from_slice(b"Content-Type: ");
            head_bytes.extend_from_slice(mime_type.as_bytes());
            if mime_type.starts_with("text/") {
                head_bytes.extend_from_slice(b"; charset=UTF-8");
            }
            head_bytes.extend_from_slice(b"\r\n");
        }
        head_bytes.extend_from_slice(format!("Content-Length: {file_size}\r\n\r\n").as_bytes());
    }
    if write_stream.write_all(&head_bytes).is_err() {
        return false;
    }
    let has_body = method_text != "HEAD" && matches!(status_code, 200 | 206);
    if has_body {
        use std::io::Seek;
        if body_range.0 > 0
            && file_handle
                .seek(std::io::SeekFrom::Start(body_range.0))
                .is_err()
        {
            return false;
        }
        let mut body_reader = file_handle.take(body_range.1 - body_range.0);
        if std::io::copy(&mut body_reader, &mut write_stream).is_err() {
            return false;
        }
    }
    let _ = write_stream.flush();
    log_response(
        http_setting,
        client_address,
        status_code,
        http_request,
        None,
        if has_body {
            body_range.1 - body_range.0
        } else {
            0
        },
    );
    is_keeping
}

/// `301 Moved Permanently` to `location_text` (`nphp serve`). Returns
/// whether the connection can carry another request.
fn send_redirect(
    http_setting: &HttpSetting,
    http_request: &HttpRequest,
    location_text: &str,
    client_address: &str,
    write_stream: &ConnectionStream,
) -> bool {
    let is_keeping = http_request.is_keep_alive_wanted();
    let mut response_bytes = format!(
        "HTTP/1.1 301 Moved Permanently\r\nDate: {} GMT\r\nLocation: {location_text}\r\nContent-Length: 0\r\n",
        format_http_date()
    )
    .into_bytes();
    if !is_keeping {
        response_bytes.extend_from_slice(b"Connection: close\r\n");
    }
    response_bytes.extend_from_slice(b"\r\n");
    log_response(http_setting, client_address, 301, http_request, None, 0);
    let mut write_stream = write_stream;
    write_stream.write_all(&response_bytes).is_ok() && is_keeping
}

/// `Range: bytes=a-b` (one range): `Some(Some((first, last)))`, or
/// `Some(None)` when it can't be satisfied; `None` for a header that isn't
/// one range of bytes (the whole file is sent).
fn parse_byte_range(range_value: &[u8], file_size: u64) -> Option<Option<(u64, u64)>> {
    let range_text = std::str::from_utf8(range_value).ok()?.trim();
    let range_spec = range_text.strip_prefix("bytes=")?.trim();
    if range_spec.contains(',') {
        return None;
    }
    let (start_text, end_text) = range_spec.split_once('-')?;
    let (start_text, end_text) = (start_text.trim(), end_text.trim());
    if start_text.is_empty() {
        // The last N bytes.
        let suffix_size = end_text.parse::<u64>().ok()?;
        if suffix_size == 0 || file_size == 0 {
            return Some(None);
        }
        return Some(Some((file_size.saturating_sub(suffix_size), file_size - 1)));
    }
    let range_start = start_text.parse::<u64>().ok()?;
    let range_end = if end_text.is_empty() {
        file_size.saturating_sub(1)
    } else {
        end_text
            .parse::<u64>()
            .ok()?
            .min(file_size.saturating_sub(1))
    };
    if range_start >= file_size || range_end < range_start {
        return Some(None);
    }
    Some(Some((range_start, range_end)))
}

/// php-src's error pages (`php_cli_server_send_error_page()`).
fn build_error_page(
    http_setting: &HttpSetting,
    http_request: Option<&HttpRequest>,
    status_code: i64,
    request_uri: &str,
    is_keeping: bool,
) -> Vec<u8> {
    let status_text = find_status_text(status_code);
    let content_text = match status_code {
        400 => format!(
            "<h1>{status_text}</h1><p>Your browser sent a request that this server could not understand.</p>"
        ),
        403 => format!(
            "<h1>{status_text}</h1><p>You don't have permission to access this resource.</p>"
        ),
        404 => format!(
            "<h1>{status_text}</h1><p>The requested resource <code class=\"url\">{}</code> was not found on this server.</p>",
            escape_html_text(request_uri)
        ),
        405 => format!("<h1>{status_text}</h1><p>Requested method not allowed.</p>"),
        501 => format!("<h1>{status_text}</h1><p>Request method not supported.</p>"),
        _ => format!("<h1>{status_text}</h1><p>The server is temporarily unavailable.</p>"),
    };
    let is_head = http_request.is_some_and(|http_request| http_request.request_method == "HEAD");
    let body_text = format!(
        "<!doctype html><html><head><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{status_code} {status_text}</title>{ERROR_PAGE_STYLE}</head><body>{content_text}</body></html>"
    );
    let mut response_bytes;
    if http_setting.http_flavor == HttpFlavor::ProductionServer {
        response_bytes = format!(
            "HTTP/1.1 {status_code} {status_text}\r\nDate: {} GMT\r\n",
            format_http_date()
        )
        .into_bytes();
        if !is_keeping {
            response_bytes.extend_from_slice(b"Connection: close\r\n");
        }
    } else {
        let protocol_version =
            http_request.map_or((1, 1), |http_request| http_request.protocol_version);
        response_bytes = format!(
            "HTTP/{}.{} {status_code} {status_text}\r\n",
            protocol_version.0, protocol_version.1
        )
        .into_bytes();
        match http_request {
            Some(http_request) => append_builtin_essentials(
                http_request.find_header("host"),
                true,
                &mut response_bytes,
            ),
            None => response_bytes.extend_from_slice(b"Connection: close\r\n"),
        }
        response_bytes.extend_from_slice(b"X-Powered-By: PHP/8.5.13\r\n");
    }
    response_bytes.extend_from_slice(b"Content-Type: text/html; charset=UTF-8\r\n");
    // The builtin server's HEAD answer has no body and says so.
    let body_size = if is_head && http_setting.http_flavor == HttpFlavor::BuiltinServer {
        0
    } else {
        body_text.len()
    };
    response_bytes.extend_from_slice(format!("Content-Length: {body_size}\r\n").as_bytes());
    if status_code == 405 {
        response_bytes.extend_from_slice(
            if http_setting.http_flavor == HttpFlavor::BuiltinServer {
                b"Allow: GET, HEAD, POST\r\n"
            } else {
                b"Allow: GET, HEAD\r\n"
            },
        );
    }
    response_bytes.extend_from_slice(b"\r\n");
    if !is_head {
        response_bytes.extend_from_slice(body_text.as_bytes());
    }
    response_bytes
}

const ERROR_PAGE_STYLE: &str = "<style>\nbody { background-color: #fcfcfc; color: #333333; margin: 0; padding:0; }\nh1 { font-size: 1.5em; font-weight: normal; background-color: #9999cc; min-height:2em; line-height:2em; border-bottom: 1px inset black; margin: 0; }\nh1, p { padding-left: 10px; }\ncode.url { background-color: #eeeeee; font-family:monospace; padding:0 2px;}\n</style>\n";

/// `htmlspecialchars()` with `ENT_QUOTES`, not encoding entities again.
fn escape_html_text(raw_text: &str) -> String {
    let mut escaped_text = String::with_capacity(raw_text.len());
    for (char_index, raw_char) in raw_text.char_indices() {
        match raw_char {
            '&' => {
                let rest_text = &raw_text[char_index + 1..];
                let is_entity = rest_text.find(';').is_some_and(|semicolon_index| {
                    semicolon_index > 0
                        && rest_text[..semicolon_index]
                            .trim_start_matches('#')
                            .chars()
                            .all(|entity_char| entity_char.is_ascii_alphanumeric())
                });
                escaped_text.push_str(if is_entity { "&" } else { "&amp;" });
            }
            '<' => escaped_text.push_str("&lt;"),
            '>' => escaped_text.push_str("&gt;"),
            '"' => escaped_text.push_str("&quot;"),
            '\'' => escaped_text.push_str("&#039;"),
            _ => escaped_text.push(raw_char),
        }
    }
    escaped_text
}

/// `addr:port [status]: METHOD /uri` (and ` - message`).
fn log_response(
    http_setting: &HttpSetting,
    client_address: &str,
    status_code: i64,
    http_request: &HttpRequest,
    message_text: Option<&str>,
    body_size: u64,
) {
    if let Some(access_log) = &http_setting.access_log {
        let request_line = format!(
            "{} {} HTTP/{}.{}",
            http_request.request_method,
            http_request.request_uri,
            http_request.protocol_version.0,
            http_request.protocol_version.1
        );
        let auth_user = find_auth_user(http_request);
        access_log.log_file.write_line(&format_http_access_line(
            access_log.log_format,
            &HttpAccessRecord {
                client_address: strip_client_port(client_address),
                auth_user: &auth_user,
                request_line: &request_line,
                status_code,
                body_size,
                referer: http_request.find_header("referer"),
                user_agent: http_request.find_header("user-agent"),
            },
        ));
    }
    if !http_setting.is_logging_requests {
        return;
    }
    let mut log_text = format!(
        "{client_address} [{status_code}]: {} {}",
        http_request.request_method, http_request.request_uri
    );
    if let Some(message_text) = message_text {
        log_text.push_str(" - ");
        log_text.push_str(message_text);
    }
    write_server_log(http_setting, &log_text);
}

/// `127.0.0.1` of `127.0.0.1:50000`, `::1` of `[::1]:50000`.
fn strip_client_port(client_address: &str) -> &str {
    if let Some(bracket_rest) = client_address.strip_prefix('[') {
        return bracket_rest.split(']').next().unwrap_or(bracket_rest);
    }
    match client_address.rsplit_once(':') {
        Some((host_part, _)) if !host_part.contains(':') => host_part,
        _ => client_address,
    }
}

/// A line of the server's log on standard error: `[Thu Dec  3 12:00:00
/// 2026] message` (with several `php -S` workers, the process id first).
pub fn write_server_log(http_setting: &HttpSetting, message_text: &str) {
    write_log_text(http_setting.is_logging_pid, message_text);
}

fn write_log_text(is_logging_pid: bool, message_text: &str) {
    let log_line = if is_logging_pid {
        format!(
            "[{}] [{}] {message_text}\n",
            std::process::id(),
            format_log_time()
        )
    } else {
        format!("[{}] {message_text}\n", format_log_time())
    };
    let _ = std::io::stderr().write_all(log_line.as_bytes());
}

/// The local time as C's `asctime()` writes it.
fn format_log_time() -> String {
    let now_seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed_time| elapsed_time.as_secs() as libc::time_t)
        .unwrap_or(0);
    // SAFETY: localtime_r fills the zeroed struct; asctime_r writes at most
    // 26 bytes into the buffer.
    unsafe {
        let mut local_time: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now_seconds, &mut local_time).is_null() {
            return "unknown time, can't be fetched".to_string();
        }
        let mut time_buffer = [0 as libc::c_char; 52];
        if libc::asctime_r(&local_time, time_buffer.as_mut_ptr()).is_null() {
            return "unknown time, can't be fetched".to_string();
        }
        std::ffi::CStr::from_ptr(time_buffer.as_ptr())
            .to_string_lossy()
            .trim_end_matches('\n')
            .to_string()
    }
}

const DAY_NAME_ITEMS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTH_NAME_ITEMS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// `Thu, 03 Dec 2026 12:00:00` (GMT), now.
fn format_http_date() -> String {
    let now_seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed_time| elapsed_time.as_secs() as i64);
    format_http_date_at(now_seconds)
}

/// `Thu, 03 Dec 2026 12:00:00` (GMT) for a Unix time.
fn format_http_date_at(unix_seconds: i64) -> String {
    let unix_time = unix_seconds as libc::time_t;
    // SAFETY: gmtime_r fills the zeroed struct.
    let gmt_time = unsafe {
        let mut gmt_time: libc::tm = std::mem::zeroed();
        libc::gmtime_r(&unix_time, &mut gmt_time);
        gmt_time
    };
    format!(
        "{}, {:02} {} {} {:02}:{:02}:{:02}",
        DAY_NAME_ITEMS[gmt_time.tm_wday.clamp(0, 6) as usize],
        gmt_time.tm_mday,
        MONTH_NAME_ITEMS[gmt_time.tm_mon.clamp(0, 11) as usize],
        gmt_time.tm_year + 1900,
        gmt_time.tm_hour,
        gmt_time.tm_min,
        gmt_time.tm_sec
    )
}

/// An HTTP date (`Thu, 03 Dec 2026 12:00:00 GMT`) as a Unix time.
fn parse_http_date(date_value: &[u8]) -> Option<i64> {
    let date_text = std::str::from_utf8(date_value).ok()?;
    let mut date_parts = date_text.split_whitespace().skip(1);
    let day_number: i64 = date_parts.next()?.parse().ok()?;
    let month_name = date_parts.next()?;
    let month_number = MONTH_NAME_ITEMS
        .iter()
        .position(|month_item| *month_item == month_name)? as i64
        + 1;
    let year_number: i64 = date_parts.next()?.parse().ok()?;
    let mut time_parts = date_parts.next()?.split(':');
    let hour_number: i64 = time_parts.next()?.parse().ok()?;
    let minute_number: i64 = time_parts.next()?.parse().ok()?;
    let second_number: i64 = time_parts.next()?.parse().ok()?;
    // Days from the civil date (Howard Hinnant's algorithm).
    let shifted_year = if month_number <= 2 {
        year_number - 1
    } else {
        year_number
    };
    let era_number = shifted_year.div_euclid(400);
    let year_of_era = shifted_year - era_number * 400;
    let day_of_year = (153 * ((month_number + 9) % 12) + 2) / 5 + day_number - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let day_count = era_number * 146097 + day_of_era - 719468;
    Some(day_count * 86400 + hour_number * 3600 + minute_number * 60 + second_number)
}

/// Whether `header_line` is the header `lower_name` (`Name: value`).
fn is_header_named(header_line: &[u8], lower_name: &[u8]) -> bool {
    header_line.len() > lower_name.len()
        && header_line[lower_name.len()] == b':'
        && header_line[..lower_name.len()].eq_ignore_ascii_case(lower_name)
}

fn find_header_value(header_line: &[u8]) -> &[u8] {
    match header_line.iter().position(|line_byte| *line_byte == b':') {
        Some(colon_index) => header_line[colon_index + 1..].trim_ascii(),
        None => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_byte_ranges() {
        assert_eq!(parse_byte_range(b"bytes=0-9", 100), Some(Some((0, 9))));
        assert_eq!(parse_byte_range(b"bytes=90-", 100), Some(Some((90, 99))));
        assert_eq!(parse_byte_range(b"bytes=-10", 100), Some(Some((90, 99))));
        assert_eq!(parse_byte_range(b"bytes=50-500", 100), Some(Some((50, 99))));
        assert_eq!(parse_byte_range(b"bytes=100-", 100), Some(None));
        assert_eq!(parse_byte_range(b"bytes=0-1,5-6", 100), None);
        assert_eq!(parse_byte_range(b"items=0-1", 100), None);
    }

    #[test]
    fn check_http_dates_round_trip() {
        for unix_seconds in [0, 951782400, 1_796_000_000] {
            let date_text = format!("{} GMT", format_http_date_at(unix_seconds));
            assert_eq!(parse_http_date(date_text.as_bytes()), Some(unix_seconds));
        }
    }
}
