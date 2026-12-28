//! The memory of a compiled program's strings. A string is a block:
//! a [`TextBlock`] header (how many places use it, its length, the
//! block's size), then its bytes. A block is freed when the last place
//! that uses it lets go ([`release_text`]); there are no arrays or
//! objects, so no string can point back at itself, and counting uses is
//! enough.
//!
//! Blocks of up to [`LARGEST_CLASS_SIZE`] bytes come in every multiple
//! of 8 bytes up to 128, then in four sizes for each doubling (160, 192,
//! 224, 256, 320, ...), each with a list of the freed blocks of its
//! size; they are cut from 1 MiB pieces of memory asked from Linux.
//! PHP's own memory has these sizes, but steps of 16 bytes from 64 to
//! 128: so a string, whose header is as large as PHP's, and an array are
//! in a block no larger than PHP's would be, and never over a quarter
//! larger than what they hold (blocks were powers of two, up to twice
//! it, until improvement 18.3). Larger blocks are asked from Linux one
//! by one, and given back when freed. Together the strings may hold
//! [`MAX_TEXT_TOTAL`] bytes.
//!
//! This file is part of the runtime every compiled program carries, and
//! is also built into nphp for its tests: it uses only `core`.

pub use crate::native_layout::TEXT_HEADER_SIZE;
use crate::native_layout::{
    HEAP_LISTS_SIZE, MAX_TEXT_TOTAL, STATIC_COUNT, TEXT_LENGTH_OFFSET, TEXT_SIZE_OFFSET,
};

/// The header of a string's block; its bytes follow.
#[repr(C)]
pub struct TextBlock {
    /// How many places use the string, or [`STATIC_COUNT`].
    pub reference_count: u64,
    pub text_length: u32,
    /// The size of the whole block, header included.
    pub block_size: u32,
}

const _: () = assert!(core::mem::size_of::<TextBlock>() as u64 == TEXT_HEADER_SIZE);
const _: () = assert!(core::mem::offset_of!(TextBlock, text_length) as u64 == TEXT_LENGTH_OFFSET);
const _: () = assert!(core::mem::offset_of!(TextBlock, block_size) as u64 == TEXT_SIZE_OFFSET);
// A block is at most the header, all the strings may hold and a few
// pages: its length and its size fit in 4 bytes each.
const _: () = assert!(MAX_TEXT_TOTAL <= u32::MAX as u64 / 2);
/// Up to this size a block is the next multiple of 8 bytes; above it,
/// the next of four sizes for each doubling.
const EXACT_CLASS_SIZE: u64 = 128;
/// The largest block that is used again for a string the smallest block
/// would hold ([`reuse_text`]): a string of 8 bytes and one of 9 are
/// blocks of two sizes, and a name made in a loop (`'label ' . $number`)
/// is often now one, now the other. It costs 32 bytes at most for each
/// string that was made again shorter where it was.
pub const LARGEST_KEPT_SIZE: u64 = 64;
/// The largest block with a list of its own: 1 MiB.
pub const LARGEST_CLASS_SIZE: u64 = 1 << 20;
const CLASS_COUNT: usize = find_class(LARGEST_CLASS_SIZE) + 1;
/// The smallest block whose memory is given back to Linux when what it
/// holds grows out of it ([`extend_block`]): the block stays in its
/// list, with no memory behind its whole pages until it is used again.
const SMALLEST_RETURNED_SIZE: u64 = 64 * 1024;
/// The memory asked from Linux at a time for the small blocks.
const PIECE_SIZE: u64 = 1 << 20;
// A piece's room would pass its end otherwise.
const _: () = assert!(LARGEST_CLASS_SIZE <= PIECE_SIZE);

// The size of its field of the program's memory (`HEAP_STATE_FIELD`).
const _: () = assert!(core::mem::size_of::<HeapState>() == HEAP_LISTS_SIZE as usize);

/// What the heap knows. All zeros is an empty heap, so a compiled
/// program's memory needs no setting up.
#[repr(C)]
pub struct HeapState {
    /// For each size, the first freed block (the next one's address is in
    /// its first 8 bytes), or 0.
    free_heads: [u64; CLASS_COUNT],
    /// The memory not cut into blocks yet.
    piece_next: u64,
    piece_end: u64,
    /// The bytes the live strings hold.
    pub live_bytes: u64,
}

impl Default for HeapState {
    fn default() -> HeapState {
        HeapState {
            free_heads: [0; CLASS_COUNT],
            piece_next: 0,
            piece_end: 0,
            live_bytes: 0,
        }
    }
}

/// A block for a string of `text_length` bytes, used once; null when the
/// strings would hold more than [`MAX_TEXT_TOTAL`] bytes, or Linux has no
/// memory to give.
///
/// # Safety
/// `heap_state` is the heap's only state.
pub unsafe fn allocate_text(heap_state: &mut HeapState, text_length: u64) -> *mut TextBlock {
    // The memory limit (epic 16, story 5).
    #[cfg(nphp_runtime)]
    if !crate::script_memory::check_block_memory(text_length) {
        return core::ptr::null_mut();
    }
    // Safety: the caller's promise is the one allocate_block asks for.
    unsafe { allocate_block(heap_state, text_length) }
}

