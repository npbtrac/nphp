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
//!
//! A pool can be stopped ([`PoolControl::stop_pool`]): its workers take no
//! new job, finish the one they run, and end; a worker waiting for the
//! next request of a kept-alive connection is woken. A graceful reload
//! (`SIGUSR2`) starts a new pool on the same listening socket and stops
//! the old one; a graceful stop (`SIGQUIT`) stops the pool and waits for
//! its workers ([`PoolControl::wait_for_workers`]).

use std::io::{Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};

use nphp_vm::VmSetting;

use crate::server_scoreboard::{ServerScoreboard, WorkerSlot};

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

    /// The client's IP address (php-fpm's `fcgi_get_last_client_ip()`);
    /// none for a Unix socket.
    pub fn describe_peer_ip(&self) -> Option<String> {
        match self {
            ConnectionStream::Tcp(tcp_stream) => tcp_stream
                .peer_addr()
                .ok()
                .map(|peer_address| peer_address.ip().to_string()),
            ConnectionStream::Unix(_) => None,
        }
    }

    /// The local address the connection came in on.
    pub fn describe_local(&self) -> Option<std::net::SocketAddr> {
        match self {
            ConnectionStream::Tcp(tcp_stream) => tcp_stream.local_addr().ok(),
            ConnectionStream::Unix(_) => None,
        }
    }

    /// The connection's descriptor.
    pub fn get_raw_fd(&self) -> RawFd {
        match self {
            ConnectionStream::Tcp(tcp_stream) => tcp_stream.as_raw_fd(),
            ConnectionStream::Unix(unix_stream) => unix_stream.as_raw_fd(),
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

    /// Waits for a connection, or for the pool to be stopped (several
    /// workers wait on the same socket: the one that gets the connection
    /// takes it, the others wait again). The connection is blocking.
    pub fn accept_until_stopped(&self, pool_control: &PoolControl) -> JobTake<ConnectionStream> {
        let listen_fd = self.get_raw_fd();
        loop {
            match pool_control.wait_for_readable(listen_fd, -1) {
                WaitOutcome::Stopped => return JobTake::Stopped,
                WaitOutcome::Failed(wait_error) => return JobTake::Failed(wait_error),
                WaitOutcome::TimedOut => continue,
                WaitOutcome::Readable => {}
            }
            set_descriptor_nonblocking(listen_fd, true);
            match self.accept_connection() {
                Ok(connection_stream) => {
                    set_descriptor_nonblocking(connection_stream.get_raw_fd(), false);
                    return JobTake::Taken(connection_stream);
                }
                Err(accept_error)
                    if matches!(
                        accept_error.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
                    ) => {}
                Err(accept_error) => return JobTake::Failed(accept_error),
            }
        }
    }

    /// The listening socket's descriptor.
    pub fn get_raw_fd(&self) -> RawFd {
        match self {
            ServerListener::Tcp(tcp_listener) => tcp_listener.as_raw_fd(),
            ServerListener::Unix(unix_listener) => unix_listener.as_raw_fd(),
        }
    }

    /// php-fpm's `fpm_socket_get_listening_queue()`: the connections
    /// waiting to be accepted and the size of the queue, read from the
    /// kernel for a TCP socket (`TCP_INFO`); none for a Unix socket.
    pub fn read_listen_queue(&self) -> Option<(u32, u32)> {
        read_listen_queue_of(self.get_raw_fd(), matches!(self, ServerListener::Tcp(_)))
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

/// What waiting for a job gave.
pub enum JobTake<J> {
    Taken(J),
    /// Taking a job failed (no more descriptors): the worker tries again,
    /// and after too many failures stops and is replaced after a pause.
    Failed(std::io::Error),
    /// The pool was stopped: the worker ends.
    Stopped,
}

/// What waiting for a descriptor gave.
pub enum WaitOutcome {
    Readable,
    TimedOut,
    Stopped,
    Failed(std::io::Error),
}

/// Stops a pool, and counts its live workers.
pub struct PoolControl {
    is_stopping: AtomicBool,
    /// A pipe nothing reads: written once when the pool stops, so every
    /// worker waiting on it wakes.
    wake_read_fd: std::os::fd::OwnedFd,
    wake_write_fd: std::os::fd::OwnedFd,
    live_count: Mutex<usize>,
    live_changed: Condvar,
    /// The connections whose worker waits for their next request (kept
    /// alive): shut for reading when the pool stops, so the wait ends.
    idle_connection_items: Mutex<Vec<RawFd>>,
}

impl PoolControl {
    pub fn create_control() -> Arc<PoolControl> {
        use std::os::fd::FromRawFd;
        let mut pipe_fd_items = [0 as libc::c_int; 2];
        // SAFETY: pipe2() fills the two descriptors, owned from here on.
        let (wake_read_fd, wake_write_fd) = unsafe {
            if libc::pipe2(
                pipe_fd_items.as_mut_ptr(),
                libc::O_CLOEXEC | libc::O_NONBLOCK,
            ) != 0
            {
                panic!("pipe2() failed: {}", std::io::Error::last_os_error());
            }
            (
                std::os::fd::OwnedFd::from_raw_fd(pipe_fd_items[0]),
                std::os::fd::OwnedFd::from_raw_fd(pipe_fd_items[1]),
            )
        };
        Arc::new(PoolControl {
            is_stopping: AtomicBool::new(false),
            wake_read_fd,
            wake_write_fd,
            live_count: Mutex::new(0),
            live_changed: Condvar::new(),
            idle_connection_items: Mutex::new(Vec::new()),
        })
    }

    pub fn is_stopping(&self) -> bool {
        self.is_stopping.load(Ordering::SeqCst)
    }

    /// Stops the pool: no worker takes a new job; the ones waiting are
    /// woken, the ones running finish their job, then all end.
    pub fn stop_pool(&self) {
        if self.is_stopping.swap(true, Ordering::SeqCst) {
            return;
        }
        // SAFETY: one byte into the pipe this control owns.
        unsafe {
            libc::write(
                self.wake_write_fd.as_raw_fd(),
                b"q".as_ptr().cast::<libc::c_void>(),
                1,
            );
        }
        let idle_guard = self
            .idle_connection_items
            .lock()
            .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner());
        for connection_fd in idle_guard.iter() {
            // SAFETY: a descriptor is registered only while its worker
            // waits on it, and removed under this lock before it closes.
            unsafe {
                libc::shutdown(*connection_fd, libc::SHUT_RD);
            }
        }
    }

    /// The number of the pool's workers still running.
    pub fn count_live_workers(&self) -> usize {
        *self
            .live_count
            .lock()
            .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner())
    }

    /// Waits until the pool's workers have all ended, or until
    /// `wait_limit` passed (`None`: no limit). True when they ended.
    pub fn wait_for_workers(&self, wait_limit: Option<std::time::Duration>) -> bool {
        let deadline = wait_limit.map(|wait_limit| std::time::Instant::now() + wait_limit);
        let mut live_guard = self
            .live_count
            .lock()
            .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner());
        while *live_guard > 0 {
            match deadline {
                None => {
                    live_guard = self
                        .live_changed
                        .wait(live_guard)
                        .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner());
                }
                Some(deadline) => {
                    let now = std::time::Instant::now();
                    if now >= deadline {
                        return false;
                    }
                    live_guard = self
                        .live_changed
                        .wait_timeout(live_guard, deadline - now)
                        .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner())
                        .0;
                }
            }
        }
        true
    }

    /// Waits until `wait_fd` can be read, the pool is stopped, or
    /// `timeout_millis` passed (-1: no limit).
    pub fn wait_for_readable(&self, wait_fd: RawFd, timeout_millis: i32) -> WaitOutcome {
        if self.is_stopping() {
            return WaitOutcome::Stopped;
        }
        let mut poll_items = [
            libc::pollfd {
                fd: wait_fd,
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: self.wake_read_fd.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        // SAFETY: poll() on two valid descriptors.
        let poll_result = unsafe { libc::poll(poll_items.as_mut_ptr(), 2, timeout_millis) };
        if poll_result < 0 {
            let poll_error = std::io::Error::last_os_error();
            if poll_error.kind() == std::io::ErrorKind::Interrupted {
                return WaitOutcome::TimedOut;
            }
            return WaitOutcome::Failed(poll_error);
        }
        if poll_items[1].revents != 0 || self.is_stopping() {
            return WaitOutcome::Stopped;
        }
        if poll_result == 0 {
            return WaitOutcome::TimedOut;
        }
        WaitOutcome::Readable
    }

    /// The worker of `connection_fd` waits for its next request: a stop
    /// wakes it. False when the pool is already stopping (the connection
    /// should end now).
    pub fn enter_idle_wait(&self, connection_fd: RawFd) -> bool {
        let mut idle_guard = self
            .idle_connection_items
            .lock()
            .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner());
        if self.is_stopping() {
            return false;
        }
        idle_guard.push(connection_fd);
        true
    }

    /// The wait of [`Self::enter_idle_wait`] is over.
    pub fn leave_idle_wait(&self, connection_fd: RawFd) {
        let mut idle_guard = self
            .idle_connection_items
            .lock()
            .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner());
        if let Some(item_index) = idle_guard
            .iter()
            .position(|registered_fd| *registered_fd == connection_fd)
        {
            idle_guard.swap_remove(item_index);
        }
    }

    fn change_live_count(&self, is_adding: bool) {
        let mut live_guard = self
            .live_count
            .lock()
            .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner());
        if is_adding {
            *live_guard += 1;
        } else {
            *live_guard = live_guard.saturating_sub(1);
        }
        self.live_changed.notify_all();
    }
}

