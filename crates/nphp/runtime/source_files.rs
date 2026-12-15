//! The files the code `eval` runs includes, read with Linux's calls: a
//! compiled program has no standard library.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// The most bytes a file may have, as in nphp.
const MAX_FILE_SIZE: usize = 64 * 1024 * 1024;

/// A file's bytes; the error is the reason, for a message.
pub fn read_file_bytes(file_path: &str) -> Result<Vec<u8>, String> {
    let mut path_bytes = Vec::with_capacity(file_path.len() + 1);
    path_bytes.extend_from_slice(file_path.as_bytes());
    if path_bytes.contains(&0) {
        return Err("no such file".to_string());
    }
    path_bytes.push(0);
    // open(path, O_RDONLY | O_CLOEXEC)
    // Safety: the path ends with its only NUL.
    let file_descriptor = unsafe { call_linux(2, path_bytes.as_ptr() as i64, 0o2_000_000, 0) };
    if file_descriptor < 0 {
        return Err(describe_error(file_descriptor));
    }
    // fstat: a folder or a device is not read (PHP doesn't); a file or a
    // pipe is.
    let mut stat_bytes = [0u64; 18];
    // Safety: the buffer is 144 bytes, the size of Linux's `struct stat` on
    // x86-64.
    let stat_result =
        unsafe { call_linux(5, file_descriptor, stat_bytes.as_mut_ptr() as i64, 0) };
    // st_mode, at offset 24 (a fixed index inside the buffer).
    let file_mode = stat_bytes[3] as u32 & 0o170_000;
    if stat_result == 0 && file_mode != 0o100_000 && file_mode != 0o010_000 {
        // Safety: the descriptor is the one open gave.
        unsafe { call_linux(3, file_descriptor, 0, 0) };
        return Err(match file_mode {
            0o040_000 => "it is a folder",
            _ => "it is not a file",
        }
        .to_string());
    }
    let mut file_bytes: Vec<u8> = Vec::new();
    let read_result = loop {
        if file_bytes.len() > MAX_FILE_SIZE {
            break Err("the file is larger than 64 MiB".to_string());
        }
        file_bytes.reserve(64 * 1024);
        let spare_size = file_bytes.capacity() - file_bytes.len();
        // Safety: the pointer is the vector's spare room after its length,
        // `spare_size` bytes reserve made.
        let read_count = unsafe {
            call_linux(
                0,
                file_descriptor,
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
            read_count => unsafe { file_bytes.set_len(file_bytes.len() + read_count as usize) },
        }
    };
    // Safety: the descriptor is the one open gave.
    unsafe { call_linux(3, file_descriptor, 0, 0) };
    read_result.map(|()| file_bytes)
}

/// A file's path with every link and `..` followed (what Linux says the
/// open file is); its own path when it can't be opened.
pub fn find_canonical_path(file_path: &str) -> String {
    let mut path_bytes = Vec::with_capacity(file_path.len() + 1);
    path_bytes.extend_from_slice(file_path.as_bytes());
    if path_bytes.contains(&0) {
        return file_path.to_string();
    }
    path_bytes.push(0);
    // open(path, O_PATH | O_CLOEXEC)
    // Safety: the path ends with its only NUL.
    let file_descriptor =
        unsafe { call_linux(2, path_bytes.as_ptr() as i64, 0o10_000_000 | 0o2_000_000, 0) };
    if file_descriptor < 0 {
        return file_path.to_string();
    }
    let mut link_path = String::from("/proc/self/fd/");
    let mut digit_bytes = [0u8; 20];
    let mut digit_count = 0;
    let mut remaining_number = file_descriptor;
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
    // Safety: the descriptor is the one open gave.
    unsafe { call_linux(3, file_descriptor, 0, 0) };
    if target_length <= 0 || target_length as usize >= target_bytes.len() {
        return file_path.to_string();
    }
    String::from_utf8_lossy(&target_bytes[..target_length as usize]).into_owned()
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
unsafe fn call_linux(call_number: i64, first_value: i64, second_value: i64, third_value: i64) -> i64 {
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