/// As [`allocate_text`], with no look at the memory limit: for the
/// runtime's own memory, which the limit doesn't count.
///
/// # Safety
/// `heap_state` is the heap's only state.
pub unsafe fn allocate_block(heap_state: &mut HeapState, text_length: u64) -> *mut TextBlock {
    // `live_bytes` never passes MAX_TEXT_TOTAL, so this can't wrap, and
    // after it `text_length` is at most 1 GiB: no sum below can overflow.
    if text_length > MAX_TEXT_TOTAL - heap_state.live_bytes {
        return core::ptr::null_mut();
    }
    let needed_size = TEXT_HEADER_SIZE + text_length;
    // Safety: at most a few bytes past MAX_TEXT_TOTAL.
    let text_block = unsafe { take_block(heap_state, needed_size) } as *mut TextBlock;
    if text_block.is_null() {
        return text_block;
    }
    // Safety: the block was just given, and holds at least a header.
    unsafe {
        (*text_block).reference_count = 1;
        (*text_block).text_length = text_length as u32;
        (*text_block).block_size = find_given_size(needed_size) as u32;
    }
    heap_state.live_bytes += text_length;
    text_block
}

/// The size of the block [`take_block`] gives for `needed_size` bytes.
#[inline(always)]
pub fn find_given_size(needed_size: u64) -> u64 {
    if needed_size > LARGEST_CLASS_SIZE {
        needed_size.next_multiple_of(4096)
    } else {
        find_class_size(find_class(needed_size))
    }
}

/// Memory for `needed_size` bytes, which nobody counts; null when Linux
/// has none to give. Its bytes are what they were.
///
/// # Safety
/// `heap_state` is the heap's only state; `needed_size` is at most a few
/// pages past [`MAX_TEXT_TOTAL`].
pub unsafe fn take_block(heap_state: &mut HeapState, needed_size: u64) -> *mut u8 {
    if needed_size > LARGEST_CLASS_SIZE {
        // Safety: an anonymous mapping touches no memory of ours.
        return unsafe { map_memory(needed_size.next_multiple_of(4096)) } as *mut u8;
    }
    // At most LARGEST_CLASS_SIZE here, so the index is below CLASS_COUNT
    // and the lists can't be indexed out of bounds.
    let class_index = find_class(needed_size);
    let free_head = heap_state.free_heads[class_index];
    if free_head != 0 {
        // Safety: a freed block of this size, whose first 8 bytes
        // give_block wrote with the next one's address.
        heap_state.free_heads[class_index] = unsafe { *(free_head as *const u64) };
        return free_head as *mut u8;
    }
    let block_size = find_class_size(class_index);
    if block_size > EXACT_CLASS_SIZE {
        // On 32 bytes, as many as one step of a loop over an array's places
        // reads or writes: one that is on two lines of the processor's
        // memory takes twice as long. The sizes from here on are whole
        // numbers of 32 bytes, so that nothing is lost between two of them.
        // The end of a piece is on 32 bytes too.
        heap_state.piece_next = heap_state.piece_next.next_multiple_of(32);
    }
    // `piece_next` never passes `piece_end` (a block is at most a piece),
    // so this can't wrap.
    if heap_state.piece_end - heap_state.piece_next < block_size {
        // Safety: an anonymous mapping touches no memory of ours.
        // The page after the piece is there for a read alone: the first 8
        // bytes of a string are read at once, also those of an empty one,
        // whose block is its header and may be the piece's last. The piece
        // itself is as large as the largest block.
        let piece_address = unsafe { map_memory(PIECE_SIZE + 4096) };
        if piece_address == 0 {
            return core::ptr::null_mut();
        }
        heap_state.piece_next = piece_address;
        heap_state.piece_end = piece_address + PIECE_SIZE;
    }
    let block_address = heap_state.piece_next;
    heap_state.piece_next += block_size;
    block_address as *mut u8
}

/// Takes back memory [`take_block`] gave for `needed_size` bytes.
///
/// # Safety
/// It is such memory of this heap, and nothing uses it any more.
pub unsafe fn give_block(heap_state: &mut HeapState, block_address: *mut u8, needed_size: u64) {
    // Safety: the caller's promise: the size gives back the class, and the
    // first 8 bytes become the list's link.
    unsafe {
        if needed_size > LARGEST_CLASS_SIZE {
            unmap_memory(block_address as u64, needed_size.next_multiple_of(4096));
            return;
        }
        let class_index = find_class(needed_size);
        *(block_address as *mut u64) = heap_state.free_heads[class_index];
        heap_state.free_heads[class_index] = block_address as u64;
    }
}

/// The smallest freed block of `least_size` to `most_size` bytes, taken
/// out of its list, with its size; null when the lists have none. For
/// memory that is cut into pieces of other sizes and never given back
/// (the small pieces of a program with `eval`): a freed block of any size
/// does for it, where one that something grew out of is seldom asked for
/// again at its own size, and stays in its list.
///
/// # Safety
/// `heap_state` is the heap's only state; both sizes are 1 byte to
/// [`LARGEST_CLASS_SIZE`].
pub unsafe fn take_freed_block(
    heap_state: &mut HeapState,
    least_size: u64,
    most_size: u64,
) -> (*mut u8, u64) {
    let mut class_index = find_class(least_size);
    while class_index < CLASS_COUNT {
        let class_size = find_class_size(class_index);
        if class_size > most_size {
            break;
        }
        let free_head = heap_state.free_heads[class_index];
        if free_head != 0 {
            // Safety: a freed block of this size, whose first 8 bytes
            // give_block wrote with the next one's address.
            heap_state.free_heads[class_index] = unsafe { *(free_head as *const u64) };
            return (free_head as *mut u8, class_size);
        }
        class_index += 1;
    }
    (core::ptr::null_mut(), 0)
}

