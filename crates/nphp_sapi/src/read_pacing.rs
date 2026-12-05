//! How long a client may take to send a request: nphp's defence against
//! slow clients (slowloris), for `nphp serve` and for `nphp fpm`'s
//! FastCGI socket.
//!
//! A request is read in three phases:
//!
//! - **idle**: waiting for its first byte (a new connection, or a kept
//!   one between requests), for at most `idle_timeout` (none: forever);
//! - **head**: from the first byte, the whole head (HTTP's request line
//!   and headers, FastCGI's `FCGI_BEGIN_REQUEST` and `FCGI_PARAMS`) must
//!   arrive within `head_timeout`, however it is trickled;
//! - **body**: the body has `body_timeout`, plus one second for every
//!   [`MIN_BODY_RATE`] bytes that arrived (Apache's `mod_reqtimeout`
//!   `MinRate`), so a large upload over a slow link goes on while a client
//!   that sends a byte now and then is cut.
//!
//! The deadline is applied as the socket's read timeout before every
//! read, so a blocked read never waits past it; a read past it fails with
//! `TimedOut`.

use std::borrow::BorrowMut;
use std::io::{BufReader, Read, Write};
use std::time::{Duration, Instant};

use crate::worker_pool::ConnectionStream;

/// The slowest a body may arrive, in bytes per second, once its first
/// `body_timeout` has passed (Apache's `mod_reqtimeout` default).
pub const MIN_BODY_RATE: u64 = 500;

/// The phases of reading a request: a front end tells the reader where
/// it is, so the right deadline applies. Readers without a clock (the
/// tests' byte slices) ignore it.
pub trait ReadPacing {
    /// The request's first byte arrived: its head must arrive within the
    /// head timeout.
    fn begin_head_phase(&mut self) {}

    /// The head was read: the body must keep arriving.
    fn begin_body_phase(&mut self) {}
}

impl ReadPacing for &[u8] {}

impl<InnerType: ReadPacing + Read> ReadPacing for BufReader<InnerType> {
    fn begin_head_phase(&mut self) {
        self.get_mut().begin_head_phase();
    }

    fn begin_body_phase(&mut self) {
        self.get_mut().begin_body_phase();
    }
}

/// The timeouts of the three phases.
#[derive(Debug, Clone, Copy)]
pub struct PacingSetting {
    pub idle_timeout: Option<Duration>,
    pub head_timeout: Duration,
    pub body_timeout: Duration,
}

/// Where a request's reading is, with its deadline.
#[derive(Debug, Clone, Copy)]
enum ReadPhase {
    IdleWait,
    HeadReading {
        head_deadline: Instant,
    },
    BodyReading {
        body_start: Instant,
        received_size: u64,
    },
}

/// A connection read with [`PacingSetting`]'s deadlines.
pub struct PacedStream<StreamType: BorrowMut<ConnectionStream>> {
    pub connection_stream: StreamType,
    pub pacing_setting: PacingSetting,
    read_phase: ReadPhase,
}

impl<StreamType: BorrowMut<ConnectionStream>> PacedStream<StreamType> {
    pub fn create_stream(connection_stream: StreamType, pacing_setting: PacingSetting) -> Self {
        Self {
            connection_stream,
            pacing_setting,
            read_phase: ReadPhase::IdleWait,
        }
    }

    /// Back to waiting for the next request (with this idle timeout).
    pub fn begin_idle_phase(&mut self, idle_timeout: Option<Duration>) {
        self.pacing_setting.idle_timeout = idle_timeout;
        self.read_phase = ReadPhase::IdleWait;
    }

    /// The time the next read may wait; `Err` when the deadline passed.
    fn find_read_timeout(&self) -> std::io::Result<Option<Duration>> {
        let deadline_time = match self.read_phase {
            ReadPhase::IdleWait => return Ok(self.pacing_setting.idle_timeout),
            ReadPhase::HeadReading { head_deadline } => head_deadline,
            ReadPhase::BodyReading {
                body_start,
                received_size,
            } => {
                body_start
                    + self.pacing_setting.body_timeout
                    + Duration::from_secs(received_size / MIN_BODY_RATE)
            }
        };
        let now_time = Instant::now();
        if now_time >= deadline_time {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        Ok(Some(
            (deadline_time - now_time).max(Duration::from_millis(1)),
        ))
    }
}

impl<StreamType: BorrowMut<ConnectionStream>> ReadPacing for PacedStream<StreamType> {
    fn begin_head_phase(&mut self) {
        if matches!(self.read_phase, ReadPhase::IdleWait) {
            self.read_phase = ReadPhase::HeadReading {
                head_deadline: Instant::now() + self.pacing_setting.head_timeout,
            };
        }
    }

    fn begin_body_phase(&mut self) {
        self.read_phase = ReadPhase::BodyReading {
            body_start: Instant::now(),
            received_size: 0,
        };
    }
}

impl<StreamType: BorrowMut<ConnectionStream>> Read for PacedStream<StreamType> {
    fn read(&mut self, read_buffer: &mut [u8]) -> std::io::Result<usize> {
        let read_timeout = self.find_read_timeout()?;
        let connection_stream = self.connection_stream.borrow_mut();
        connection_stream.set_read_timeout(read_timeout);
        let read_size = connection_stream.read(read_buffer)?;
        if let ReadPhase::BodyReading { received_size, .. } = &mut self.read_phase {
            *received_size += read_size as u64;
        }
        Ok(read_size)
    }
}

impl<StreamType: BorrowMut<ConnectionStream>> Write for PacedStream<StreamType> {
    fn write(&mut self, write_bytes: &[u8]) -> std::io::Result<usize> {
        self.connection_stream.borrow_mut().write(write_bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.connection_stream.borrow_mut().flush()
    }
}

/// Whether a read failed because the client was too slow.
pub fn is_timeout_error(read_error: &std::io::Error) -> bool {
    matches!(
        read_error.kind(),
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
    )
}