/// Makes a descriptor blocking or not.
pub fn set_descriptor_nonblocking(target_fd: RawFd, is_nonblocking: bool) {
    // SAFETY: fcntl() on a descriptor the caller owns.
    unsafe {
        let status_flags = libc::fcntl(target_fd, libc::F_GETFL);
        if status_flags < 0 {
            return;
        }
        let new_flags = if is_nonblocking {
            status_flags | libc::O_NONBLOCK
        } else {
            status_flags & !libc::O_NONBLOCK
        };
        if new_flags != status_flags {
            libc::fcntl(target_fd, libc::F_SETFL, new_flags);
        }
    }
}

/// The queue of a listening socket: (waiting connections, queue size).
#[cfg(target_os = "linux")]
pub fn read_listen_queue_of(listen_fd: RawFd, is_tcp: bool) -> Option<(u32, u32)> {
    if !is_tcp {
        return None;
    }
    // SAFETY: getsockopt() fills the zeroed struct, at most its size.
    unsafe {
        let mut tcp_info: libc::tcp_info = std::mem::zeroed();
        let mut info_size = std::mem::size_of::<libc::tcp_info>() as libc::socklen_t;
        if libc::getsockopt(
            listen_fd,
            libc::IPPROTO_TCP,
            libc::TCP_INFO,
            (&mut tcp_info as *mut libc::tcp_info).cast::<libc::c_void>(),
            &mut info_size,
        ) != 0
        {
            return None;
        }
        Some((tcp_info.tcpi_unacked, tcp_info.tcpi_sacked))
    }
}

