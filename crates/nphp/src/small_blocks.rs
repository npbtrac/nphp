//! Small pieces of memory, given and taken back in a few steps: reading
//! code makes and frees thousands of them, and code from `eval` and
//! included files is read while the script runs. A freed piece goes to a
//! list of its size and is the next one given; pieces of every size are
//! cut from the same larger ones, which are kept.

/// The largest piece kept in lists, in bytes.
pub const LARGEST_SMALL_SIZE: usize = 512;
/// Sizes are whole numbers of these, and so are addresses.
pub const SMALL_STEP_SIZE: usize = 16;
const LIST_COUNT: usize = LARGEST_SMALL_SIZE / SMALL_STEP_SIZE;

/// Whether memory of this size and alignment is kept in lists.
#[inline(always)]
pub fn is_small_size(byte_count: usize, alignment: usize) -> bool {
    byte_count <= LARGEST_SMALL_SIZE && alignment <= SMALL_STEP_SIZE
}

/// The list for `byte_count` bytes (1 to [`LARGEST_SMALL_SIZE`]).
#[inline(always)]
pub fn find_small_list(byte_count: usize) -> usize {
    // 0 bytes are never asked for; they would share the first list.
    byte_count.saturating_sub(1) / SMALL_STEP_SIZE
}

/// The lists. All zeros is none.
pub struct SmallBlocks {
    /// The first free piece of each size, or null; its first 8 bytes are
    /// the address of the next.
    free_items: [*mut u8; LIST_COUNT],
    /// What is left of the larger piece that new ones are cut from.
    spare_start: *mut u8,
    spare_size: usize,
}

impl SmallBlocks {
    pub const EMPTY_LISTS: SmallBlocks = SmallBlocks {
        free_items: [core::ptr::null_mut(); LIST_COUNT],
        spare_start: core::ptr::null_mut(),
        spare_size: 0,
    };

    /// A piece of `byte_count` bytes, on 16 bytes; null when there is none
    /// to give: a larger one must be added first.
    #[inline(always)]
    pub fn take_block(&mut self, byte_count: usize) -> *mut u8 {
        let list_index = find_small_list(byte_count);
        let free_block = self.free_items[list_index];
        if !free_block.is_null() {
            // Safety: a piece in a list is free, at least 16 bytes long and
            // on 16 bytes, and its first 8 bytes are the next one's
            // address, which `give_block` wrote.
            self.free_items[list_index] = unsafe { *(free_block as *const *mut u8) };
            return free_block;
        }
        let block_size = (list_index + 1) * SMALL_STEP_SIZE;
        if self.spare_size < block_size {
            return core::ptr::null_mut();
        }
        let new_block = self.spare_start;
        // Safety: the spare piece has at least `block_size` bytes.
        self.spare_start = unsafe { new_block.add(block_size) };
        self.spare_size -= block_size;
        new_block
    }

    /// Takes back a piece of `byte_count` bytes.
    ///
    /// # Safety
    /// `small_block` is a piece [`SmallBlocks::take_block`] gave, of these
    /// or other lists, for a size of the same list; nothing uses it any
    /// more.
    #[inline(always)]
    pub unsafe fn give_block(&mut self, small_block: *mut u8, byte_count: usize) {
        let list_index = find_small_list(byte_count);
        // Safety: the piece is free, at least 16 bytes long and on 16
        // bytes.
        unsafe { *(small_block as *mut *mut u8) = self.free_items[list_index] };
        self.free_items[list_index] = small_block;
    }

    /// Adds a larger piece to cut new ones from. What is left of the last
    /// goes to a list.
    ///
    /// # Safety
    /// The piece is memory nothing else uses, on 16 bytes, for as long as
    /// the lists and what they give are used.
    pub unsafe fn add_piece(&mut self, piece_start: *mut u8, piece_size: usize) {
        let left_size = self.spare_size / SMALL_STEP_SIZE * SMALL_STEP_SIZE;
        if left_size > 0 {
            // What is left is less than was asked for: a small size.
            let left_start = self.spare_start;
            // Safety: it is the end of a larger piece, given to nobody.
            unsafe { self.give_block(left_start, left_size) };
        }
        self.spare_start = piece_start;
        self.spare_size = piece_size;
    }
}

#[cfg(test)]
mod small_blocks_tests {
    use super::{LARGEST_SMALL_SIZE, SmallBlocks, is_small_size};

    /// Pieces don't overlap, are on 16 bytes, and a freed one is given
    /// again for its size.
    #[test]
    fn gives_freed_blocks_again() {
        let mut piece_bytes = vec![0u128; 4096];
        let mut small_blocks = SmallBlocks::EMPTY_LISTS;
        assert!(small_blocks.take_block(1).is_null());
        // Safety: the vector is kept until the end, and only used here.
        unsafe { small_blocks.add_piece(piece_bytes.as_mut_ptr() as *mut u8, 65_536) };
        let mut given_items: Vec<(usize, usize)> = Vec::new();
        for byte_count in (1..=LARGEST_SMALL_SIZE).step_by(7) {
            let small_block = small_blocks.take_block(byte_count) as usize;
            assert!(small_block != 0 && small_block.is_multiple_of(16));
            assert!(given_items.iter().all(|&(other_block, other_size)| {
                small_block + byte_count <= other_block || other_block + other_size <= small_block
            }));
            given_items.push((small_block, byte_count));
        }
        for &(small_block, byte_count) in &given_items {
            // Safety: given above, and not used again.
            unsafe { small_blocks.give_block(small_block as *mut u8, byte_count) };
        }
        for &(small_block, byte_count) in given_items.iter().rev() {
            assert_eq!(small_blocks.take_block(byte_count) as usize, small_block);
        }
        assert!(is_small_size(512, 16) && !is_small_size(513, 8) && !is_small_size(8, 32));
    }
}
