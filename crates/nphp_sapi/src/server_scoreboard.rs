//! php-fpm's scoreboard (`fpm_scoreboard.c`, `fpm_request.c`): what the
//! pool and each of its workers is doing, for the status page
//! (`pm.status_path`, `fpm_status.c`), `fpm_get_status()`, the access log
//! (`%d`, `%M`, `%C`) and the slow log's monitor (`request_slowlog_timeout`).
//!
//! php-fpm keeps it in shared memory, one slot per child process; nphp's
//! workers are threads, each with its slot here. A worker's "pid" is its
//! thread's id (`gettid()`), which is what `ps -L` and `/proc/<pid>/task`
//! show.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// php-fpm's request stages (`fpm_request.c`'s `requests_stages`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RequestStage {
    Creating,
    Accepting,
    ReadingHeaders,
    GettingInfo,
    Executing,
    Ending,
    Finished,
}

impl RequestStage {
    /// `fpm_request_get_stage_name()`.
    pub fn get_stage_name(self) -> &'static str {
        match self {
            RequestStage::Creating => "Creating",
            RequestStage::Accepting => "Idle",
            RequestStage::ReadingHeaders => "Reading headers",
            RequestStage::GettingInfo => "Getting request information",
            RequestStage::Executing => "Running",
            RequestStage::Ending => "Ending",
            RequestStage::Finished => "Finishing",
        }
    }
}

/// What a request is, as the scoreboard keeps it (`fpm_request_info()`).
#[derive(Debug, Clone, Default)]
pub struct RequestDescription {
    pub request_method: String,
    /// php-fpm's `SG(request_info).request_uri`: the script's name
    /// (`SCRIPT_NAME`), not the `REQUEST_URI` the browser asked for.
    pub request_uri: String,
    pub query_string: String,
    pub auth_user: String,
    /// The script run (`SCRIPT_FILENAME` once worked out), empty when
    /// there is none.
    pub script_filename: String,
    pub content_length: u64,
}

/// One worker's slot.
#[derive(Debug, Clone)]
pub struct SlotState {
    pub thread_number: i64,
    pub start_epoch: i64,
    pub request_count: u64,
    pub request_stage: RequestStage,
    pub accepted_at: Instant,
    pub accepted_epoch: i64,
    /// The last request's time, from its start to its end.
    pub request_duration: Duration,
    pub request_description: RequestDescription,
    /// The thread's CPU time when the request started.
    cpu_start: Duration,
    /// The last request's CPU time.
    pub request_cpu: Duration,
    /// The last request's memory peak (php-fpm's
    /// `zend_memory_peak_usage(1)`).
    pub request_memory: usize,
    /// The start of the request whose trace the slow log has (php-fpm's
    /// `child->slow_logged`).
    slow_logged_at: Option<Instant>,
    /// The start of the request `request_terminate_timeout` ended.
    terminated_at: Option<Instant>,
}

/// A worker's slot, and what the monitor needs to reach the worker.
pub struct WorkerSlot {
    slot_state: Mutex<SlotState>,
    /// The worker's thread, for the slow log's trace signal.
    thread_handle: libc::pthread_t,
    server_scoreboard: std::sync::Weak<ServerScoreboard>,
}

// SAFETY: `pthread_t` is an opaque thread id, only passed to
// `pthread_kill()`.
unsafe impl Send for WorkerSlot {}
// SAFETY: as above; the rest is behind a mutex.
unsafe impl Sync for WorkerSlot {}

impl WorkerSlot {
    /// A copy of the slot.
    pub fn read_state(&self) -> SlotState {
        self.lock_state().clone()
    }

    /// The worker waits for a connection or a request
    /// (`fpm_request_accepting()`).
    pub fn mark_accepting(&self) {
        self.lock_state().request_stage = RequestStage::Accepting;
    }

    /// A request is being read (`fpm_request_reading_headers()`): the
    /// pool counts it.
    pub fn begin_request(&self) {
        {
            let mut slot_state = self.lock_state();
            slot_state.request_stage = RequestStage::ReadingHeaders;
            slot_state.accepted_at = Instant::now();
            slot_state.accepted_epoch = read_epoch_seconds();
            slot_state.cpu_start = read_thread_cpu_time();
            slot_state.request_count += 1;
            slot_state.request_description = RequestDescription::default();
        }
        if let Some(server_scoreboard) = self.server_scoreboard.upgrade() {
            server_scoreboard.lock_board().accepted_count += 1;
        }
    }