#[cfg(not(target_os = "linux"))]
pub fn read_listen_queue_of(_listen_fd: RawFd, _is_tcp: bool) -> Option<(u32, u32)> {
    None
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
    /// The pool's control: a worker checks it between requests.
    pub pool_control: Arc<PoolControl>,
    /// The worker's slot on the status page, when the server keeps one.
    pub worker_slot: Option<Arc<WorkerSlot>>,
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
    /// from the queue), until the pool is stopped.
    fn take_job(&self, pool_control: &PoolControl) -> JobTake<Self::WorkJob>;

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

    /// Prepares the worker's thread before its first job.
    fn prepare_worker(&self, _worker_state: &WorkerState) {}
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
    /// Its request was ended by `request_terminate_timeout`: the
    /// connection was closed and a new worker started (php-fpm's child
    /// killed with `SIGTERM`). `lifetime` is how long the worker ran;
    /// `thread_number` is its thread's id on the status page.
    Terminated {
        worker_number: usize,
        thread_number: i64,
        lifetime: std::time::Duration,
    },
    /// It couldn't be started.
    NotStarted { worker_number: usize },
}

/// Why a worker thread ended.
enum WorkerExit {
    Retired(usize),
    Failed(usize),
    /// The pool was stopped.
    Stopped,
}

