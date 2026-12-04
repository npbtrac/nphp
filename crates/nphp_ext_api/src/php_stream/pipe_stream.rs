//! Streams over a descriptor of the process: the pipes `proc_open()`
//! gives (php-src's `php_stream_fopen_from_fd()`) and `popen()`'s stream
//! (`php_stream_fopen_from_pipe()`), both php-src's "STDIO" streams of
//! `plain_wrapper.c`. They read and write the descriptor directly (php-src
//! reads a pipe's descriptor too, not its `FILE*`), one `read(2)` per
//! read, can't seek, and a non-blocking descriptor reads as empty.
//!
//! A `popen()` stream also owns its child: closing it waits for the child
//! (php-src's `pclose(3)`), and the exit status is what `pclose()` gives.

use std::cell::{Cell, RefCell};
use std::io;

use nphp_runtime::ResourceHandle;

use super::{
    PhpStream, StreamBackend, StreamNotice, StreamShape, describe_io_error,
    register_stream_resource, report_read_failure,
};
use crate::{DiagnosticLevel, NativeContext};

/// php-src's `php_stdio_stream_data` for a descriptor.
pub(super) struct DescriptorPipe {
    pub(super) file_descriptor: i32,
    /// `popen()`'s child, waited for when the stream closes.
    child_process: Option<libc::pid_t>,
}

thread_local! {
    /// php-src's `FG(pclose_ret)`: what closing a stream gave last.
    static LAST_CLOSE_STATUS: Cell<i64> = const { Cell::new(0) };
    /// glibc's `proc_file_chain`: the descriptors of the open `popen()`
    /// streams, which a later `popen()` child closes.
    static OPEN_POPEN_DESCRIPTORS: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
}

impl Drop for DescriptorPipe {
    fn drop(&mut self) {
        if self.child_process.is_some() {
            let _ = OPEN_POPEN_DESCRIPTORS.try_with(|open_descriptors| {
                open_descriptors
                    .borrow_mut()
                    .retain(|open_descriptor| *open_descriptor != self.file_descriptor)
            });
        }
        // SAFETY: the stream owns the descriptor.
        unsafe { libc::close(self.file_descriptor) };
        if let Some(child_process) = self.child_process {
            let close_status = wait_for_child(child_process);
            let _ = LAST_CLOSE_STATUS.try_with(|last_status| last_status.set(close_status));
        }
    }
}

impl DescriptorPipe {
    /// `read(2)` as php-src's `php_stdiop_read()` does it: interrupted
    /// once, it tries again; a read that would block reads nothing.
    pub(super) fn read_descriptor(
        &self,
        read_buffer: &mut [u8],
        is_eof: &mut bool,
        notice_items: &mut Vec<StreamNotice>,
    ) -> Option<usize> {
        let mut read_count = read_raw_descriptor(self.file_descriptor, read_buffer);
        if read_count < 0 && io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
            read_count = read_raw_descriptor(self.file_descriptor, read_buffer);
        }
        if read_count < 0 {
            let io_error = io::Error::last_os_error();
            return match io_error.raw_os_error() {
                Some(libc::EAGAIN) => Some(0),
                Some(libc::EINTR) => None,
                error_number => {
                    report_read_failure(read_buffer.len(), &io_error, notice_items);
                    if error_number != Some(libc::EBADF) {
                        *is_eof = true;
                    }
                    None
                }
            };
        }
        if read_count == 0 {
            *is_eof = true;
        }
        Some(read_count as usize)
    }

    /// `write(2)` as php-src's `php_stdiop_write()` does it: a write that
    /// would block writes nothing.
    pub(super) fn write_descriptor(
        &self,
        written_bytes: &[u8],
        notice_items: &mut Vec<StreamNotice>,
    ) -> Option<usize> {
        // SAFETY: writes from the slice, within its length.
        let written_count = unsafe {
            libc::write(
                self.file_descriptor,
                written_bytes.as_ptr().cast(),
                written_bytes.len(),
            )
        };
        if written_count >= 0 {
            return Some(written_count as usize);
        }
        let io_error = io::Error::last_os_error();
        match io_error.raw_os_error() {
            Some(libc::EAGAIN) => Some(0),
            Some(libc::EINTR) => None,
            error_number => {
                notice_items.push(StreamNotice {
                    diagnostic_level: DiagnosticLevel::Notice,
                    notice_text: format!(
                        "Write of {} bytes failed with errno={} {}",
                        written_bytes.len(),
                        error_number.unwrap_or(0),
                        describe_io_error(&io_error)
                    ),
                });
                None
            }
        }
    }

    /// `stream_set_blocking()`: `O_NONBLOCK` on the descriptor.
    pub(super) fn set_descriptor_blocking(&self, is_blocking: bool) -> bool {
        // SAFETY: fcntl only reads and changes the descriptor's flags.
        unsafe {
            let mut status_flags = libc::fcntl(self.file_descriptor, libc::F_GETFL, 0);
            if status_flags == -1 {
                return false;
            }
            if is_blocking {
                status_flags &= !libc::O_NONBLOCK;
            } else {
                status_flags |= libc::O_NONBLOCK;
            }
            libc::fcntl(self.file_descriptor, libc::F_SETFL, status_flags) != -1
        }
    }
}