/// Memory to cut into small pieces that are never given back, with its
/// size: a freed block of `least_size` to `most_size` bytes when the
/// lists have one ([`take_freed_block`]), a block of `new_size` bytes
/// otherwise; null when Linux has no memory to give.
///
/// # Safety
/// As [`take_freed_block`]; `new_size` is at most [`LARGEST_CLASS_SIZE`].
pub unsafe fn take_piece_block(
    heap_state: &mut HeapState,
    least_size: u64,
    most_size: u64,
    new_size: u64,
) -> (*mut u8, u64) {
    // Safety: the caller's promise.
    let (freed_block, freed_size) = unsafe { take_freed_block(heap_state, least_size, most_size) };
    if !freed_block.is_null() {
        return (freed_block, freed_size);
    }
    // Safety: the caller's promise.
    let new_block = unsafe { take_block(heap_state, new_size) };
    (new_block, find_given_size(new_size))
}

/// Memory [`take_block`] gave for `old_size` bytes made larger, with the
/// bytes it has: where it is, moved without a copy, or copied; null, with
/// the memory as it was, when there is none. A block of
/// [`SMALLEST_RETURNED_SIZE`] bytes or more that is grown out of gives
/// its memory back to Linux: a table that grows to a million places has
/// been in a block of each size on the way, and would hold all of them
/// at its peak.
///
/// # Safety
/// As [`give_block`], and the caller uses only what this gives.
pub unsafe fn extend_block(
    heap_state: &mut HeapState,
    block_address: *mut u8,
    old_size: u64,
    needed_size: u64,
) -> *mut u8 {
    if find_given_size(old_size) == find_given_size(needed_size) {
        return block_address;
    }
    // Safety: the caller's promise; the new memory is as large as the old
    // one at least, and is another.
    unsafe {
        if old_size > LARGEST_CLASS_SIZE && needed_size > LARGEST_CLASS_SIZE {
            return remap_memory(
                block_address as u64,
                old_size.next_multiple_of(4096),
                needed_size.next_multiple_of(4096),
            ) as *mut u8;
        }
        let new_address = take_block(heap_state, needed_size);
        if !new_address.is_null() {
            core::ptr::copy_nonoverlapping(
                block_address,
                new_address,
                old_size.min(needed_size) as usize,
            );
            let block_size = find_given_size(old_size);
            if (SMALLEST_RETURNED_SIZE..=LARGEST_CLASS_SIZE).contains(&block_size) {
                let first_page = (block_address as u64).next_multiple_of(4096);
                let page_end = (block_address as u64 + block_size) & !4095;
                if page_end > first_page {
                    release_pages(first_page, page_end - first_page);
                }
            }
            give_block(heap_state, block_address, old_size);
        }
        new_address
    }
}

/// Makes a string used in one place `text_length` bytes long, longer
/// than it is, and keeps its bytes: its block, which may have moved; null,
/// with the string as it was, when there is no memory. So a string that
/// grows bit by bit (`.=`) is not copied each time.
///
/// # Safety
/// `text_block` is a live block of this heap, used once.
pub unsafe fn grow_text(
    heap_state: &mut HeapState,
    text_block: *mut TextBlock,
    text_length: u64,
) -> *mut TextBlock {
    // Safety: the caller gives a live block.
    let added_length = text_length - u64::from(unsafe { (*text_block).text_length });
    if added_length > MAX_TEXT_TOTAL - heap_state.live_bytes {
        return core::ptr::null_mut();
    }
    #[cfg(nphp_runtime)]
    if !crate::script_memory::check_memory(added_length) {
        return core::ptr::null_mut();
    }
    // Safety: the caller gives a live block (which is where it was only
    // until it is made larger).
    let block_size = u64::from(unsafe { (*text_block).block_size });
    // Safety: the caller's promise, and at most MAX_TEXT_TOTAL bytes.
    let mut grown_block = unsafe { resize_block(text_block, text_length) };
    if grown_block.is_null() && block_size <= LARGEST_CLASS_SIZE {
        // A block with no room left moves to one half as large again at
        // least: a string made bit by bit is copied a few times, not at
        // each size the heap has.
        let needed_size = (TEXT_HEADER_SIZE + text_length).max(block_size + block_size / 2);
        // Safety: the heap's only state; the new block is as large as
        // the old one at least, and is another; the old one is used no
        // more.
        unsafe {
            grown_block = take_block(heap_state, needed_size) as *mut TextBlock;
            if !grown_block.is_null() {
                core::ptr::copy_nonoverlapping(
                    text_block as *const u8,
                    grown_block as *mut u8,
                    TEXT_HEADER_SIZE as usize + (*text_block).text_length as usize,
                );
                (*grown_block).block_size = find_given_size(needed_size) as u32;
                give_block(heap_state, text_block as *mut u8, block_size);
            }
        }
    }
    if !grown_block.is_null() {
        // Safety: the block is live, and has room for the new length.
        unsafe { (*grown_block).text_length = text_length as u32 };
        heap_state.live_bytes += added_length;
        #[cfg(nphp_runtime)]
        crate::script_memory::update_stack_limit();
    }
    grown_block
}