    /// What the request is (`fpm_request_info()`).
    pub fn describe_request(&self, request_description: RequestDescription) {
        let mut slot_state = self.lock_state();
        slot_state.request_stage = RequestStage::GettingInfo;
        slot_state.request_description = request_description;
    }

    /// The script runs (`fpm_request_executing()`).
    pub fn mark_executing(&self) {
        self.lock_state().request_stage = RequestStage::Executing;
        if let Some(server_scoreboard) = self.server_scoreboard.upgrade() {
            server_scoreboard.note_active_count();
        }
    }

    /// The request is over (`fpm_request_end()`): its time, CPU time and
    /// memory peak.
    pub fn end_request(&self, memory_peak: usize) {
        {
            let mut slot_state = self.lock_state();
            slot_state.request_stage = RequestStage::Finished;
            slot_state.request_duration = slot_state.accepted_at.elapsed();
            slot_state.request_cpu = read_thread_cpu_time().saturating_sub(slot_state.cpu_start);
            slot_state.request_memory = memory_peak;
        }
        if let Some(server_scoreboard) = self.server_scoreboard.upgrade() {
            let mut board_state = server_scoreboard.lock_board();
            board_state.memory_peak = board_state.memory_peak.max(memory_peak);
        }
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, SlotState> {
        self.slot_state
            .lock()
            .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner())
    }
}

/// The last request's CPU use, in percent of its time (php-fpm's
/// `%C` and `last request cpu`).
pub fn compute_cpu_percent(slot_state: &SlotState) -> f64 {
    let duration_seconds = slot_state.request_duration.as_secs_f64();
    if duration_seconds == 0.0 {
        return 0.0;
    }
    slot_state.request_cpu.as_secs_f64() / duration_seconds * 100.0
}

/// The pool's counters.
#[derive(Debug, Clone, Default)]
pub struct BoardState {
    pub start_epoch: i64,
    pub accepted_count: u64,
    pub slow_count: u64,
    pub memory_peak: usize,
    pub active_max: usize,
    pub listen_queue_max: u32,
}

/// Reads the listening socket's queue: its length and its size.
pub type QueueReader = Box<dyn Fn() -> Option<(u32, u32)> + Send>;

/// The scoreboard of a pool.
pub struct ServerScoreboard {
    pub pool_name: String,
    board_state: Mutex<BoardState>,
    slot_items: Mutex<Vec<Arc<WorkerSlot>>>,
    /// Reads the listening socket's queue: (waiting, size).
    listen_queue_reader: Mutex<Option<QueueReader>>,
}

/// The pool and its workers at one moment (`fpm_scoreboard_copy()`).
#[derive(Debug, Clone)]
pub struct BoardSnapshot {
    pub pool_name: String,
    pub process_manager: &'static str,
    pub start_epoch: i64,
    pub now_epoch: i64,
    pub accepted_count: u64,
    pub listen_queue: u32,
    pub listen_queue_max: u32,
    pub listen_queue_len: u32,
    pub idle_count: usize,
    pub active_count: usize,
    pub active_max: usize,
    pub max_children_reached: u64,
    pub slow_count: u64,
    pub memory_peak: usize,
    pub proc_items: Vec<ProcSnapshot>,
}

/// A worker at one moment.
#[derive(Debug, Clone)]
pub struct ProcSnapshot {
    pub thread_number: i64,
    pub state_name: &'static str,
    pub start_epoch: i64,
    pub request_count: u64,
    /// In microseconds: the running request's time so far, or the last
    /// request's.
    pub request_duration: u64,
    pub request_description: RequestDescription,
    /// 0 while a request runs.
    pub cpu_percent: f64,
    pub request_memory: usize,
}

impl ServerScoreboard {
    pub fn create_scoreboard(pool_name: &str) -> Arc<ServerScoreboard> {
        Arc::new(ServerScoreboard {
            pool_name: pool_name.to_string(),
            board_state: Mutex::new(BoardState {
                start_epoch: read_epoch_seconds(),
                ..BoardState::default()
            }),
            slot_items: Mutex::new(Vec::new()),
            listen_queue_reader: Mutex::new(None),
        })
    }