/// A stream over a descriptor the stream then owns: a `proc_open()` pipe
/// (`child_process` is `None`) or `popen()`'s pipe to its child. Its
/// stream type is "STDIO", or "generic_socket" for a `proc_open()` socket
/// pair.
pub fn create_pipe_stream(
    file_descriptor: i32,
    mode_text: &[u8],
    child_process: Option<i32>,
    stream_type: &'static str,
) -> ResourceHandle {
    let php_stream = PhpStream::create_stream(
        StreamBackend::DescriptorPipe(DescriptorPipe {
            file_descriptor,
            child_process,
        }),
        StreamShape {
            mode_text: mode_text.to_vec(),
            wrapper_type: None,
            stream_type,
            uri_text: None,
        },
    );
    // php-src's `php_stream_fopen_from_pipe()` leaves the position at 0
    // (it moves with reads and writes, as for any stream); a descriptor's
    // stream that can't seek starts at -1.
    if child_process.is_some() {
        php_stream.stream_state.borrow_mut().stream_position = 0;
        OPEN_POPEN_DESCRIPTORS
            .with(|open_descriptors| open_descriptors.borrow_mut().push(file_descriptor));
    }
    register_stream_resource(php_stream)
}

/// A stream over a connected or listening socket the stream then owns
/// (php-src's `php_stream_sock_ops`): it reads and writes the socket as
/// a pipe's stream does, with the transport's stream type
/// (`tcp_socket/ssl`, `udp_socket`, `unix_socket`) and the name it was
/// opened by as its `uri`.
pub fn create_socket_stream(
    file_descriptor: i32,
    stream_type: &'static str,
    uri_text: Option<Vec<u8>>,
) -> ResourceHandle {
    let php_stream = PhpStream::create_stream(
        StreamBackend::DescriptorPipe(DescriptorPipe {
            file_descriptor,
            child_process: None,
        }),
        StreamShape {
            mode_text: b"r+".to_vec(),
            wrapper_type: None,
            stream_type,
            uri_text,
        },
    );
    register_stream_resource(php_stream)
}

/// `pclose()` (php-src's `zend_list_close()` with `FG(pclose_wait)`):
/// closes the stream and gives what closing it gave, the child's exit
/// status for a `popen()` stream, 0 for others.
pub fn close_pipe_stream(
    native_context: &mut dyn NativeContext,
    resource_handle: &ResourceHandle,
) -> i64 {
    LAST_CLOSE_STATUS.with(|last_status| last_status.set(0));
    // Closing drops the backend, which waits for a `popen()` child.
    super::close_stream_resource(native_context, resource_handle);
    LAST_CLOSE_STATUS.with(Cell::get)
}

/// The descriptors of the open `popen()` streams, which a new `popen()`
/// child must not keep (POSIX's rule for `popen()`).
pub fn collect_popen_descriptors() -> Vec<i32> {
    OPEN_POPEN_DESCRIPTORS.with(|open_descriptors| open_descriptors.borrow().clone())
}

/// What a wait status means to PHP: the exit code of a child that exited,
/// the raw status otherwise (php-src's `WIFEXITED()`/`WEXITSTATUS()`).
pub fn convert_wait_status(wait_status: i32) -> i64 {
    if libc::WIFEXITED(wait_status) {
        i64::from(libc::WEXITSTATUS(wait_status))
    } else {
        i64::from(wait_status)
    }
}

/// glibc's `pclose()`: waits for the child; -1 when it can't.
fn wait_for_child(child_process: libc::pid_t) -> i64 {
    let mut wait_status = 0;
    loop {
        // SAFETY: waitpid fills the status of our own child.
        let waited_process = unsafe { libc::waitpid(child_process, &mut wait_status, 0) };
        if waited_process == -1 && io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
            continue;
        }
        if waited_process <= 0 {
            return -1;
        }
        return convert_wait_status(wait_status);
    }
}

fn read_raw_descriptor(file_descriptor: i32, read_buffer: &mut [u8]) -> isize {
    // SAFETY: reads into the buffer, within its length.
    unsafe {
        libc::read(
            file_descriptor,
            read_buffer.as_mut_ptr().cast(),
            read_buffer.len(),
        )
    }
}
