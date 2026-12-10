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
    let file_descriptor = unsafe { call_linux(2, path_bytes.as_ptr() as i64, 0o2_000_000, 0) };
    if file_descriptor < 0 {
        return Err(describe_error(file_descriptor));
    }
    let mut file_bytes: Vec<u8> = Vec::new();
    let read_result = loop {
        if file_bytes.len() > MAX_FILE_SIZE {
            break Err("the file is larger than 64 MiB".to_string());
        }
        file_bytes.reserve(64 * 1024);
        let spare_size = file_bytes.capacity() - file_bytes.len();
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
            read_count => unsafe { file_bytes.set_len(file_bytes.len() + read_count as usize) },
        }
    };
    unsafe { call_linux(3, file_descriptor, 0, 0) };
    read_result.map(|()| file_bytes)
}

/// The reason for an error number, as nphp words it.
fn describe_error(error_number: i64) -> String {
    match error_number {
        -2 => "no such file",
        -13 => "permission denied",
        -21 => "it is a folder",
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