/// The settings of a pool.
#[derive(Clone)]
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
    /// The status page's scoreboard, where each worker has its slot.
    pub server_scoreboard: Option<Arc<ServerScoreboard>>,
}

/// Starts the pool's workers, then supervises them (a worker that ended
/// is replaced) until the pool is stopped and its workers have ended.
pub fn run_worker_pool<W: PoolWork>(
    pool_work: Arc<W>,
    pool_setting: &PoolSetting,
    pool_control: &Arc<PoolControl>,
) {
    let (exit_sender, exit_receiver) = mpsc::channel();
    for worker_number in 0..pool_setting.worker_count {
        start_worker(
            worker_number,
            &pool_work,
            pool_setting,
            pool_control,
            &exit_sender,
        );
    }
    while let Ok(worker_exit) = exit_receiver.recv() {
        if pool_control.is_stopping() || matches!(worker_exit, WorkerExit::Stopped) {
            if pool_control.count_live_workers() == 0 {
                return;
            }
            continue;
        }
        let worker_number = match worker_exit {
            WorkerExit::Retired(_) if pool_setting.is_ending_with_worker => return,
            WorkerExit::Retired(worker_number) => worker_number,
            WorkerExit::Failed(worker_number) => {
                // Taking a job keeps failing (no more descriptors): wait
                // before trying again.
                std::thread::sleep(std::time::Duration::from_millis(100));
                worker_number
            }
            WorkerExit::Stopped => continue,
        };
        start_worker(
            worker_number,
            &pool_work,
            pool_setting,
            pool_control,
            &exit_sender,
        );
    }
}

/// Starts the pool in a thread of its own; the control returned stops it.
pub fn spawn_worker_pool<W: PoolWork>(
    pool_work: Arc<W>,
    pool_setting: PoolSetting,
) -> Arc<PoolControl> {
    let pool_control = PoolControl::create_control();
    let thread_control = pool_control.clone();
    let _ = std::thread::Builder::new()
        .name(format!("{}-pool", pool_setting.thread_prefix))
        .spawn(move || run_worker_pool(pool_work, &pool_setting, &thread_control));
    pool_control
}

fn start_worker<W: PoolWork>(
    worker_number: usize,
    pool_work: &Arc<W>,
    pool_setting: &PoolSetting,
    pool_control: &Arc<PoolControl>,
    exit_sender: &mpsc::Sender<WorkerExit>,
) {
    let thread_work = pool_work.clone();
    let exit_sender = exit_sender.clone();
    let max_request_count = pool_setting.max_request_count;
    let thread_control = pool_control.clone();
    let server_scoreboard = pool_setting.server_scoreboard.clone();
    pool_control.change_live_count(true);
    let spawn_result = std::thread::Builder::new()
        .name(format!("{}-{worker_number}", pool_setting.thread_prefix))
        // The engine runs deep PHP recursion on the heap, but parsing and
        // some built-in functions recurse on this stack.
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            let worker_slot = server_scoreboard
                .as_ref()
                .map(|server_scoreboard| server_scoreboard.register_slot());
            let worker_exit = run_worker(
                worker_number,
                &*thread_work,
                max_request_count,
                &thread_control,
                worker_slot.clone(),
            );
            if let (Some(server_scoreboard), Some(worker_slot)) = (&server_scoreboard, &worker_slot)
            {
                server_scoreboard.unregister_slot(worker_slot);
            }
            thread_control.change_live_count(false);
            let _ = exit_sender.send(worker_exit);
        });
    if spawn_result.is_err() {
        pool_control.change_live_count(false);
        pool_work.report_worker_event(&WorkerEvent::NotStarted { worker_number });
    }
}