/// A block with room for `text_length` bytes after its header, with the
/// bytes it has: the same one, or one asked from Linux made larger where
/// its pages are or moved without a copy. Null when it is neither.
///
/// # Safety
/// `text_block` is a live block, which only the caller uses;
/// `text_length` is at most a few pages past [`MAX_TEXT_TOTAL`].
pub unsafe fn resize_block(text_block: *mut TextBlock, text_length: u64) -> *mut TextBlock {
    let needed_size = TEXT_HEADER_SIZE + text_length;
    // Safety: the caller gives a live block.
    let block_size = u64::from(unsafe { (*text_block).block_size });
    if needed_size <= block_size {
        return text_block;
    }
    if block_size <= LARGEST_CLASS_SIZE {
        return core::ptr::null_mut();
    }
    let grown_size = needed_size.next_multiple_of(4096);
    // Safety: a block over LARGEST_CLASS_SIZE is a mapping of its own.
    let block_address = unsafe { remap_memory(text_block as u64, block_size, grown_size) };
    if block_address == 0 {
        return core::ptr::null_mut();
    }
    let grown_block = block_address as *mut TextBlock;
    // Safety: the mapping is `grown_size` bytes now.
    unsafe { (*grown_block).block_size = grown_size as u32 };
    grown_block
}

/// The block of a string that is let go of, for one of `text_length`
/// bytes in its place: when nothing else uses it and it is the size a new
/// one would be, or of [`LARGEST_KEPT_SIZE`] bytes at most and large
/// enough. Null, with nothing done, when it can't be.
///
/// # Safety
/// `heap_state` is the heap's only state, and `text_block` a live block
/// whose bytes the caller no longer needs when this gives it.
#[inline(always)]
pub unsafe fn reuse_text(
    heap_state: &mut HeapState,
    text_block: *mut TextBlock,
    text_length: u64,
) -> *mut TextBlock {
    // Safety: the caller gives a live block.
    unsafe {
        let needed_size = TEXT_HEADER_SIZE + text_length;
        let block_size = u64::from((*text_block).block_size);
        if (*text_block).reference_count != 1
            || needed_size > block_size
            || block_size > LARGEST_CLASS_SIZE
            || (needed_size <= block_size / 2 && block_size > LARGEST_KEPT_SIZE)
        {
            return core::ptr::null_mut();
        }
        let old_length = u64::from((*text_block).text_length);
        if text_length == old_length {
            return text_block;
        }
        // Longer or shorter than the string it replaces: hard for the
        // processor to guess in a loop, so both are one way. The bytes
        // are counted as a block's are when it is taken and given back:
        // with one comparison each while the heap holds no more than
        // was counted ahead.
        let added_length = text_length.saturating_sub(old_length);
        if added_length > MAX_TEXT_TOTAL - heap_state.live_bytes {
            return core::ptr::null_mut();
        }
        #[cfg(nphp_runtime)]
        if !crate::script_memory::check_block_memory(added_length) {
            return core::ptr::null_mut();
        }
        (*text_block).text_length = text_length as u32;
        heap_state.live_bytes = heap_state.live_bytes - old_length + text_length;
        #[cfg(nphp_runtime)]
        crate::script_memory::lower_block_memory();
        text_block
    }
}

/// [`reuse_text`] for a string nothing else uses, in a block of
/// [`LARGEST_KEPT_SIZE`] bytes at most: the same steps whether the new
/// string is as long as the old one or not, which a processor can't
/// guess for names made from numbers of a few digits. The bytes are
/// counted when they are no more than was counted ahead, and the bytes
/// counted ahead stay as they are (a few bytes less don't bring them
/// down; the next block given back does). `false`, with nothing done,
/// for anything else: [`reuse_text`] may still give the block.
///
/// # Safety
/// `heap_state` is the heap's only state, and `text_block` a live block
/// that nothing else uses, whose bytes the caller no longer needs when
/// this is `true`.
#[inline(always)]
pub unsafe fn resize_kept_text(
    heap_state: &mut HeapState,
    text_block: *mut TextBlock,
    text_length: u64,
) -> bool {
    // Safety: the caller gives a live block.
    unsafe {
        let block_size = u64::from((*text_block).block_size);
        if block_size > LARGEST_KEPT_SIZE || TEXT_HEADER_SIZE + text_length > block_size {
            return false;
        }
        // The block holds the old string, so the heap holds its bytes.
        let held_bytes = heap_state.live_bytes - u64::from((*text_block).text_length) + text_length;
        if held_bytes > MAX_TEXT_TOTAL {
            return false;
        }
        #[cfg(nphp_runtime)]
        if !crate::script_memory::check_counted_bytes(held_bytes) {
            return false;
        }
        (*text_block).text_length = text_length as u32;
        heap_state.live_bytes = held_bytes;
        true
    }
}

