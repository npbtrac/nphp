//! The worker-thread pool every server runs on (`nphp fpm`, `nphp-cgi
//! -b`, `nphp serve`, `nphp -S`).
//!
//! php-fpm and php-cgi fork worker processes. nphp runs worker threads in
//! one process, so the compiled units (immutable, `Arc`ed, see
//! `nphp_vm::unit_cache`) are shared. Each worker runs one job at a time
//! (a FastCGI connection, or an HTTP request), with its own engine state:
//! a request starts from a fresh engine, in its own working folder and
//! file mask (`unshare(CLONE_FS)` gives each thread its own). A Rust panic
//! in a job (a bug in nphp) ends only that worker: what it held is dropped
//! (the client sees its connection closed), and a new worker takes its
//! place. A worker is also replaced after `max_request_count` requests.

use std::io::{Read, Write};
use std::sync::{Arc, Mutex, mpsc};

use nphp_vm::VmSetting;

/// A connection to a client (a web server, or a browser).
pub enum ConnectionStream {
    Tcp(std::net::TcpStream),
    Unix(std::os::unix::net::UnixStream),
}

impl ConnectionStream {
    pub fn shut_write(&self) {
        let _ = match self {
            ConnectionStream::Tcp(tcp_stream) => tcp_stream.shutdown(std::net::Shutdown::Write),
            ConnectionStream::Unix(unix_stream) => unix_stream.shutdown(std::net::Shutdown::Write),
        };
    }

    pub fn set_read_timeout(&self, read_timeout: Option<std::time::Duration>) {
        let _ = match self {
            ConnectionStream::Tcp(tcp_stream) => tcp_stream.set_read_timeout(read_timeout),
            ConnectionStream::Unix(unix_stream) => unix_stream.set_read_timeout(read_timeout),
        };
    }

    pub fn set_no_delay(&self) {
        if let ConnectionStream::Tcp(tcp_stream) = self {
            let _ = tcp_stream.set_nodelay(true);
        }
    }

    /// A second handle on the same connection.
    pub fn clone_stream(&self) -> std::io::Result<ConnectionStream> {
        Ok(match self {
            ConnectionStream::Tcp(tcp_stream) => ConnectionStream::Tcp(tcp_stream.try_clone()?),
            ConnectionStream::Unix(unix_stream) => ConnectionStream::Unix(unix_stream.try_clone()?),
        })
    }

    /// The client's address (`127.0.0.1:50000`), or an empty text for a
    /// Unix socket.
    pub fn describe_peer(&self) -> String {
        match self {
            ConnectionStream::Tcp(tcp_stream) => tcp_stream
                .peer_addr()
                .map(|peer_address| peer_address.to_string())
                .unwrap_or_default(),
            ConnectionStream::Unix(_) => String::new(),
        }
    }

    /// The local address the connection came in on.
    pub fn describe_local(&self) -> Option<std::net::SocketAddr> {
        match self {
            ConnectionStream::Tcp(tcp_stream) => tcp_stream.local_addr().ok(),
            ConnectionStream::Unix(_) => None,
        }
    }
}

impl Read for ConnectionStream {
    fn read(&mut self, read_buffer: &mut [u8]) -> std::io::Result<usize> {
        match self {
            ConnectionStream::Tcp(tcp_stream) => tcp_stream.read(read_buffer),
            ConnectionStream::Unix(unix_stream) => unix_stream.read(read_buffer),
        }
    }
}

impl Write for ConnectionStream {
    fn write(&mut self, write_bytes: &[u8]) -> std::io::Result<usize> {
        match self {
            ConnectionStream::Tcp(tcp_stream) => tcp_stream.write(write_bytes),
            ConnectionStream::Unix(unix_stream) => unix_stream.write(write_bytes),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            ConnectionStream::Tcp(tcp_stream) => tcp_stream.flush(),
            ConnectionStream::Unix(unix_stream) => unix_stream.flush(),
        }
    }
}

impl Write for &ConnectionStream {
    fn write(&mut self, write_bytes: &[u8]) -> std::io::Result<usize> {
        match self {
            ConnectionStream::Tcp(tcp_stream) => (&*tcp_stream).write(write_bytes),
            ConnectionStream::Unix(unix_stream) => (&*unix_stream).write(write_bytes),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            ConnectionStream::Tcp(tcp_stream) => (&*tcp_stream).flush(),
            ConnectionStream::Unix(unix_stream) => (&*unix_stream).flush(),
        }
    }
}

/// A listening socket.
pub enum ServerListener {
    Tcp(std::net::TcpListener),
    Unix(std::os::unix::net::UnixListener),
}

impl ServerListener {
    pub fn accept_connection(&self) -> std::io::Result<ConnectionStream> {
        match self {
            ServerListener::Tcp(tcp_listener) => tcp_listener
                .accept()
                .map(|(tcp_stream, _)| ConnectionStream::Tcp(tcp_stream)),
            ServerListener::Unix(unix_listener) => unix_listener
                .accept()
                .map(|(unix_stream, _)| ConnectionStream::Unix(unix_stream)),
        }
    }

