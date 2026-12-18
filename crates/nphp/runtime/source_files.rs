//! The files a script includes, read with Linux's calls: a compiled
//! program has no standard library, and nphp reads as many while a script
//! runs.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// The most bytes a file may have, as in nphp.
const MAX_FILE_SIZE: usize = 64 * 1024 * 1024;

/// A file of Linux's, closed when this goes.
pub struct OpenedFile {
    file_descriptor: i64,
}

impl OpenedFile {
    /// Opens the file at `file_path` to read it.
    pub fn open_file(file_path: &str) -> Result<OpenedFile, String> {
        // O_RDONLY | O_CLOEXEC
        OpenedFile::open_path(file_path, 0o2_000_000)
    }

    /// Opens the file at `file_path`, but not when a link is there.
    pub fn open_unlinked(file_path: &str) -> Option<OpenedFile> {
        // O_RDONLY | O_NOFOLLOW | O_CLOEXEC
        OpenedFile::open_path(file_path, 0o400_000 | 0o2_000_000).ok()
    }

    /// Opens what is at `file_path` only to ask for its path.
    fn open_place(file_path: &str) -> Result<OpenedFile, String> {
        // O_PATH | O_CLOEXEC
        OpenedFile::open_path(file_path, 0o10_000_000 | 0o2_000_000)
    }

    fn open_path(file_path: &str, open_flags: i64) -> Result<OpenedFile, String> {
        let mut path_bytes = Vec::with_capacity(file_path.len() + 1);
        path_bytes.extend_from_slice(file_path.as_bytes());
        if path_bytes.contains(&0) {
            return Err("no such file".to_string());
        }
        path_bytes.push(0);
        // open(path, flags)
        // Safety: the path ends with its only NUL.
        let file_descriptor = unsafe { call_linux(2, path_bytes.as_ptr() as i64, open_flags, 0) };
        if file_descriptor < 0 {
            return Err(describe_error(file_descriptor));
        }
        Ok(OpenedFile { file_descriptor })
    }

    /// The file's path, with every link and `..` followed.
    pub fn find_path(&self) -> Option<String> {
        let mut link_path = String::from("/proc/self/fd/");
        let mut digit_bytes = [0u8; 20];
        let mut digit_count = 0;
        let mut remaining_number = self.file_descriptor;
        // A descriptor is positive and has at most 19 digits: the index stays
        // inside the buffer.
        loop {
            digit_bytes[digit_count] = b'0' + (remaining_number % 10) as u8;
            digit_count += 1;
            remaining_number /= 10;
            if remaining_number == 0 {
                break;
            }
        }
        for &digit_byte in digit_bytes[..digit_count].iter().rev() {
            link_path.push(digit_byte as char);
        }
        link_path.push('\0');
        let mut target_bytes = [0u8; 4096];
        // readlink(link, buffer, size)
        // Safety: the link's path ends with a NUL, and readlink writes at most
        // the buffer's length in it.
        let target_length = unsafe {
            call_linux(
                89,
                link_path.as_ptr() as i64,
                target_bytes.as_mut_ptr() as i64,
                target_bytes.len() as i64,
            )
        };
        if target_length <= 0 || target_length as usize >= target_bytes.len() {
            return None;
        }
        Some(String::from_utf8_lossy(&target_bytes[..target_length as usize]).into_owned())
    }

    /// The file's bytes; the error is the reason, for a message.
    pub fn read_bytes(&self) -> Result<Vec<u8>, String> {
        // fstat: a folder or a device is not read (PHP doesn't); a file or a
        // pipe is.
        let mut stat_bytes = [0u64; 18];
        // Safety: the buffer is 144 bytes, the size of Linux's `struct stat` on
        // x86-64.
        let stat_result =
            unsafe { call_linux(5, self.file_descriptor, stat_bytes.as_mut_ptr() as i64, 0) };
        // st_mode, at offset 24 (a fixed index inside the buffer).
        let file_mode = stat_bytes[3] as u32 & 0o170_000;
        if stat_result == 0 && file_mode != 0o100_000 && file_mode != 0o010_000 {
            return Err(match file_mode {
                0o040_000 => "it is a folder",
                _ => "it is not a file",
            }
            .to_string());
        }
        // A file is as long as Linux says (st_size, at offset 48): one read
        // gets all of it, and its end.
        let file_size = match stat_result {
            0 if file_mode == 0o100_000 => stat_bytes[6] as usize,
            _ => 0,
        };
        self.read_sized(file_size)
    }

