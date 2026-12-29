//! What a piece of the runtime needs with no standard library: what it
//! does if it ever panics, and the memory routines the compiled Rust code
//! calls. Each piece of the runtime builds this file into itself.

use core::arch::x86_64::{__m128i, _mm_storel_epi64, _mm_storeu_si128};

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

/// The most bytes that 16 at a time copy sooner than `rep movsb` starts.
const MAX_PIECED_COPY: usize = 256;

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
                copy_both_ends::<__m128i>(
                    target_bytes,
                    source_bytes,
                    byte_count,
                );
            }
            33..=MAX_PIECED_COPY => {
                // The last bytes first: `memmove` may have the pieces
                // before them written over theirs.
                let last_offset = byte_count - 16;
                let last_piece = source_bytes.add(last_offset).cast::<__m128i>().read_unaligned();
                let mut byte_offset = 0;
                while byte_offset < last_offset {
                    let next_piece =
                        source_bytes.add(byte_offset).cast::<__m128i>().read_unaligned();
                    target_bytes.add(byte_offset).cast::<__m128i>().write_unaligned(next_piece);
                    byte_offset += 16;
                }
                target_bytes.add(last_offset).cast::<__m128i>().write_unaligned(last_piece);
            }
            _ => copy_long(target_bytes, source_bytes, byte_count),
        }
    }
}

/// Whether 16 bytes from `text_bytes` on can be read, whatever they
/// are: they are in one page of memory, whose first byte is the text's.
#[inline(always)]
fn has_piece_room(text_bytes: *const u8) -> bool {
    text_bytes as usize & 0xFFF <= 0x1000 - 16
}

/// [`has_piece_room`] for the bytes of a string's block, which may have
/// none and nothing after them: the 16 are in the page of the last byte of
/// its header.
#[inline(always)]
pub fn has_text_room(text_bytes: *const u8) -> bool {
    (text_bytes as usize).wrapping_sub(1) & 0xFFF < 0x1000 - 16
}

/// 16 bytes, which may go past the end of the text at `text_bytes`: read
/// by the processor's own instruction, as nothing says what they are.
///
/// # Safety
/// The 16 bytes can be read ([`has_piece_room`], and one of them is a
/// text's).
#[inline(always)]
pub unsafe fn read_text_piece(text_bytes: *const u8) -> __m128i {
    let text_piece;
    // Safety: as this function's contract.
    unsafe {
        core::arch::asm!(
            "movdqu {text_piece}, xmmword ptr [{text}]",
            text_piece = out(xmm_reg) text_piece,
            text = in(reg) text_bytes,
            options(nostack, readonly, preserves_flags),
        );
    }
    text_piece
}

/// [`copy_text_part`] to where at least 32 bytes can be written: a part
/// of up to 32 bytes is copied as its first 16 and its last 16 (the same
/// ones when it has fewer), so no jump depends on how many it has, which
/// the processor can't guess. What is past the part is written over by
/// the parts after it.
///
/// # Safety
/// As [`copy_text_part`], and 32 bytes at `target_bytes` are the caller's.
#[inline(always)]
pub unsafe fn copy_next_part(target_bytes: *mut u8, source_bytes: *const u8, byte_count: usize) {
    if byte_count.wrapping_sub(1) < 32 && has_piece_room(source_bytes) {
        let last_offset = byte_count.max(16) - 16;
        // Safety: the first 16 bytes can be read (the text's first byte is
        // in the same page); the last 16 are the part's, or the same ones.
        unsafe {
            let first_piece = read_text_piece(source_bytes);
            let last_piece = read_text_piece(source_bytes.add(last_offset));
            _mm_storeu_si128(target_bytes.cast(), first_piece);
            _mm_storeu_si128(target_bytes.add(last_offset).cast(), last_piece);
        }
        return;
    }
    // Safety: as this function's contract.
    unsafe { copy_text_part(target_bytes, source_bytes, byte_count) };
}

