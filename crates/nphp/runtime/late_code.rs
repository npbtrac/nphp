//! The code of the piece for `eval` that a program can't run until it
//! needs it: PHP's functions on strings (epic 20). GitHub's machines read
//! all of what a new program maps to run, which counts as its memory
//! (dev-docs/08-benchmarks.md, epic 19, story 2), so `build.rs` puts that
//! code with the constant data, which is only read, and the first call
//! makes it code that can be run.
//!
//! The linker refuses a call of it from anywhere else than a function in the section
//! `.gate_text`, each of which asks [`open_late_code`] first.

use crate::native_layout::LATE_CODE_ADDRESS;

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