/// A worker's life: its own working folder and file mask, its engine
/// setting, then jobs until it retires, a job panics or the pool stops.
fn run_worker<W: PoolWork>(
    worker_number: usize,
    pool_work: &W,
    max_request_count: usize,
    pool_control: &Arc<PoolControl>,
    worker_slot: Option<Arc<WorkerSlot>>,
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
    let start_time = std::time::Instant::now();
    let base_setting = pool_work.create_base_setting();
    let is_fastcgi_logging = pool_work.is_fastcgi_logging(&base_setting);
    let mut worker_state = WorkerState {
        worker_number,
        served_count: 0,
        max_request_count,
        base_setting,
        start_umask,
        is_fastcgi_logging,
        pool_control: pool_control.clone(),
        worker_slot,
    };
    pool_work.prepare_worker(&worker_state);
    let mut failure_count = 0;
    loop {
        if let Some(worker_slot) = &worker_state.worker_slot {
            worker_slot.mark_accepting();
        }
        let work_job = match pool_work.take_job(pool_control) {
            JobTake::Taken(work_job) => work_job,
            JobTake::Stopped => return WorkerExit::Stopped,
            JobTake::Failed(_) => {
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
            Ok(JobEnd::Done) if pool_control.is_stopping() => return WorkerExit::Stopped,
            Ok(JobEnd::Done) => {}
            Ok(JobEnd::WorkerRetired) => {
                pool_work.report_worker_event(&WorkerEvent::Retired {
                    worker_number,
                    served_count: worker_state.served_count,
                });
                return WorkerExit::Retired(worker_number);
            }
            Err(panic_payload) if panic_payload.is::<nphp_vm::slow_trace::RequestTermination>() => {
                let thread_number = worker_state
                    .worker_slot
                    .as_ref()
                    .map_or(worker_number as i64, |worker_slot| {
                        worker_slot.read_state().thread_number
                    });
                pool_work.report_worker_event(&WorkerEvent::Terminated {
                    worker_number,
                    thread_number,
                    lifetime: start_time.elapsed(),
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

/// A queue of jobs, shared by the workers that take them. Closing it lets
/// the workers take what is queued, then end.
pub struct JobQueue<J> {
    job_sender: Mutex<Option<mpsc::Sender<J>>>,
    job_receiver: Mutex<mpsc::Receiver<J>>,
}

impl<J> Default for JobQueue<J> {
    fn default() -> Self {
        let (job_sender, job_receiver) = mpsc::channel();
        Self {
            job_sender: Mutex::new(Some(job_sender)),
            job_receiver: Mutex::new(job_receiver),
        }
    }
}

impl<J> JobQueue<J> {
    /// Queues a job; a closed queue gives it back.
    pub fn push_job(&self, work_job: J) -> Result<(), J> {
        let sender_guard = self
            .job_sender
            .lock()
            .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner());
        match sender_guard.as_ref() {
            Some(job_sender) => job_sender.send(work_job).map_err(|send_error| send_error.0),
            None => Err(work_job),
        }
    }

    /// No more jobs: the workers end once the queue is empty.
    pub fn close_queue(&self) {
        self.job_sender
            .lock()
            .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner())
            .take();
    }

    /// Waits for a job: `Stopped` once the queue is closed and empty.
    pub fn pop_job(&self) -> JobTake<J> {
        let receiver_guard = self
            .job_receiver
            .lock()
            .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner());
        match receiver_guard.recv() {
            Ok(work_job) => JobTake::Taken(work_job),
            Err(_) => JobTake::Stopped,
        }
    }
}
