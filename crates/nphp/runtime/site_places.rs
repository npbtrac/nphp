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
    // Safety: both fields are in the program's data; the root's address is 0
    // or the program's buffer of ROOT_BUFFER_SIZE bytes nphp_find_site_root
    // kept, and the length kept is never more than it.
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
    // Safety: the path is a C string, and readlink writes at most the
    // buffer's length in it.
    let link_length = unsafe {
        call_linux(
            89, // readlink
            c"/proc/self/exe".as_ptr() as i64,
            root_bytes.as_mut_ptr() as i64,
            root_bytes.len() as i64,
        )
    };
    // The slice is inside the buffer: the length is checked first.
    if link_length > 0 && (link_length as usize) < root_bytes.len() {
        return match root_bytes[..link_length as usize]
            .iter()
            .rposition(|&path_byte| path_byte == b'/')
        {
            Some(0) | None => 1,
            Some(slash_offset) => slash_offset,
        };
    }
    // Safety: getcwd writes at most the buffer's length in it.
    let folder_length =
        unsafe { call_linux(79, root_bytes.as_mut_ptr() as i64, root_bytes.len() as i64, 0) };
    if folder_length > 1 {
        (folder_length - 1) as usize
    } else {
        // The buffer has ROOT_BUFFER_SIZE bytes, never 0.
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
/// the program starts: each is the root and a part of `place_table`,
/// then the text the script joins to it (how many, 4 unused bytes, then
/// for each where its bytes are from the table's start, their length,
/// the joined text's length and 4 unused bytes; the bytes follow: each
/// part, then its joined text), a string the program never frees, put
/// in its cell of `place_cells`.
///
/// # Safety
/// The table is the program's; `place_cells` has a cell for each part.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_make_place_texts(place_table: *const u8, place_cells: *mut ValueCell) {
    // Safety: the table nphp wrote has its count first, then 8 bytes for each
    // entry, so these offsets are inside it.
    let read_number = |byte_offset: usize| unsafe {
        core::ptr::read_unaligned(place_table.add(byte_offset) as *const u32)
    } as usize;
    for place_index in 0..read_number(0) {
        let entry_offset = 8 + 16 * place_index;
        let part_length = read_number(entry_offset + 4);
        // Safety: each entry names bytes inside the table, which follow its
        // entries: the part, then the text joined to the path.
        let (path_part, added_bytes) = unsafe {
            (
                core::slice::from_raw_parts(place_table.add(read_number(entry_offset)), part_length),
                core::slice::from_raw_parts(
                    place_table.add(read_number(entry_offset) + part_length),
                    read_number(entry_offset + 8),
                ),
            )
        };
        let mut text_length = added_bytes.len();
        visit_site_path(path_part, |path_piece| text_length += path_piece.len());
        // Safety: the code gives a cell for each part in `place_cells`.
        let place_cell = unsafe { &mut *place_cells.add(place_index) };
        // Safety: the heap's state is the program's, at its fixed address.
        let text_block = unsafe { allocate_text(find_heap_state(), text_length as u64) };
        if text_block.is_null() {
            place_cell.cell_tag = u64::from(NULL_TAG);
            continue;
        }
        let mut written_length = 0;
        // Safety: the block has room for `text_length` bytes, and the same
        // pieces fill it again (the root is found once and kept); the program
        // never frees it.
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
            core::ptr::copy_nonoverlapping(
                added_bytes.as_ptr(),
                text_bytes.add(written_length),
                added_bytes.len(),
            );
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
    // Safety: the code passes the program's root buffer, ROOT_BUFFER_SIZE
    // bytes.
    let root_bytes =
        unsafe { core::slice::from_raw_parts_mut(root_buffer, ROOT_BUFFER_SIZE as usize) };
    // Safety: the stack the program started with holds argc first.
    let argument_count = unsafe { *stack_top };
    let first_argument = if argument_count >= 2 {
        // Safety: argc is at least 2, so argv[1] is there, a C string Linux
        // wrote.
        unsafe { *stack_top.add(2) as *const u8 }
    } else {
        core::ptr::null()
    };
    let mut moved_size = 0;
    let root_length = if !first_argument.is_null()
        // Safety: argv[1] is a C string Linux wrote.
        && unsafe { read_text_until_nul(first_argument) } == b"--root"
    {
        if argument_count < 3 {
            stop_with_message(&[b"usage: program [--root folder] [--http [host:]port | --fastcgi [host:]port]\n"]);
        }
        // Safety: argc is at least 3, so argv[2] is there.
        let folder_argument = unsafe { *stack_top.add(3) as *const u8 };
        // Safety: argv[2] is a C string Linux wrote.
        let folder_path = unsafe { read_text_until_nul(folder_argument) };
        let Some(root_length) = find_folder_target(folder_argument, root_bytes) else {
            stop_with_message(&[b"the program's root is not a folder it can open: ", folder_path, b"\n"]);
        };
        // argc - 2 and argv[0] move up over "--root" and its folder.
        // Safety: argc is at least 3, so argc and argv[0] to argv[2] are the
        // four words written here.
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
    // Safety: both fields are in the program's data; the buffer stays as long
    // as the program.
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
    // Safety: the path is a C string.
    let file_descriptor =
        unsafe { call_linux(2, folder_path as i64, 0o10_000_000 | 0o200_000 | 0o2_000_000, 0) };
    if file_descriptor < 0 {
        return None;
    }
    let mut link_path = *b"/proc/self/fd/\0\0\0\0\0\0\0\0\0\0\0\0";
    let mut digit_bytes = [0u8; 12];
    let mut digit_count = 0;
    let mut remaining_number = file_descriptor;
    // The loop stops before the 12th digit, and a descriptor has at most
    // 10: the indexes stay inside both buffers.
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
    // Safety: the link's path ends with a NUL (at most 11 digits after its 14
    // bytes, in 26), and readlink writes at most the buffer's length in it.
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
    // Safety: the text ends with a NUL (this function's contract), so every
    // byte read before it is in the text.
    while unsafe { core::ptr::read_volatile(text_start.add(text_length)) } != 0 {
        text_length += 1;
    }
    // Safety: the bytes read above are the text's.
    unsafe { core::slice::from_raw_parts(text_start, text_length) }
}

/// Writes the pieces of a message to the error output and ends the
/// program with exit code 2, as a wrong option does.
fn stop_with_message(message_pieces: &[&[u8]]) -> ! {
    for message_piece in message_pieces {
        // Safety: the piece is a live slice, written as it is.
        unsafe { call_linux(1, 2, message_piece.as_ptr() as i64, message_piece.len() as i64) };
    }
    // Safety: exit_group takes only the exit code.
    unsafe { call_linux(231, 2, 0, 0) };
    loop {}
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