/// The bytes of a string's block.
///
/// # Safety
/// `text_block` is a live block.
pub unsafe fn find_text_bytes(text_block: *mut TextBlock) -> *mut u8 {
    // Safety: the bytes follow the header in the same block.
    unsafe { (text_block as *mut u8).add(TEXT_HEADER_SIZE as usize) }
}

/// One more place uses the string.
///
/// # Safety
/// `text_block` is a live block.
pub unsafe fn retain_text(text_block: *mut TextBlock) {
    // Safety: the caller gives a live block. The count can't reach
    // STATIC_COUNT: that would take 2^64 places.
    unsafe {
        if (*text_block).reference_count != STATIC_COUNT {
            (*text_block).reference_count += 1;
        }
    }
}

/// One place lets go of the string; the last one frees it.
///
/// # Safety
/// `text_block` is a live block of this heap.
pub unsafe fn release_text(heap_state: &mut HeapState, text_block: *mut TextBlock) {
    // Safety: the caller gives a live block of this heap, used by the
    // place that lets go of it; once freed, its size gives back its
    // class, and its first 8 bytes become the list's link.
    unsafe {
        let reference_count = (*text_block).reference_count;
        if reference_count == STATIC_COUNT {
            return;
        }
        if reference_count > 1 {
            (*text_block).reference_count = reference_count - 1;
            return;
        }
        heap_state.live_bytes -= u64::from((*text_block).text_length);
        #[cfg(nphp_runtime)]
        crate::script_memory::lower_block_memory();
        let block_size = u64::from((*text_block).block_size);
        give_block(heap_state, text_block as *mut u8, block_size);
    }
}

/// The size class of a block of `block_size` bytes (at most
/// [`LARGEST_CLASS_SIZE`]).
#[inline(always)]
const fn find_class(block_size: u64) -> usize {
    if block_size <= EXACT_CLASS_SIZE {
        return (block_size as usize).saturating_sub(1) / 8;
    }
    let size_bits = 63 - (block_size - 1).leading_zeros();
    let step_number = (block_size - 1 - (1 << size_bits)) >> (size_bits - 2);
    16 + (size_bits as usize - 7) * 4 + step_number as usize
}

/// The size of the blocks of a class.
#[inline(always)]
const fn find_class_size(class_index: usize) -> u64 {
    if class_index < 16 {
        return (class_index as u64 + 1) * 8;
    }
    let size_bits = 7 + (class_index as u64 - 16) / 4;
    let step_number = (class_index as u64 - 16) % 4 + 1;
    (1 << size_bits) + step_number * (1 << (size_bits - 2))
}

const _: () = assert!(find_class(LARGEST_CLASS_SIZE) == CLASS_COUNT - 1);
const _: () = assert!(find_class_size(CLASS_COUNT - 1) == LARGEST_CLASS_SIZE);
// Every size is a multiple of 8: `copy_whole_text` writes up to the next one.
const _: () = {
    assert!(TEXT_HEADER_SIZE.is_multiple_of(8));
    let mut class_index = 0;
    while class_index < CLASS_COUNT {
        assert!(find_class_size(class_index).is_multiple_of(8));
        class_index += 1;
    }
};

/// `mmap` of `map_size` bytes to read and write; 0 when it fails.
unsafe fn map_memory(map_size: u64) -> u64 {
    let map_result: i64;
    // Safety: `mmap` with no address and no file only adds a mapping.
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") 9i64 => map_result,
            in("rdi") 0u64,
            in("rsi") map_size,
            in("rdx") 3u64, // PROT_READ | PROT_WRITE
            in("r10") 0x22u64, // MAP_PRIVATE | MAP_ANONYMOUS
            in("r8") -1i64,
            in("r9") 0u64,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack),
        );
    }
    if map_result < 0 { 0 } else { map_result as u64 }
}

/// `mremap`: the mapping made `grown_size` bytes, moved when there is no
/// room after it; 0 when it fails, and then it is as it was.
unsafe fn remap_memory(map_address: u64, map_size: u64, grown_size: u64) -> u64 {
    let map_result: i64;
    // Safety: the caller gives a mapping map_memory made, whole, and uses
    // only the address this gives from now on.
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") 25i64 => map_result,
            in("rdi") map_address,
            in("rsi") map_size,
            in("rdx") grown_size,
            in("r10") 1u64, // MREMAP_MAYMOVE
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack),
        );
    }
    if map_result < 0 { 0 } else { map_result as u64 }
}

/// `madvise` that whole pages of the heap's own are not needed: Linux
/// takes their memory, and gives pages of zeros when they are used
/// again.
unsafe fn release_pages(page_address: u64, page_size: u64) {
    // Safety: the caller gives whole pages of a mapping of the heap's
    // that nothing uses.
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") 28i64 => _,
            in("rdi") page_address,
            in("rsi") page_size,
            in("rdx") 4u64, // MADV_DONTNEED
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack),
        );
    }
}

unsafe fn unmap_memory(map_address: u64, map_size: u64) {
    // Safety: the caller gives a mapping map_memory made, whole, which
    // nothing uses any more.
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") 11i64 => _,
            in("rdi") map_address,
            in("rsi") map_size,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack),
        );
    }
}

#[cfg(test)]
mod text_heap_tests {
    use super::*;