    /// How the listening socket's queue is read.
    pub fn set_listen_queue_reader(&self, queue_reader: QueueReader) {
        *self
            .listen_queue_reader
            .lock()
            .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner()) = Some(queue_reader);
    }

    /// A reload starts the pool's counters over, as php-fpm's new master
    /// does.
    pub fn restart_counters(&self) {
        *self.lock_board() = BoardState {
            start_epoch: read_epoch_seconds(),
            ..BoardState::default()
        };
    }

    /// A slot for the calling worker thread.
    pub fn register_slot(self: &Arc<Self>) -> Arc<WorkerSlot> {
        let worker_slot = Arc::new(WorkerSlot {
            slot_state: Mutex::new(SlotState {
                thread_number: read_thread_number(),
                start_epoch: read_epoch_seconds(),
                request_count: 0,
                request_stage: RequestStage::Creating,
                accepted_at: Instant::now(),
                accepted_epoch: 0,
                request_duration: Duration::ZERO,
                request_description: RequestDescription::default(),
                cpu_start: Duration::ZERO,
                request_cpu: Duration::ZERO,
                request_memory: 0,
                slow_logged_at: None,
                terminated_at: None,
            }),
            // SAFETY: pthread_self() has no preconditions.
            thread_handle: unsafe { libc::pthread_self() },
            server_scoreboard: Arc::downgrade(self),
        });
        self.lock_slots().push(worker_slot.clone());
        worker_slot
    }

    pub fn unregister_slot(&self, worker_slot: &Arc<WorkerSlot>) {
        self.lock_slots()
            .retain(|registered_slot| !Arc::ptr_eq(registered_slot, worker_slot));
    }

    /// The pool and its workers now.
    pub fn take_snapshot(&self) -> BoardSnapshot {
        let slot_list: Vec<Arc<WorkerSlot>> = self.lock_slots().clone();
        let now = Instant::now();
        let mut proc_items = Vec::with_capacity(slot_list.len());
        let mut idle_count = 0;
        let mut active_count = 0;
        for worker_slot in &slot_list {
            let slot_state = worker_slot.read_state();
            let is_idle = slot_state.request_stage <= RequestStage::Accepting;
            if is_idle {
                idle_count += 1;
            } else {
                active_count += 1;
            }
            let request_duration = if is_idle {
                slot_state.request_duration
            } else {
                now.saturating_duration_since(slot_state.accepted_at)
            };
            proc_items.push(ProcSnapshot {
                thread_number: slot_state.thread_number,
                state_name: slot_state.request_stage.get_stage_name(),
                start_epoch: slot_state.start_epoch,
                request_count: slot_state.request_count,
                request_duration: request_duration.as_micros() as u64,
                cpu_percent: if is_idle {
                    compute_cpu_percent(&slot_state)
                } else {
                    0.0
                },
                request_memory: if is_idle {
                    slot_state.request_memory
                } else {
                    0
                },
                request_description: slot_state.request_description,
            });
        }
        let (listen_queue, listen_queue_len) = self
            .listen_queue_reader
            .lock()
            .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner())
            .as_ref()
            .and_then(|queue_reader| queue_reader())
            .unwrap_or((0, 0));
        let mut board_state = self.lock_board();
        board_state.listen_queue_max = board_state.listen_queue_max.max(listen_queue);
        board_state.active_max = board_state.active_max.max(active_count);
        BoardSnapshot {
            pool_name: self.pool_name.clone(),
            process_manager: "static",
            start_epoch: board_state.start_epoch,
            now_epoch: read_epoch_seconds(),
            accepted_count: board_state.accepted_count,
            listen_queue,
            listen_queue_max: board_state.listen_queue_max,
            listen_queue_len,
            idle_count,
            active_count,
            active_max: board_state.active_max,
            max_children_reached: 0,
            slow_count: board_state.slow_count,
            memory_peak: board_state.memory_peak,
            proc_items,
        }
    }

    /// The slow log's monitor: every worker running a request for longer
    /// than `slowlog_timeout` is asked for its trace, once per request
    /// (php-fpm's `fpm_request_check_timed_out()`); `report_slow`
    /// writes the warning.
    pub fn check_slow_requests(
        &self,
        slowlog_timeout: Duration,
        report_slow: &dyn Fn(&SlotState, Duration),
    ) {
        let slot_list: Vec<Arc<WorkerSlot>> = self.lock_slots().clone();
        for worker_slot in slot_list {
            let mut slot_state = worker_slot.lock_state();
            if slot_state.request_stage != RequestStage::Executing {
                continue;
            }
            let running_time = slot_state.accepted_at.elapsed();
            if running_time < slowlog_timeout
                || slot_state.slow_logged_at == Some(slot_state.accepted_at)
            {
                continue;
            }
            slot_state.slow_logged_at = Some(slot_state.accepted_at);
            let slot_copy = slot_state.clone();
            drop(slot_state);
            self.lock_board().slow_count += 1;
            report_slow(&slot_copy, running_time);
            nphp_vm::slow_trace::request_thread_trace(worker_slot.thread_handle);
        }
    }

    /// php-fpm's `fpm_request_check_timed_out()` for
    /// `request_terminate_timeout`: a request running longer than
    /// `terminate_timeout` is reported once and its worker told to end it.
    pub fn check_overdue_requests(
        &self,
        terminate_timeout: Duration,
        report_overdue: &dyn Fn(&SlotState, Duration),
    ) {
        let slot_list: Vec<Arc<WorkerSlot>> = self.lock_slots().clone();
        for worker_slot in slot_list {
            let mut slot_state = worker_slot.lock_state();
            if slot_state.request_stage != RequestStage::Executing {
                continue;
            }
            let running_time = slot_state.accepted_at.elapsed();
            if running_time < terminate_timeout
                || slot_state.terminated_at == Some(slot_state.accepted_at)
            {
                continue;
            }
            slot_state.terminated_at = Some(slot_state.accepted_at);
            let slot_copy = slot_state.clone();
            drop(slot_state);
            report_overdue(&slot_copy, running_time);
            nphp_vm::slow_trace::request_thread_termination(worker_slot.thread_handle);
        }
    }

    fn note_active_count(&self) {
        let active_count = self
            .lock_slots()
            .iter()
            .filter(|worker_slot| worker_slot.lock_state().request_stage > RequestStage::Accepting)
            .count();
        let mut board_state = self.lock_board();
        board_state.active_max = board_state.active_max.max(active_count);
    }

    fn lock_board(&self) -> std::sync::MutexGuard<'_, BoardState> {
        self.board_state
            .lock()
            .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner())
    }

    fn lock_slots(&self) -> std::sync::MutexGuard<'_, Vec<Arc<WorkerSlot>>> {
        self.slot_items
            .lock()
            .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner())
    }
}

