//! Where the site is when a compiled program runs (epic 16, story 1).
//! A program keeps, for each file compiled into it, only the part of
//! its path below the site's root; it finds the root once, when it
//! starts, and `__FILE__`, `__DIR__` and the paths in its messages are
//! that root and the compiled part.

use crate::native_layout::{
    NULL_TAG, ROOT_ADDRESS_ADDRESS, ROOT_BUFFER_SIZE, ROOT_LENGTH_ADDRESS, STATIC_COUNT, TEXT_TAG,
};
use crate::text_heap::{allocate_text, find_text_bytes};
use crate::value_cells::{ValueCell, find_heap_state};

/// The site's root: the folder given with `--root`, which the program
/// took when it started, or the folder its file is in, found the first
/// time a path asks for it (a program that asks for none never touches
/// the page the root is kept in).
pub fn read_site_root() -> &'static [u8] {
    unsafe {
        let root_address = *(ROOT_ADDRESS_ADDRESS as *const u64);
        if root_address == 0 {
            return b"/";
        }
        let mut root_length = *(ROOT_LENGTH_ADDRESS as *const u64);
        if root_length == 0 {
            let root_bytes = core::slice::from_raw_parts_mut(
                root_address as *mut u8,
                ROOT_BUFFER_SIZE as usize,
            );
            root_length = find_program_folder(root_bytes) as u64;
            *(ROOT_LENGTH_ADDRESS as *mut u64) = root_length;
        }
        core::slice::from_raw_parts(root_address as *const u8, root_length as usize)
    }
}

/// The folder the program file is in, with every link followed
/// (`/proc/self/exe`), written in `root_bytes`; its length. Without
/// `/proc`, the working folder.
fn find_program_folder(root_bytes: &mut [u8]) -> usize {
    let link_length = unsafe {
        call_linux(
            89, // readlink
            c"/proc/self/exe".as_ptr() as i64,
            root_bytes.as_mut_ptr() as i64,
            root_bytes.len() as i64,
        )
    };
    if link_length > 0 && (link_length as usize) < root_bytes.len() {
        return match root_bytes[..link_length as usize]
            .iter()
            .rposition(|&path_byte| path_byte == b'/')
        {
            Some(0) | None => 1,
            Some(slash_offset) => slash_offset,
        };
    }
    let folder_length =
        unsafe { call_linux(79, root_bytes.as_mut_ptr() as i64, root_bytes.len() as i64, 0) };
    if folder_length > 1 {
        (folder_length - 1) as usize
    } else {
        root_bytes[0] = b'/';
        1
    }
}

/// The full path of a compiled file's part below the root: the root and
/// the part, the root alone for an empty part, and the part alone when
/// it is a full path (a file compiled in from outside the root).
pub fn visit_site_path(path_part: &[u8], mut visit_piece: impl FnMut(&[u8])) {
    if path_part.first() == Some(&b'/') {
        visit_piece(path_part);
        return;
    }
    let site_root = read_site_root();
    visit_piece(site_root);
    if !path_part.is_empty() {
        if site_root != b"/" {
            visit_piece(b"/");
        }
        visit_piece(path_part);
    }
}

/// Makes the texts of the script's `__FILE__` and `__DIR__`, once, when
/// the program starts: each is the root and a part of `place_table`
/// (how many, 4 unused bytes, then for each where its bytes are from the
/// table's start and their length; the bytes follow), a string the
/// program never frees, put in its cell of `place_cells`.
///
/// # Safety
/// The table is the program's; `place_cells` has a cell for each part.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_make_place_texts(place_table: *const u8, place_cells: *mut ValueCell) {
    let read_number = |byte_offset: usize| unsafe {
        core::ptr::read_unaligned(place_table.add(byte_offset) as *const u32)
    } as usize;
    for place_index in 0..read_number(0) {
        let entry_offset = 8 + 8 * place_index;
        let path_part = unsafe {
            core::slice::from_raw_parts(
                place_table.add(read_number(entry_offset)),
                read_number(entry_offset + 4),
            )
        };
        let mut text_length = 0;
        visit_site_path(path_part, |path_piece| text_length += path_piece.len());
        let place_cell = unsafe { &mut *place_cells.add(place_index) };
        let text_block = unsafe { allocate_text(find_heap_state(), text_length as u64) };
        if text_block.is_null() {
            place_cell.cell_tag = u64::from(NULL_TAG);
            continue;
        }
        let mut written_length = 0;
        unsafe {
            let text_bytes = find_text_bytes(text_block);
            visit_site_path(path_part, |path_piece| {
                core::ptr::copy_nonoverlapping(
                    path_piece.as_ptr(),
                    text_bytes.add(written_length),
                    path_piece.len(),
                );
                written_length += path_piece.len();
            });
            (*text_block).reference_count = STATIC_COUNT;
        }
        place_cell.cell_payload = text_block as u64;
        place_cell.cell_tag = u64::from(TEXT_TAG);
    }
}