    /// Freed blocks are used again: making and dropping a string many
    /// times leaves the heap as it was.
    #[test]
    fn frees_unused_strings() {
        let mut heap_state = HeapState::default();
        for text_length in [0, 5, 8, 100, 5000, 2 << 20] {
            // Safety: a heap of the test's own.
            let first_block = unsafe { allocate_text(&mut heap_state, text_length) };
            assert!(!first_block.is_null());
            assert_eq!(heap_state.live_bytes, text_length);
            // Safety: the block was just made, and is let go of once.
            unsafe { release_text(&mut heap_state, first_block) };
            assert_eq!(heap_state.live_bytes, 0);
            for _ in 0..1000 {
                // Safety: a heap of the test's own.
                let text_block = unsafe { allocate_text(&mut heap_state, text_length) };
                if text_length + TEXT_HEADER_SIZE <= LARGEST_CLASS_SIZE {
                    assert_eq!(text_block, first_block, "{text_length}");
                }
                // Safety: the block holds `text_length` bytes, and is let
                // go of once.
                unsafe {
                    core::ptr::write_bytes(find_text_bytes(text_block), b'x', text_length as usize);
                    release_text(&mut heap_state, text_block);
                }
            }
        }
        assert_eq!(heap_state.live_bytes, 0);
    }

    /// A freed block is taken out of its list for other use, the
    /// smallest of the sizes asked for first, and never one outside
    /// them; the heap then gives it to nobody else.
    #[test]
    fn takes_freed_blocks() {
        let mut heap_state = HeapState::default();
        // Safety: a heap of the test's own, whose blocks are given back
        // once, with the size they were asked with.
        unsafe {
            assert!(
                take_freed_block(&mut heap_state, 1024, 64 * 1024)
                    .0
                    .is_null()
            );
            let small_block = take_block(&mut heap_state, 600);
            let middle_block = take_block(&mut heap_state, 3000);
            let large_block = take_block(&mut heap_state, 20_000);
            let huge_block = take_block(&mut heap_state, 100_000);
            give_block(&mut heap_state, huge_block, 100_000);
            give_block(&mut heap_state, large_block, 20_000);
            give_block(&mut heap_state, middle_block, 3000);
            give_block(&mut heap_state, small_block, 600);
            assert_eq!(
                take_freed_block(&mut heap_state, 1024, 64 * 1024),
                (middle_block, find_given_size(3000))
            );
            assert_eq!(
                take_freed_block(&mut heap_state, 1024, 64 * 1024),
                (large_block, find_given_size(20_000))
            );
            assert!(
                take_freed_block(&mut heap_state, 1024, 64 * 1024)
                    .0
                    .is_null()
            );
            // What was taken is no longer the heap's to give; the others
            // still are.
            assert_ne!(take_block(&mut heap_state, 3000), middle_block);
            assert_ne!(take_block(&mut heap_state, 20_000), large_block);
            assert_eq!(take_block(&mut heap_state, 600), small_block);
            assert_eq!(take_block(&mut heap_state, 100_000), huge_block);
        }
    }

    /// The largest block takes a whole piece and no more: the blocks after
    /// it are in another one, with none over it.
    #[test]
    fn keeps_blocks_in_their_piece() {
        let mut heap_state = HeapState::default();
        let mut taken_ranges: Vec<(u64, u64)> = Vec::new();
        for needed_size in [
            LARGEST_CLASS_SIZE,
            64,
            LARGEST_CLASS_SIZE,
            LARGEST_CLASS_SIZE / 2,
            LARGEST_CLASS_SIZE / 2,
            64,
        ] {
            // Safety: a heap of the test's own, whose blocks nothing uses.
            let block_address = unsafe { take_block(&mut heap_state, needed_size) } as u64;
            assert_ne!(block_address, 0);
            assert!(heap_state.piece_next <= heap_state.piece_end);
            let block_end = block_address + find_given_size(needed_size);
            for (taken_start, taken_end) in &taken_ranges {
                assert!(block_end <= *taken_start || *taken_end <= block_address);
            }
            taken_ranges.push((block_address, block_end));
        }
    }

    /// Memory for small pieces is what a list grew out of before it is
    /// new memory: a list that doubles five times leaves five blocks,
    /// and the pieces asked for meanwhile are cut from those, so the
    /// heap cuts nothing new for them.
    #[test]
    fn cuts_pieces_from_freed_blocks() {
        const PIECE_SIZE: u64 = 16 * 1024;
        let mut heap_state = HeapState::default();
        // Safety: a heap of the test's own, whose blocks are given back
        // once, with the size they were asked with.
        unsafe {
            // With nothing freed, a new block of the size asked for.
            let (first_piece, first_size) =
                take_piece_block(&mut heap_state, 1024, 64 * 1024, PIECE_SIZE);
            assert!(!first_piece.is_null());
            assert_eq!(first_size, PIECE_SIZE);
            let mut list_size = 1500;
            let mut list_block = take_block(&mut heap_state, list_size);
            let mut left_sizes = Vec::new();
            for _ in 0..5 {
                let grown_block = take_block(&mut heap_state, list_size * 2);
                give_block(&mut heap_state, list_block, list_size);
                left_sizes.push(find_given_size(list_size));
                list_block = grown_block;
                list_size *= 2;
            }
            let cut_end = heap_state.piece_next;
            for left_size in left_sizes {
                let (piece_block, piece_size) =
                    take_piece_block(&mut heap_state, 1024, 64 * 1024, PIECE_SIZE);
                assert!(!piece_block.is_null());
                assert_eq!(piece_size, left_size);
            }
            assert_eq!(heap_state.piece_next, cut_end, "no new memory was cut");
            // The lists are empty again: new memory.
            let (last_piece, last_size) =
                take_piece_block(&mut heap_state, 1024, 64 * 1024, PIECE_SIZE);
            assert!(!last_piece.is_null());
            assert_eq!(last_size, PIECE_SIZE);
            assert_eq!(heap_state.piece_next, cut_end + PIECE_SIZE);
        }
    }

