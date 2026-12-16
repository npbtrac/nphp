//! What a piece of the runtime needs with no standard library: what it
//! does if it ever panics, and the memory routines the compiled Rust code
//! calls. Each piece of the runtime builds this file into itself.

#[panic_handler]
fn handle_panic(_panic_info: &core::panic::PanicInfo) -> ! {
    // The runtime's code checks what could fail; if it ever panics, the
    // program stops as a script error does (exit code 255).
    // Safety: `exit_group` touches no memory and doesn't come back.
    unsafe {
        core::arch::asm!(
            "syscall",
            in("rax") 231i64, // exit_group
            in("rdi") 255i64,
            options(noreturn, nostack),
        );
    }
}
// The memory routines the compiled Rust code calls; with no C library,
// the runtime has its own.

/// # Safety
/// As C's `memcpy`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcpy(target_bytes: *mut u8, source_bytes: *const u8, byte_count: usize) -> *mut u8 {
    // Safety: the caller's promise.
    unsafe { copy_text_part(target_bytes, source_bytes, byte_count) };
    target_bytes
}

/// What `memcpy` does, with no call to it: for code that copies many
/// short strings.
///
/// # Safety
/// As C's `memcpy`.
#[inline(always)]
pub unsafe fn copy_text_part(target_bytes: *mut u8, source_bytes: *const u8, byte_count: usize) {
    // Most strings are short, and starting `rep movsb` takes longer than
    // copying them: two copies, of the first bytes and of the last, which
    // may overlap. Both are read before either is written.
    // Safety: the caller gives `byte_count` bytes at each, as to C's, and
    // each copy is inside them.
    unsafe {
        match byte_count {
            0 => {}
            1 => *target_bytes = *source_bytes,
            2..=3 => copy_both_ends::<u16>(target_bytes, source_bytes, byte_count),
            4..=7 => copy_both_ends::<u32>(target_bytes, source_bytes, byte_count),
            8..=16 => copy_both_ends::<u64>(target_bytes, source_bytes, byte_count),
            17..=32 => {
                copy_both_ends::<core::arch::x86_64::__m128i>(
                    target_bytes,
                    source_bytes,
                    byte_count,
                );
            }
            _ => copy_long(target_bytes, source_bytes, byte_count),
        }
    }
}

/// Copies the first and the last bytes, a `Piece` of each.
///
/// # Safety
/// As `memcpy`, with at least one `Piece` of bytes.
#[inline(always)]
unsafe fn copy_both_ends<Piece: Copy>(target_bytes: *mut u8, source_bytes: *const u8, byte_count: usize) {
    let last_offset = byte_count - core::mem::size_of::<Piece>();
    // Safety: both pieces are inside the caller's bytes.
    unsafe {
        let first_piece = source_bytes.cast::<Piece>().read_unaligned();
        let last_piece = source_bytes.add(last_offset).cast::<Piece>().read_unaligned();
        target_bytes.cast::<Piece>().write_unaligned(first_piece);
        target_bytes.add(last_offset).cast::<Piece>().write_unaligned(last_piece);
    }
}

/// `memcpy` for more bytes.
///
/// # Safety
/// As `memcpy`.
#[inline(always)]
unsafe fn copy_long(target_bytes: *mut u8, source_bytes: *const u8, byte_count: usize) {
    // Safety: the caller gives `byte_count` bytes at each.
    unsafe {
        core::arch::asm!(
            "rep movsb",
            inout("rcx") byte_count => _,
            inout("rdi") target_bytes => _,
            inout("rsi") source_bytes => _,
            options(nostack, preserves_flags),
        );
    }
}

/// # Safety
/// As C's `memmove`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memmove(target_bytes: *mut u8, source_bytes: *const u8, byte_count: usize) -> *mut u8 {
    if (target_bytes as usize) <= (source_bytes as usize)
        || (target_bytes as usize) >= (source_bytes as usize) + byte_count
    {
        // Safety: copied forwards, no byte is read after it is written.
        return unsafe { memcpy(target_bytes, source_bytes, byte_count) };
    }
    // Overlapping, the target after the source: copy backwards.
    // Safety: overlapping means `byte_count` is not 0, so the last byte
    // of each is inside it; the direction flag is cleared again after.
    unsafe {
        core::arch::asm!(
            "std",
            "rep movsb",
            "cld",
            inout("rcx") byte_count => _,
            inout("rdi") target_bytes.add(byte_count - 1) => _,
            inout("rsi") source_bytes.add(byte_count - 1) => _,
            options(nostack),
        );
    }
    target_bytes
}

/// # Safety
/// As C's `memset`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memset(target_bytes: *mut u8, fill_value: i32, byte_count: usize) -> *mut u8 {
    // Safety: the caller gives `byte_count` bytes, as to C's.
    unsafe {
        core::arch::asm!(
            "rep stosb",
            inout("rcx") byte_count => _,
            inout("rdi") target_bytes => _,
            in("al") fill_value as u8,
            options(nostack, preserves_flags),
        );
    }
    target_bytes
}

/// # Safety
/// As C's `memcmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcmp(left_bytes: *const u8, right_bytes: *const u8, byte_count: usize) -> i32 {
    for byte_index in 0..byte_count {
        // Safety: the index is below `byte_count`, inside both.
        let (left_byte, right_byte) = unsafe {
            (
                core::ptr::read_volatile(left_bytes.add(byte_index)),
                core::ptr::read_volatile(right_bytes.add(byte_index)),
            )
        };
        if left_byte != right_byte {
            return i32::from(left_byte) - i32::from(right_byte);
        }
    }
    0
}

/// # Safety
/// As C's `bcmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bcmp(left_bytes: *const u8, right_bytes: *const u8, byte_count: usize) -> i32 {
    // Safety: the caller's promise is memcmp's.
    unsafe { memcmp(left_bytes, right_bytes, byte_count) }
}