    /// Opens a listening socket: a Unix socket for a path (an old socket
    /// file there is replaced, and the file gets `socket_mode`), else TCP
    /// (a bare port listens on every address).
    pub fn open_listener(listen_address: &str, socket_mode: u32) -> Result<ServerListener, String> {
        let listen_address = listen_address.trim();
        if listen_address.contains('/') {
            use std::os::unix::fs::{FileTypeExt, PermissionsExt};
            let socket_path = std::path::Path::new(listen_address);
            if std::fs::symlink_metadata(socket_path)
                .is_ok_and(|path_metadata| path_metadata.file_type().is_socket())
            {
                let _ = std::fs::remove_file(socket_path);
            }
            let unix_listener =
                std::os::unix::net::UnixListener::bind(socket_path).map_err(|bind_error| {
                    format!(
                        "unable to bind listening socket for address '{listen_address}': {bind_error}"
                    )
                })?;
            let _ =
                std::fs::set_permissions(socket_path, std::fs::Permissions::from_mode(socket_mode));
            return Ok(ServerListener::Unix(unix_listener));
        }
        let socket_address = if listen_address
            .chars()
            .all(|address_char| address_char.is_ascii_digit())
        {
            format!("0.0.0.0:{listen_address}")
        } else {
            listen_address.to_string()
        };
        let tcp_listener =
            std::net::TcpListener::bind(socket_address.as_str()).map_err(|bind_error| {
                format!(
                    "unable to bind listening socket for address '{listen_address}': {bind_error}"
                )
            })?;
        Ok(ServerListener::Tcp(tcp_listener))
    }
}

/// How a job ended.
pub enum JobEnd {
    Done,
    /// The worker reached its request limit and is replaced.
    WorkerRetired,
}

/// A worker's state across its requests.
pub struct WorkerState {
    pub worker_number: usize,
    pub served_count: usize,
    pub max_request_count: usize,
    /// The setting every request starts from (extensions, php.ini, `-d`,
    /// the pool's `php_value`).
    pub base_setting: VmSetting,
    /// The file-creation mask the worker started with, given back after
    /// each request (`umask()` changes it for the request only).
    pub start_umask: libc::mode_t,
    /// php-cgi's `fastcgi.logging`.
    pub is_fastcgi_logging: bool,
}

impl WorkerState {
    /// After a request: the file mask the script set was for its request
    /// only, and the request counts toward the limit.
    pub fn finish_request(&mut self) {
        // SAFETY: umask() changes only this worker's file-system
        // attributes.
        unsafe {
            libc::umask(self.start_umask);
        }
        self.served_count += 1;
    }

    /// Whether the worker has served its `max_request_count` requests.
    pub fn is_retiring(&self) -> bool {
        self.max_request_count > 0 && self.served_count >= self.max_request_count
    }
}

/// What a pool's workers do.
pub trait PoolWork: Send + Sync + 'static {
    /// A unit of work: a connection, or a request.
    type WorkJob: Send + 'static;

    /// Waits for the next job (accepts a connection, or takes a request
    /// from the queue). An error that keeps coming makes the worker stop
    /// and be replaced after a pause.
    fn take_job(&self) -> std::io::Result<Self::WorkJob>;

    /// The setting a worker's requests start from, made in the worker's
    /// own thread.
    fn create_base_setting(&self) -> VmSetting;

    /// Serves a job.
    fn serve_job(&self, work_job: Self::WorkJob, worker_state: &mut WorkerState) -> JobEnd;

    /// Reports what happened to a worker (the server's log).
    fn report_worker_event(&self, worker_event: &WorkerEvent);

    /// php-cgi's `fastcgi.logging`, read from the base setting.
    fn is_fastcgi_logging(&self, _base_setting: &VmSetting) -> bool {
        true
    }
}

/// Something that happened to a worker.
pub enum WorkerEvent {
    /// It served `served_count` requests (its limit) and is replaced.
    Retired {
        worker_number: usize,
        served_count: usize,
    },
    /// A job panicked: its state is thrown away and a new worker started.
    Panicked {
        worker_number: usize,
        panic_text: String,
    },
    /// It couldn't be started.
    NotStarted { worker_number: usize },
}

/// Why a worker thread ended.
enum WorkerExit {
    Retired(usize),
    Failed(usize),
}

/// The settings of a pool.
pub struct PoolSetting {
    pub worker_count: usize,
    /// Requests a worker serves before it is replaced (0: never).
    pub max_request_count: usize,
    /// The workers' thread names start with this (`nphp-worker`).
    pub thread_prefix: String,
    /// The pool (and so the server) ends when a worker retires (php-cgi
    /// without `PHP_FCGI_CHILDREN`: one process, which the web server
    /// starts again).
    pub is_ending_with_worker: bool,
}