    /// A string that grows keeps its bytes, in its block while there is
    /// room, then in a block half as large again at least, then in
    /// larger mappings; the bytes it holds are counted.
    #[test]
    fn grows_strings() {
        let mut heap_state = HeapState::default();
        // Safety (here and below): a heap of the test's own, and blocks
        // used once, with room for the bytes written.
        let mut small_block = unsafe { allocate_text(&mut heap_state, 4) };
        assert_eq!(
            unsafe { grow_text(&mut heap_state, small_block, 8) },
            small_block
        );
        assert_eq!(heap_state.live_bytes, 8);
        unsafe { core::ptr::write_bytes(find_text_bytes(small_block), b'a', 8) };
        // Byte by byte up to 200,000: copied a few times, not each time.
        let mut move_count = 0;
        for text_length in 9..=200_000 {
            let grown_block = unsafe { grow_text(&mut heap_state, small_block, text_length) };
            assert!(!grown_block.is_null());
            move_count += usize::from(grown_block != small_block);
            small_block = grown_block;
            unsafe {
                assert_eq!(u64::from((*small_block).text_length), text_length);
                assert!(TEXT_HEADER_SIZE + text_length <= u64::from((*small_block).block_size));
                *find_text_bytes(small_block).add(text_length as usize - 1) = b'b';
            }
            assert_eq!(heap_state.live_bytes, text_length);
        }
        assert!(move_count < 40, "{move_count}");
        unsafe {
            let text_bytes = core::slice::from_raw_parts(find_text_bytes(small_block), 200_000);
            assert!(text_bytes[..8].iter().all(|text_byte| *text_byte == b'a'));
            assert!(text_bytes[8..].iter().all(|text_byte| *text_byte == b'b'));
        }
        unsafe { release_text(&mut heap_state, small_block) };
        assert_eq!(heap_state.live_bytes, 0);
        let mut text_length = 2 << 20;
        let mut large_block = unsafe { allocate_text(&mut heap_state, text_length) };
        for step_number in 0..50 {
            let last_length = text_length as usize;
            text_length += 100_000;
            unsafe {
                *find_text_bytes(large_block).add(last_length - 1) = step_number;
                large_block = grow_text(&mut heap_state, large_block, text_length);
                assert!(!large_block.is_null());
                assert_eq!(
                    *find_text_bytes(large_block).add(last_length - 1),
                    step_number
                );
                *find_text_bytes(large_block).add(text_length as usize - 1) = 0;
            }
            assert_eq!(heap_state.live_bytes, text_length);
        }
        let too_long = MAX_TEXT_TOTAL + 1;
        assert!(unsafe { grow_text(&mut heap_state, large_block, too_long) }.is_null());
        unsafe { release_text(&mut heap_state, large_block) };
        assert_eq!(heap_state.live_bytes, 0);
    }

    /// An array's memory made larger keeps its bytes, from the smallest
    /// block to mappings of its own.
    #[test]
    fn extends_blocks() {
        let mut heap_state = HeapState::default();
        let mut byte_count = 48;
        // Safety (here and below): a heap of the test's own, and memory
        // of the size it was last asked for.
        let mut block_address = unsafe { take_block(&mut heap_state, byte_count) };
        unsafe { core::ptr::write_bytes(block_address, 7, byte_count as usize) };
        while byte_count < 64 << 20 {
            let next_count = byte_count * 2 - 16;
            block_address =
                unsafe { extend_block(&mut heap_state, block_address, byte_count, next_count) };
            assert!(!block_address.is_null());
            unsafe {
                assert_eq!(*block_address, 7);
                assert_eq!(*block_address.add(byte_count as usize - 1), 7);
                core::ptr::write_bytes(block_address, 7, next_count as usize);
            }
            byte_count = next_count;
        }
        unsafe { give_block(&mut heap_state, block_address, byte_count) };
    }