/// The scoreboard `fpm_get_status()` reads: the server's, set when it
/// starts.
static CURRENT_SCOREBOARD: Mutex<Option<Arc<ServerScoreboard>>> = Mutex::new(None);

pub fn set_current_scoreboard(server_scoreboard: Option<Arc<ServerScoreboard>>) {
    *CURRENT_SCOREBOARD
        .lock()
        .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner()) = server_scoreboard;
}

pub fn find_current_scoreboard() -> Option<Arc<ServerScoreboard>> {
    CURRENT_SCOREBOARD
        .lock()
        .unwrap_or_else(|poisoned_lock| poisoned_lock.into_inner())
        .clone()
}

/// Seconds since 1970.
pub fn read_epoch_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed_time| elapsed_time.as_secs() as i64)
}

/// The calling thread's CPU time.
pub fn read_thread_cpu_time() -> Duration {
    // SAFETY: clock_gettime() fills the zeroed struct.
    unsafe {
        let mut time_value: libc::timespec = std::mem::zeroed();
        if libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut time_value) != 0 {
            return Duration::ZERO;
        }
        Duration::new(time_value.tv_sec as u64, time_value.tv_nsec as u32)
    }
}

/// The calling thread's id (`gettid()`), the worker's "pid".
pub fn read_thread_number() -> i64 {
    #[cfg(target_os = "linux")]
    // SAFETY: gettid() has no preconditions.
    unsafe {
        libc::gettid() as i64
    }
    #[cfg(not(target_os = "linux"))]
    {
        std::process::id() as i64
    }
}

/// php-fpm's memory figure: the request's peak, in the 2 MiB chunks its
/// memory manager takes from the system (`zend_memory_peak_usage(1)`).
pub fn round_memory_peak(peak_size: usize) -> usize {
    let chunk_size = nphp_ext_api::nphp_runtime::allocation_counter::MEMORY_CHUNK_SIZE;
    peak_size.div_ceil(chunk_size).max(1) * chunk_size
}