    /// The bytes of a file that had `file_size` a moment ago (0 when that
    /// isn't known).
    fn read_sized(&self, file_size: usize) -> Result<Vec<u8>, String> {
        let mut file_bytes: Vec<u8> = Vec::new();
        let read_result = loop {
            if file_bytes.len() > MAX_FILE_SIZE {
                break Err("the file is larger than 64 MiB".to_string());
            }
            // One byte more than the file has, to find its end; a pipe, or a
            // file that grows, is read on.
            file_bytes.reserve(match file_size {
                1..=MAX_FILE_SIZE if file_bytes.is_empty() => file_size + 1,
                _ => 64 * 1024,
            });
            let spare_size = file_bytes.capacity() - file_bytes.len();
            // Safety: the pointer is the vector's spare room after its length,
            // `spare_size` bytes reserve made.
            let read_count = unsafe {
                call_linux(
                    0,
                    self.file_descriptor,
                    file_bytes.as_mut_ptr().add(file_bytes.len()) as i64,
                    spare_size as i64,
                )
            };
            match read_count {
                0 => break Ok(()),
                -4 => continue, // EINTR
                read_count if read_count < 0 => break Err(describe_error(read_count)),
                // Safety: read wrote `read_count` bytes, at most the spare room,
                // after the length.
                read_count => {
                    unsafe { file_bytes.set_len(file_bytes.len() + read_count as usize) };
                    if file_bytes.len() == file_size
                        && file_size <= MAX_FILE_SIZE
                        && (read_count as usize) < spare_size
                    {
                        break Ok(());
                    }
                }
            }
        };
        read_result.map(|()| file_bytes)
    }
}

impl Drop for OpenedFile {
    fn drop(&mut self) {
        // Safety: the descriptor is the one open gave, and only this has it.
        unsafe { call_linux(3, self.file_descriptor, 0, 0) };
    }
}

/// A file's bytes; the error is the reason, for a message.
pub fn read_file_bytes(file_path: &str) -> Result<Vec<u8>, String> {
    OpenedFile::open_file(file_path)?.read_bytes()
}

/// What tells a file from any other, and from itself once it is written
/// again. A program can set a file's own time of change, never the time
/// Linux keeps for itself (`changed_time`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileStamp {
    device_number: u64,
    file_number: u64,
    file_size: u64,
    written_time: [u64; 2],
    changed_time: [u64; 2],
}

/// How many seconds a file must be left alone before its stamp says that
/// it is the same: a file system may keep its times in steps of up to two
/// seconds, so two writes in one step leave the same stamp.
const SETTLED_SECONDS: u64 = 2;

impl FileStamp {
    /// The stamp of the file at `path_bytes`, which end with their only
    /// NUL; `None` when it is not there, or not a file (a pipe gives its
    /// bytes once).
    fn find_stamp(path_bytes: &[u8]) -> Option<FileStamp> {
        let mut stat_bytes = [0u64; 18];
        // stat(path, buffer)
        // Safety: the path ends with a NUL, and the buffer is 144 bytes,
        // the size of Linux's `struct stat` on x86-64.
        let stat_result = unsafe {
            call_linux(
                4,
                path_bytes.as_ptr() as i64,
                stat_bytes.as_mut_ptr() as i64,
                0,
            )
        };
        // st_mode is at offset 24: a file.
        if stat_result != 0 || stat_bytes[3] as u32 & 0o170_000 != 0o100_000 {
            return None;
        }
        Some(FileStamp {
            device_number: stat_bytes[0],
            file_number: stat_bytes[1],
            file_size: stat_bytes[6],
            written_time: [stat_bytes[11], stat_bytes[12]],
            changed_time: [stat_bytes[13], stat_bytes[14]],
        })
    }

    /// Whether the file was left alone long enough at `file_second`
    /// ([`read_file_second`]), or at any time after it.
    fn is_settled(&self, file_second: u64) -> bool {
        self.changed_time[0].saturating_add(SETTLED_SECONDS) < file_second
    }
}

/// The seconds of the clock that files' times come from.
pub fn read_file_second() -> u64 {
    let mut clock_value = [0u64; 2];
    // clock_gettime(CLOCK_REALTIME_COARSE, value)
    // Safety: the value is 16 bytes, the size of `struct timespec`.
    unsafe { call_linux(228, 5, clock_value.as_mut_ptr() as i64, 0) };
    clock_value[0]
}