/// [`copy_text_part`] to where the bytes up to the next multiple of 8 can be
/// written, as in the block of a string (`text_heap.rs`): a text of up to
/// 16 in one write. What reads several of them next would wait for two
/// writes that each made some.
///
/// # Safety
/// As [`copy_text_part`], and so many bytes at `target_bytes` are the
/// caller's.
#[allow(dead_code)]
#[inline(always)]
pub unsafe fn copy_whole_text(target_bytes: *mut u8, source_bytes: *const u8, byte_count: usize) {
    // Safety: the 16 bytes are in the page of the text's first byte, and
    // what is written is the caller's; for more, as this function's
    // contract.
    unsafe {
        if byte_count.wrapping_sub(1) < 16 && has_piece_room(source_bytes) {
            let text_piece = read_text_piece(source_bytes);
            if byte_count <= 8 {
                _mm_storel_epi64(target_bytes.cast(), text_piece);
            } else {
                _mm_storeu_si128(target_bytes.cast(), text_piece);
            }
            return;
        }
        copy_text_part(target_bytes, source_bytes, byte_count);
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
    // Safety: the caller gives `byte_count` bytes, as to C's, and every
    // piece written is inside them.
    unsafe {
        let fill_number = u64::from(fill_value as u8) * 0x0101_0101_0101_0101;
        match byte_count {
            0 => return target_bytes,
            1..=7 => {
                for byte_index in 0..byte_count {
                    target_bytes.add(byte_index).write_volatile(fill_value as u8);
                }
                return target_bytes;
            }
            8..=128 => {
                let last_offset = byte_count - 8;
                let mut byte_offset = 0;
                while byte_offset < last_offset {
                    let next_piece = target_bytes.add(byte_offset).cast::<[u8; 8]>();
                    next_piece.write_volatile(fill_number.to_ne_bytes());
                    byte_offset += 8;
                }
                let last_piece = target_bytes.add(last_offset).cast::<[u8; 8]>();
                last_piece.write_volatile(fill_number.to_ne_bytes());
                return target_bytes;
            }
            _ => {}
        }
    }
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
    // Safety: every piece read below is inside the `byte_count` bytes.
    unsafe {
        match byte_count {
            0 => 0,
            1 => i32::from(*left_bytes) - i32::from(*right_bytes),
            // The first bytes and the last, which may overlap: those that
            // differ first decide, as the first is the number's top half.
            2..=3 => compare_numbers(
                read_both_ends::<2>(left_bytes, byte_count),
                read_both_ends::<2>(right_bytes, byte_count),
            ),
            4..=7 => compare_numbers(
                read_both_ends::<4>(left_bytes, byte_count),
                read_both_ends::<4>(right_bytes, byte_count),
            ),
            _ => {
                let last_offset = byte_count - 8;
                let mut byte_offset = 0;
                loop {
                    let piece_order = compare_numbers(
                        read_piece::<8>(left_bytes.add(byte_offset)),
                        read_piece::<8>(right_bytes.add(byte_offset)),
                    );
                    if piece_order != 0 || byte_offset == last_offset {
                        return piece_order;
                    }
                    byte_offset = (byte_offset + 8).min(last_offset);
                }
            }
        }
    }
}

/// The order of two numbers, as `memcmp` gives it.
#[inline(always)]
fn compare_numbers(left_number: u64, right_number: u64) -> i32 {
    i32::from(left_number > right_number) - i32::from(left_number < right_number)
}

/// `N` bytes as a number, the first byte its highest.
///
/// # Safety
/// `piece_bytes` has `N` bytes.
#[inline(always)]
unsafe fn read_piece<const N: usize>(piece_bytes: *const u8) -> u64 {
    // Safety: the caller's promise.
    let piece_items = unsafe { piece_bytes.cast::<[u8; N]>().read_unaligned() };
    let mut piece_number = 0;
    for byte_index in 0..N {
        piece_number = piece_number << 8 | u64::from(piece_items[byte_index]);
    }
    piece_number
}

/// The first `N` bytes, then the last, as one number.
///
/// # Safety
/// `part_bytes` has `byte_count` bytes, `N` at least, which is 4 at most.
#[inline(always)]
unsafe fn read_both_ends<const N: usize>(part_bytes: *const u8, byte_count: usize) -> u64 {
    // Safety: the caller's promise.
    unsafe {
        read_piece::<N>(part_bytes) << (8 * N) | read_piece::<N>(part_bytes.add(byte_count - N))
    }
}

/// # Safety
/// As C's `bcmp`: 0 when the bytes are the same, and another number
/// when not.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bcmp(left_bytes: *const u8, right_bytes: *const u8, byte_count: usize) -> i32 {
    // Safety: the caller's promise.
    i32::from(!unsafe { is_same_text(left_bytes, right_bytes, byte_count) })
}

/// Whether two runs of `byte_count` bytes are the same, with no call:
/// for code that compares many short strings. Only whether they differ,
/// not which is first: the first bytes and the last, which may overlap.
///
/// # Safety
/// Each has `byte_count` bytes.
#[inline(always)]
pub unsafe fn is_same_text(left_bytes: *const u8, right_bytes: *const u8, byte_count: usize) -> bool {
    // Safety: every piece read is inside the `byte_count` bytes.
    unsafe {
        match byte_count {
            0 => true,
            1 => *left_bytes == *right_bytes,
            2..=3 => is_same_ends::<u16>(left_bytes, right_bytes, byte_count),
            4..=7 => is_same_ends::<u32>(left_bytes, right_bytes, byte_count),
            8..=16 => is_same_ends::<u64>(left_bytes, right_bytes, byte_count),
            _ => {
                let last_offset = byte_count - 8;
                let mut byte_offset = 0;
                loop {
                    if left_bytes.add(byte_offset).cast::<u64>().read_unaligned()
                        != right_bytes.add(byte_offset).cast::<u64>().read_unaligned()
                    {
                        return false;
                    }
                    if byte_offset == last_offset {
                        return true;
                    }
                    byte_offset = (byte_offset + 8).min(last_offset);
                }
            }
        }
    }
}

/// Whether the first and the last `Piece` of two runs of `byte_count`
/// bytes are the same.
///
/// # Safety
/// Each has `byte_count` bytes, at least one `Piece`.
#[inline(always)]
unsafe fn is_same_ends<Piece: Copy + PartialEq>(
    left_bytes: *const u8,
    right_bytes: *const u8,
    byte_count: usize,
) -> bool {
    let last_offset = byte_count - core::mem::size_of::<Piece>();
    // Safety: both pieces are inside the caller's bytes.
    unsafe {
        (left_bytes.cast::<Piece>().read_unaligned() == right_bytes.cast::<Piece>().read_unaligned())
            & (left_bytes.add(last_offset).cast::<Piece>().read_unaligned()
                == right_bytes.add(last_offset).cast::<Piece>().read_unaligned())
    }
}
