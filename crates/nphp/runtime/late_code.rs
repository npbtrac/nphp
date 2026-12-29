//! The code of the piece for `eval` that a program can't run until it
//! needs it: PHP's functions on strings (epic 20), and those that build or
//! change an array (epic 21, story 2). GitHub's machines read all of what a
//! new program maps to run, which counts as its memory
//! (dev-docs/08-benchmarks.md, epic 19, story 2), so `build.rs` puts that
//! code with the constant data, which is only read, and the first call
//! makes it code that can be run.
//!
//! The linker refuses a call of it from anywhere else than a function in the section
//! `.gate_text`, each of which asks [`open_late_code`] first.

use crate::array_blocks::ArrayValue;
use crate::array_builders::{CopyItem, build_array, change_array, change_copy, settle_listed};
use crate::array_functions::{ArrayCall, GivenItem, fail_memory};
use crate::native_layout::LATE_CODE_ADDRESS;
use crate::own_arguments::ArgumentReader;
use crate::php_messages::NoticeList;
use crate::value_rules::ValueView;

unsafe extern "C" {
    // Where that code starts and ends (`create_linker_script`).
    static nphp_late_start: u8;
    static nphp_late_end: u8;
}

/// Makes the late code one that can be run, the first time. `false` when
/// Linux refuses: it has no memory left for its own records.
#[inline(always)]
pub(crate) fn open_late_code() -> bool {
    // Safety: the number is in the program's memory.
    if unsafe { *(LATE_CODE_ADDRESS as *const u64) } != 0 {
        return true;
    }
    run_late_code()
}

#[cold]
#[inline(never)]
fn run_late_code() -> bool {
    let code_start = &raw const nphp_late_start as u64;
    let code_size = &raw const nphp_late_end as u64 - code_start;
    let call_result: i64;
    // Safety: whole pages of this piece, which stay readable, and nothing
    // writes them.
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") 10i64 => call_result, // mprotect
            in("rdi") code_start,
            in("rsi") code_size,
            in("rdx") 5u64, // PROT_READ | PROT_EXEC
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack),
        );
        *(LATE_CODE_ADDRESS as *mut u64) = u64::from(call_result == 0);
    }
    call_result == 0
}

/// [`build_array`], which is late code.
#[inline(never)]
#[unsafe(link_section = ".gate_text")]
pub(crate) fn build_late_array<'value, ReadArgument: Fn(u32) -> ValueView<'value>>(
    function_number: i64,
    argument_reader: &ArgumentReader<'_, ReadArgument>,
    copy_item: CopyItem<'_>,
    give_notices: &mut dyn FnMut(&NoticeList),
) -> GivenItem {
    if !open_late_code() {
        return Err(fail_memory());
    }
    build_array(function_number, argument_reader, copy_item, give_notices)
}

/// [`change_array`], which is late code.
#[inline(never)]
#[unsafe(link_section = ".gate_text")]
pub(crate) fn change_late_array<'value>(
    array_call: ArrayCall,
    changed_array: Result<&mut ArrayValue, &'static str>,
    read_argument: &dyn Fn(u32) -> ValueView<'value>,
    copy_item: CopyItem<'_>,
    wants_result: bool,
    give_notices: &mut dyn FnMut(&NoticeList),
) -> GivenItem {
    if !open_late_code() {
        return Err(fail_memory());
    }
    change_array(
        array_call,
        changed_array,
        read_argument,
        copy_item,
        wants_result,
        give_notices,
    )
}

/// [`change_copy`], which is late code.
#[inline(never)]
#[unsafe(link_section = ".gate_text")]
pub(crate) fn change_late_copy<'value>(
    array_call: ArrayCall,
    read_argument: &dyn Fn(u32) -> ValueView<'value>,
    copy_item: CopyItem<'_>,
    give_notices: &mut dyn FnMut(&NoticeList),
) -> GivenItem {
    if !open_late_code() {
        return Err(fail_memory());
    }
    change_copy(array_call, read_argument, copy_item, give_notices)
}

/// [`settle_listed`], which is late code.
#[inline(never)]
#[unsafe(link_section = ".gate_text")]
pub(crate) fn settle_late_listed(listed_array: &mut ArrayValue) -> Option<()> {
    if !open_late_code() {
        return None;
    }
    settle_listed(listed_array)
}