/// A file that was read before the script started, and what says at each
/// include that it is still the same.
#[derive(Debug, Clone, PartialEq)]
pub struct FileCheck {
    /// The file's path, with a NUL after it.
    path_bytes: Vec<u8>,
    file_stamp: FileStamp,
    /// What was read, for a file that changed just before: its stamp
    /// can't be trusted yet, so its bytes are compared.
    kept_bytes: Option<Vec<u8>>,
}

impl FileCheck {
    /// Reads the file at `file_path`, which `open_file` opens; `None` when
    /// it can't be read, or is not a file. `file_second` is
    /// [`read_file_second`]'s, from now or from before.
    pub fn read_file(
        file_path: &str,
        file_second: u64,
        open_file: impl FnOnce() -> Option<OpenedFile>,
    ) -> Option<(FileCheck, Vec<u8>)> {
        if file_path.as_bytes().contains(&0) {
            return None;
        }
        let mut path_bytes = Vec::with_capacity(file_path.len() + 1);
        path_bytes.extend_from_slice(file_path.as_bytes());
        path_bytes.push(0);
        // The stamp comes first: a file written after it has another.
        let file_stamp = FileStamp::find_stamp(&path_bytes)?;
        let file_bytes = open_file()?
            .read_sized(file_stamp.file_size as usize)
            .ok()?;
        let kept_bytes = (!file_stamp.is_settled(file_second)).then(|| file_bytes.clone());
        Some((
            FileCheck {
                path_bytes,
                file_stamp,
                kept_bytes,
            },
            file_bytes,
        ))
    }

    /// Whether the file at `file_path`, the path it was read at, still has
    /// what was read.
    pub fn is_unchanged(&mut self, file_path: &str) -> bool {
        let Some(file_stamp) = FileStamp::find_stamp(&self.path_bytes) else {
            return false;
        };
        let Some(kept_bytes) = &self.kept_bytes else {
            return file_stamp == self.file_stamp;
        };
        if read_file_bytes(file_path).as_ref() != Ok(kept_bytes) {
            return false;
        }
        if file_stamp.is_settled(read_file_second()) {
            self.file_stamp = file_stamp;
            self.kept_bytes = None;
        }
        true
    }
}

/// A file's path with every link and `..` followed (what Linux says the
/// open file is); `None` when it can't be opened.
pub fn follow_path(file_path: &str) -> Option<String> {
    OpenedFile::open_place(file_path).ok()?.find_path()
}

/// How far the processor's counter goes before Linux is asked for the
/// time again: less than a third of a second at 1 GHz or more.
const CLOCK_STEP_COUNT: u64 = 1 << 28;

/// When Linux was asked for the time last.
#[derive(Debug, Clone, Copy)]
pub struct ClockLook {
    counter_value: u64,
    clock_second: u64,
}

/// The seconds of a clock that only goes forward, at most a moment old: a
/// loop of includes asks Linux for them a few times a second.
pub fn read_current_second(last_look: &mut Option<ClockLook>) -> u64 {
    // Safety: every x86-64 processor has the counter.
    let counter_value = unsafe { core::arch::x86_64::_rdtsc() };
    if let Some(clock_look) = last_look
        && counter_value.wrapping_sub(clock_look.counter_value) < CLOCK_STEP_COUNT
    {
        return clock_look.clock_second;
    }
    let mut clock_value = [0i64; 2];
    // clock_gettime(CLOCK_MONOTONIC_COARSE, value)
    // Safety: the value is 16 bytes, the size of `struct timespec`.
    unsafe { call_linux(228, 6, clock_value.as_mut_ptr() as i64, 0) };
    let clock_second = clock_value[0] as u64;
    *last_look = Some(ClockLook {
        counter_value,
        clock_second,
    });
    clock_second
}

/// The reason for an error number, as nphp words it.
fn describe_error(error_number: i64) -> String {
    match error_number {
        -2 => "no such file",
        -13 => "permission denied",
        -21 => "it is a folder",
        -36 => "the path is too long",
        _ => "it can't be read",
    }
    .to_string()
}

/// A Linux call with up to three arguments.
///
/// # Safety
/// The arguments are right for the call.
unsafe fn call_linux(
    call_number: i64,
    first_value: i64,
    second_value: i64,
    third_value: i64,
) -> i64 {
    let call_result;
    // Safety: the syscall instruction changes only rax, rcx and r11, which
    // are marked, and doesn't touch the stack; what the call reads and writes
    // is its caller's contract.
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") call_number => call_result,
            in("rdi") first_value,
            in("rsi") second_value,
            in("rdx") third_value,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack),
        );
    }
    call_result
}