    /// A block is used again only for a string that would get one of its
    /// size, or a shorter one when it is of 64 bytes, and only when
    /// nothing else uses it; the bytes are counted.
    #[test]
    fn reuses_blocks_of_the_same_size() {
        let mut heap_state = HeapState::default();
        // Safety (here and below): a heap of the test's own.
        let text_block = unsafe { allocate_text(&mut heap_state, 48) };
        for text_length in [48, 9, 30, 8, 0, 10] {
            let reused_block = unsafe { reuse_text(&mut heap_state, text_block, text_length) };
            assert_eq!(reused_block, text_block, "{text_length}");
            assert_eq!(u64::from(unsafe { (*text_block).text_length }), text_length);
            assert_eq!(heap_state.live_bytes, text_length);
        }
        for text_length in [49, 100_000] {
            assert!(unsafe { reuse_text(&mut heap_state, text_block, text_length) }.is_null());
        }
        for text_length in [3, 48, 48, 0, 12] {
            assert!(unsafe { resize_kept_text(&mut heap_state, text_block, text_length) });
            assert_eq!(u64::from(unsafe { (*text_block).text_length }), text_length);
            assert_eq!(heap_state.live_bytes, text_length);
        }
        assert!(!unsafe { resize_kept_text(&mut heap_state, text_block, 49) });
        assert!(unsafe { resize_kept_text(&mut heap_state, text_block, 10) });
        let long_block = unsafe { allocate_text(&mut heap_state, 100) };
        assert!(!unsafe { resize_kept_text(&mut heap_state, long_block, 100) });
        for text_length in [0, 8, 40, 105] {
            assert!(unsafe { reuse_text(&mut heap_state, long_block, text_length) }.is_null());
        }
        assert_eq!(
            unsafe { reuse_text(&mut heap_state, long_block, 45) },
            long_block
        );
        unsafe { release_text(&mut heap_state, long_block) };
        unsafe { retain_text(text_block) };
        assert!(unsafe { reuse_text(&mut heap_state, text_block, 10) }.is_null());
        assert_eq!(heap_state.live_bytes, 10);
        unsafe {
            release_text(&mut heap_state, text_block);
            release_text(&mut heap_state, text_block);
        }
        assert_eq!(heap_state.live_bytes, 0);
    }

    #[test]
    fn counts_uses() {
        let mut heap_state = HeapState::default();
        // Safety: a heap of the test's own.
        let text_block = unsafe { allocate_text(&mut heap_state, 3) };
        // Safety: the block is live until its second release, and its
        // count is read before that.
        unsafe {
            retain_text(text_block);
            release_text(&mut heap_state, text_block);
            assert_eq!((*text_block).reference_count, 1);
            assert_eq!(heap_state.live_bytes, 3);
            release_text(&mut heap_state, text_block);
        }
        assert_eq!(heap_state.live_bytes, 0);
        // A string written in the script is never freed.
        let mut static_block = TextBlock {
            reference_count: STATIC_COUNT,
            text_length: 2,
            block_size: 0,
        };
        // Safety: a block of the stack, whose count says it is never freed.
        unsafe {
            retain_text(&mut static_block);
            release_text(&mut heap_state, &mut static_block);
        }
        assert_eq!(static_block.reference_count, STATIC_COUNT);
    }

    /// Past MAX_TEXT_TOTAL, no block is given.
    #[test]
    fn refuses_too_many_bytes() {
        let mut heap_state = HeapState::default();
        // Safety (here and below): a heap of the test's own.
        assert!(unsafe { allocate_text(&mut heap_state, MAX_TEXT_TOTAL + 1) }.is_null());
        heap_state.live_bytes = MAX_TEXT_TOTAL - 10;
        assert!(unsafe { allocate_text(&mut heap_state, 11) }.is_null());
        assert!(!unsafe { allocate_text(&mut heap_state, 10) }.is_null());
    }

    #[test]
    fn finds_size_classes() {
        assert_eq!(find_class(1), 0);
        assert_eq!(find_class(32), 3);
        assert_eq!(find_class(33), 4);
        assert_eq!(find_class(LARGEST_CLASS_SIZE), CLASS_COUNT - 1);
        // Each of PHP's own sizes is one of the heap's, so a block is never
        // larger than PHP's would be; and each size is the class of its
        // own blocks.
        let php_sizes = [
            8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 448,
            512, 640, 768, 896, 1024, 1280, 1536, 1792, 2048, 2560, 3072,
        ];
        for php_size in php_sizes {
            assert_eq!(find_class_size(find_class(php_size)), php_size);
        }
        for class_index in 0..CLASS_COUNT {
            let class_size = find_class_size(class_index);
            assert_eq!(find_class(class_size), class_index);
            assert_eq!(
                find_class(class_size + 1).min(CLASS_COUNT - 1),
                (class_index + 1).min(CLASS_COUNT - 1)
            );
            // Never over a quarter larger than what it holds, from 64 bytes up.
            if class_index >= 8 {
                let least_size = find_class_size(class_index - 1) + 1;
                assert!(class_size * 4 <= least_size * 5, "{class_size}");
            }
        }
        for (needed_size, given_size) in [
            (1, 8),
            (24, 24),
            (25, 32),
            (128, 128),
            (129, 160),
            (161, 192),
            (256, 256),
            (257, 320),
            (513, 640),
            (LARGEST_CLASS_SIZE - 1, LARGEST_CLASS_SIZE),
        ] {
            assert_eq!(find_given_size(needed_size), given_size, "{needed_size}");
        }
        // Each size holds what it is for, and the one before doesn't.
        for needed_size in 1..=LARGEST_CLASS_SIZE {
            let class_index = find_class(needed_size);
            assert!(find_class_size(class_index) >= needed_size);
            assert!(class_index == 0 || find_class_size(class_index - 1) < needed_size);
        }
    }
}