/// Takes the site's root when the program starts: the folder given with
/// `--root <folder>` (its path with every link followed), taken out of
/// the program's arguments; without it, the folder the program file is
/// in, found when a path first asks for it ([`read_site_root`]). `stack_top` points at argc, then argv.
/// Gives how many bytes the arguments moved up (0, or 16 when `--root`
/// was taken out). A root that can't be used ends the program with
/// exit code 2.
///
/// # Safety
/// `stack_top` is the stack the program started with; `root_buffer` has
/// [`ROOT_BUFFER_SIZE`] bytes of the program's memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_find_site_root(stack_top: *mut u64, root_buffer: *mut u8) -> u64 {
    let root_bytes =
        unsafe { core::slice::from_raw_parts_mut(root_buffer, ROOT_BUFFER_SIZE as usize) };
    let argument_count = unsafe { *stack_top };
    let first_argument = if argument_count >= 2 {
        unsafe { *stack_top.add(2) as *const u8 }
    } else {
        core::ptr::null()
    };
    let mut moved_size = 0;
    let root_length = if !first_argument.is_null()
        && unsafe { read_text_until_nul(first_argument) } == b"--root"
    {
        if argument_count < 3 {
            stop_with_message(&[b"usage: program [--root folder] [--http [host:]port | --fastcgi [host:]port]\n"]);
        }
        let folder_argument = unsafe { *stack_top.add(3) as *const u8 };
        let folder_path = unsafe { read_text_until_nul(folder_argument) };
        let Some(root_length) = find_folder_target(folder_argument, root_bytes) else {
            stop_with_message(&[b"the program's root is not a folder it can open: ", folder_path, b"\n"]);
        };
        // argc - 2 and argv[0] move up over "--root" and its folder.
        unsafe {
            *stack_top.add(3) = *stack_top.add(1);
            *stack_top.add(2) = argument_count - 2;
        }
        moved_size = 16;
        root_length
    } else {
        // Found the first time a path asks for it.
        0
    };
    unsafe {
        *(ROOT_ADDRESS_ADDRESS as *mut u64) = root_buffer as u64;
        *(ROOT_LENGTH_ADDRESS as *mut u64) = root_length as u64;
    }
    moved_size
}

/// The path of the folder `folder_path` names, with every link followed,
/// written in `target_bytes`; its length, or `None` when it is not a
/// folder that can be opened.
fn find_folder_target(folder_path: *const u8, target_bytes: &mut [u8]) -> Option<usize> {
    // open(path, O_PATH | O_DIRECTORY | O_CLOEXEC)
    let file_descriptor =
        unsafe { call_linux(2, folder_path as i64, 0o10_000_000 | 0o200_000 | 0o2_000_000, 0) };
    if file_descriptor < 0 {
        return None;
    }
    let mut link_path = *b"/proc/self/fd/\0\0\0\0\0\0\0\0\0\0\0\0";
    let mut digit_bytes = [0u8; 12];
    let mut digit_count = 0;
    let mut remaining_number = file_descriptor;
    loop {
        digit_bytes[digit_count] = b'0' + (remaining_number % 10) as u8;
        digit_count += 1;
        remaining_number /= 10;
        if remaining_number == 0 || digit_count == digit_bytes.len() - 1 {
            break;
        }
    }
    for (digit_offset, &digit_byte) in digit_bytes[..digit_count].iter().rev().enumerate() {
        link_path[14 + digit_offset] = digit_byte;
    }
    let target_length = unsafe {
        call_linux(
            89,
            link_path.as_ptr() as i64,
            target_bytes.as_mut_ptr() as i64,
            target_bytes.len() as i64,
        )
    };
    unsafe { call_linux(3, file_descriptor, 0, 0) };
    (target_length > 0 && (target_length as usize) < target_bytes.len())
        .then_some(target_length as usize)
}

/// The bytes of a C string, without its NUL.
///
/// # Safety
/// `text_start` ends with a NUL.
unsafe fn read_text_until_nul(text_start: *const u8) -> &'static [u8] {
    let mut text_length = 0;
    // Read one by one, so the compiler doesn't call a `strlen` the
    // runtime doesn't have.
    while unsafe { core::ptr::read_volatile(text_start.add(text_length)) } != 0 {
        text_length += 1;
    }
    unsafe { core::slice::from_raw_parts(text_start, text_length) }
}

/// Writes the pieces of a message to the error output and ends the
/// program with exit code 2, as a wrong option does.
fn stop_with_message(message_pieces: &[&[u8]]) -> ! {
    for message_piece in message_pieces {
        unsafe { call_linux(1, 2, message_piece.as_ptr() as i64, message_piece.len() as i64) };
    }
    unsafe { call_linux(231, 2, 0, 0) };
    loop {}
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
