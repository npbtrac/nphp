//! The files a compiled program includes: those it carries, with a mark
//! of 8 bytes each in the program's memory (0, or the number of the file
//! among those that ran), and the others, which the piece for `eval`
//! keeps.

use crate::array_blocks::{ArrayFailure, ArrayValue};
use crate::native_layout::{
    EVAL_LIST_ADDRESS, INCLUDE_COUNT_ADDRESS, INCLUDE_MARKS_ADDRESS, INCLUDE_TABLE_ADDRESS,
};

/// The routine of the piece for `eval` that adds what code that arrived
/// has to a list; false when there is no memory for it.
pub type EvalListRoutine = unsafe extern "C" fn(*mut ArrayValue, u64) -> bool;
/// Asks [`EvalListRoutine`] for the functions code that arrived declared.
pub const FUNCTION_LIST_KIND: u64 = 0;
/// Asks it for the paths of all the files included.
pub const FILE_LIST_KIND: u64 = 1;

/// The number of one more file that is included.
pub fn count_included_file() -> u32 {
    let count_field = INCLUDE_COUNT_ADDRESS as *mut u64;
    // Safety: the field is in the program's memory, always mapped.
    unsafe {
        *count_field += 1;
        *count_field as u32
    }
}

/// The files the program carries: each one's part below the site's root,
/// and its mark.
pub fn list_carried_files() -> impl Iterator<Item = (&'static [u8], *mut u64)> {
    // Safety: the program stored the addresses of its table, in its
    // constant data (`create_include_table`), and of its marks when it
    // started.
    let (include_table, include_marks) = unsafe {
        (
            *(INCLUDE_TABLE_ADDRESS as *const *const u8),
            *(INCLUDE_MARKS_ADDRESS as *const *mut u64),
        )
    };
    // Safety: every offset read is inside the table.
    let read_number = move |byte_offset: usize| unsafe {
        core::ptr::read_unaligned(include_table.add(byte_offset) as *const u32) as usize
    };
    (0..read_number(0)).map(move |file_place| {
        let entry_offset = 8 + 8 * file_place;
        // Safety: the entry's start and length are those nphp wrote for the
        // path's bytes, inside the table; there is a mark for each file.
        unsafe {
            (
                core::slice::from_raw_parts(
                    include_table.add(read_number(entry_offset)),
                    read_number(entry_offset + 4),
                ),
                include_marks.add(file_place),
            )
        }
    })
}

/// Shows `visit_file` each file the program carries that ran: its number
/// among those included, and its part below the site's root.
pub fn visit_program_files(mut visit_file: impl FnMut(u32, &'static [u8])) {
    for (path_part, include_mark) in list_carried_files() {
        // Safety: a mark of the program's memory.
        let path_order = unsafe { *include_mark } as u32;
        if path_order != 0 {
            visit_file(path_order, path_part);
        }
    }
}

/// `get_included_files()`.
#[allow(dead_code)]
pub fn list_included_files() -> Result<ArrayValue, ArrayFailure> {
    let kept_field = crate::native_layout::FILE_LIST_ADDRESS as *mut u64;
    // Safety: the fields are in the program's memory, always mapped; the
    // first is 0 or the address of the array kept, one use of which is
    // the field's own.
    unsafe {
        let file_count = *(INCLUDE_COUNT_ADDRESS as *const u64);
        if *kept_field != 0 && *kept_field.add(1) == file_count {
            return Ok(crate::array_blocks::ArrayView::from_address(*kept_field).share_array());
        }
        let path_list = list_files_anew()?;
        if *kept_field != 0 {
            drop(ArrayValue::from_address(*kept_field));
        }
        *kept_field = path_list.clone().into_address();
        *kept_field.add(1) = file_count;
        Ok(path_list)
    }
}

/// The list of the files included, made of them one by one.
///
/// What is kept of it: the array [`list_included_files`] gave last, with
/// the paths in it, until one more file is included; the next call is
/// given the same array, which a script that changes it copies first.
#[allow(dead_code)]
fn list_files_anew() -> Result<ArrayValue, ArrayFailure> {
    let mut path_list = ArrayValue::create_empty();
    if add_eval_texts(&mut path_list, FILE_LIST_KIND)? {
        return Ok(path_list);
    }
    // No code arrived: only files the program carries ran.
    let mut next_order = 1;
    loop {
        let mut found_part = None;
        visit_program_files(|path_order, path_part| {
            if path_order == next_order {
                found_part = Some(path_part);
            }
        });
        let Some(path_part) = found_part else {
            return Ok(path_list);
        };
        let mut path_length = 0;
        crate::site_places::visit_site_path(path_part, |path_piece| {
            path_length += path_piece.len();
        });
        let path_item = crate::array_items::ItemValue::create_filled(path_length, |path_bytes| {
            let mut filled_length = 0;
            crate::site_places::visit_site_path(path_part, |path_piece| {
                path_bytes[filled_length..filled_length + path_piece.len()]
                    .copy_from_slice(path_piece);
                filled_length += path_piece.len();
            });
            filled_length
        });
        path_list.append_item(path_item.ok_or(ArrayFailure::MemoryShortage)?)?;
        next_order += 1;
    }
}

/// Adds what code that arrived has to a list, as [`EvalListRoutine`]
/// does; `false` when none arrived.
#[allow(dead_code)]
pub fn add_eval_texts(text_list: &mut ArrayValue, list_kind: u64) -> Result<bool, ArrayFailure> {
    // Safety: the field is 0, or the address of the routine the piece for
    // `eval` put there.
    unsafe {
        let routine_address = *(EVAL_LIST_ADDRESS as *const usize);
        if routine_address == 0 {
            return Ok(false);
        }
        let list_routine: EvalListRoutine = core::mem::transmute(routine_address);
        if !list_routine(text_list, list_kind) {
            return Err(ArrayFailure::MemoryShortage);
        }
    }
    Ok(true)
}