/// Starts the pool's workers, then supervises them (a worker that ended
/// is replaced) for as long as the process runs.
pub fn run_worker_pool<W: PoolWork>(pool_work: Arc<W>, pool_setting: &PoolSetting) {
    let (exit_sender, exit_receiver) = mpsc::channel();
    for worker_number in 0..pool_setting.worker_count {
        start_worker(worker_number, &pool_work, pool_setting, &exit_sender);
    }
    while let Ok(worker_exit) = exit_receiver.recv() {
        let worker_number = match worker_exit {
            WorkerExit::Retired(_) if pool_setting.is_ending_with_worker => return,
            WorkerExit::Retired(worker_number) => worker_number,
            WorkerExit::Failed(worker_number) => {
                // Taking a job keeps failing (no more descriptors): wait
                // before trying again.
                std::thread::sleep(std::time::Duration::from_millis(100));
                worker_number
            }
        };
        start_worker(worker_number, &pool_work, pool_setting, &exit_sender);
    }
}

/// Starts the pool in a thread of its own.
pub fn spawn_worker_pool<W: PoolWork>(pool_work: Arc<W>, pool_setting: PoolSetting) {
    let _ = std::thread::Builder::new()
        .name(format!("{}-pool", pool_setting.thread_prefix))
        .spawn(move || run_worker_pool(pool_work, &pool_setting));
}

fn start_worker<W: PoolWork>(
    worker_number: usize,
    pool_work: &Arc<W>,
    pool_setting: &PoolSetting,
    exit_sender: &mpsc::Sender<WorkerExit>,
) {
    let thread_work = pool_work.clone();
    let exit_sender = exit_sender.clone();
    let max_request_count = pool_setting.max_request_count;
    let spawn_result = std::thread::Builder::new()
        .name(format!("{}-{worker_number}", pool_setting.thread_prefix))
        // The engine runs deep PHP recursion on the heap, but parsing and
        // some built-in functions recurse on this stack.
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            let worker_exit = run_worker(worker_number, &*thread_work, max_request_count);
            let _ = exit_sender.send(worker_exit);
        });
    if spawn_result.is_err() {
        pool_work.report_worker_event(&WorkerEvent::NotStarted { worker_number });
    }
}

/// A worker's life: its own working folder and file mask, its engine
/// setting, then jobs until it retires or a job panics.
fn run_worker<W: PoolWork>(
    worker_number: usize,
    pool_work: &W,
    max_request_count: usize,
) -> WorkerExit {
    // SAFETY: unshare() and umask() change only this thread's file-system
    // attributes (after CLONE_FS is unshared).
    let start_umask = unsafe {
        #[cfg(target_os = "linux")]
        libc::unshare(libc::CLONE_FS);
        let current_umask = libc::umask(0o022);
        libc::umask(current_umask);
        current_umask
    };
    let base_setting = pool_work.create_base_setting();
    let is_fastcgi_logging = pool_work.is_fastcgi_logging(&base_setting);
    let mut worker_state = WorkerState {
        worker_number,
        served_count: 0,
        max_request_count,
        base_setting,
        start_umask,
        is_fastcgi_logging,
    };
    let mut failure_count = 0;
    loop {
        let work_job = match pool_work.take_job() {
            Ok(work_job) => work_job,
            Err(_) => {
                failure_count += 1;
                if failure_count > 100 {
                    return WorkerExit::Failed(worker_number);
                }
                continue;
            }
        };
        failure_count = 0;
        let serve_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            pool_work.serve_job(work_job, &mut worker_state)
        }));
        match serve_result {
            Ok(JobEnd::Done) => {}
            Ok(JobEnd::WorkerRetired) => {
                pool_work.report_worker_event(&WorkerEvent::Retired {
                    worker_number,
                    served_count: worker_state.served_count,
                });
                return WorkerExit::Retired(worker_number);
            }
            Err(panic_payload) => {
                let panic_text = panic_payload
                    .downcast_ref::<&str>()
                    .map(|panic_text| panic_text.to_string())
                    .or_else(|| panic_payload.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "unknown panic".to_string());
                pool_work.report_worker_event(&WorkerEvent::Panicked {
                    worker_number,
                    panic_text,
                });
                return WorkerExit::Retired(worker_number);
            }
        }
    }
}

/// A queue of jobs, shared by the workers that take them.
pub struct JobQueue<J> {
    job_sender: Mutex<mpsc::Sender<J>>,
    job_receiver: Mutex<mpsc::Receiver<J>>,
}

impl<J> Default for JobQueue<J> {
    fn default() -> Self {
        let (job_sender, job_receiver) = mpsc::channel();
        Self {
            job_sender: Mutex::new(job_sender),
            job_receiver: Mutex::new(job_receiver),
        }
    }
}

impl<J> JobQueue<J> {
    pub fn push_job(&self, work_job: J) {
        let sender_guard = self
            .job_sender
            .lock()
            .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner());
        let _ = sender_guard.send(work_job);
    }

    /// Waits for a job.
    pub fn pop_job(&self) -> std::io::Result<J> {
        let receiver_guard = self
            .job_receiver
            .lock()
            .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner());
        receiver_guard
            .recv()
            .map_err(|_| std::io::ErrorKind::BrokenPipe.into())
    }
}
