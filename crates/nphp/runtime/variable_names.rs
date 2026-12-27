//! Variables found by name (`$$name`, `${...}`), in a compiled
//! program: part of the runtime's piece for names (`names_runtime.rs`).
//!
//! A scope that finds variables by name has a table of its variables'
//! names, written by nphp in the program's constant data, and a hidden
//! cell after its temporary values. The table is: how many names, the
//! hidden cell's slot, then for each name (sorted by its bytes) where its
//! bytes are from the table's start, their length, and the variable's
//! slot; the names' bytes follow. A name the table doesn't have is a
//! variable the scope makes by name: they are kept in a hash table the
//! hidden cell points at ([`STORE_TAG`]), which the end of a function
//! lets go of.
//!
//! The messages are those of interpreter mode: both write them with
//! `value_rules.rs`.

use crate::array_blocks::ArrayValue;
use crate::array_items::ItemValue;
use crate::native_layout::{
    ARRAY_TAG, INTEGER_TAG, NULL_TAG, REFERENCE_TAG, STORE_TAG, TEXT_TAG, UNSET_TAG,
};
use crate::php_messages::{E_WARNING, NoticeList};
use crate::reference_blocks::ReferenceValue;
use crate::text_heap::{self, TextBlock};
use crate::value_cells::{
    FATAL_KIND, OWN_LIMIT_KIND, ValueCell, allocate_uncounted, copy_cell, find_held_cell,
    keep_message, keep_notices, read_cell_words, read_tag, release_uncounted, release_value, view_cell,
    write_failure, write_stop,
};
use crate::value_rules::{
    MAX_NAMED_VARIABLES, NameFailure, OperationFailure, ValueBuffer, check_special_name,
    NAME_TABLE_ENTRY_SIZE, NAME_TABLE_HEADER_SIZE, SPECIAL_NAME_FLAG, find_index_place,
    format_value,
    hash_name_bytes, is_same_name,
};

/// The bytes before a name table's entries: how many, the hidden
/// cell's slot, then where its index is, the shift that gives a hash's
/// place in it and the mask of its places.
const TABLE_HEADER_SIZE: usize = NAME_TABLE_HEADER_SIZE;
/// A name table's entry: the name's offset and length, the slot, and the
/// highest half of the name's hash.
const TABLE_ENTRY_SIZE: usize = NAME_TABLE_ENTRY_SIZE;
/// The places of a new hash table; a power of two.
const FIRST_CAPACITY: u64 = 8;

/// The start of the hash table of a scope's variables made by name; its
/// entries follow, as many as `entry_capacity`.
#[repr(C)]
struct NameStore {
    entry_capacity: u64,
    used_count: u64,
    /// The string block the table is in, which the heap doesn't count.
    store_block: u64,
    header_padding: u64,
}

/// A variable made by name. A place with no name block is free.
#[repr(C)]
struct StoredVariable {
    /// The name's hash, but for its lowest [`ORDER_BITS`] bits: the
    /// name's place in the order they were added.
    name_hash: u64,
    /// The name's bytes, in a string block the heap doesn't count
    /// (interpreter mode keeps names apart from strings too).
    name_block: u64,
    value_cell: ValueCell,
}

/// A table has fewer names than these bits count.
const ORDER_BITS: u32 = 21;
const _: () = assert!(MAX_NAMED_VARIABLES < 1 << ORDER_BITS);
const _: () = assert!(crate::value_rules::MAX_CONSTANTS < 1 << ORDER_BITS);
const _: () = assert!(core::mem::size_of::<NameStore>() == 32);
const _: () = assert!(core::mem::size_of::<StoredVariable>() == 32);

/// How many names a [`NameSiteCache`] keeps.
const SITE_ENTRY_COUNT: usize = 4;
/// The length a [`SiteKey`] has for the whole number on the right of a
/// joined name.
const NUMBER_KEY_LENGTH: u64 = u64::MAX;

/// A name of 1 to 16 bytes, in two words (the last 8 bytes, which may
/// overlap the first 8, or 0), or the whole number of a joined name.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct SiteKey {
    name_head: u64,
    name_tail: u64,
    name_length: u64,
}

impl SiteKey {
    /// The entry that may be this name's, chosen with no jump: where a
    /// name that changes with every turn is can't be guessed.
    #[inline(always)]
    fn choose_entry(&self, entry_items: &[SiteEntry; SITE_ENTRY_COUNT]) -> usize {
        entry_items
            .iter()
            .enumerate()
            .fold(0, |chosen_index, (entry_index, site_entry)| {
                let is_same = (site_entry.site_key.name_head ^ self.name_head)
                    | (site_entry.site_key.name_tail ^ self.name_tail)
                    == 0;
                chosen_index | (usize::from(is_same).wrapping_neg() & entry_index)
            })
            % SITE_ENTRY_COUNT
    }
}

/// A cell a place found for a name, in the frame at `frame_base`, while
/// the tables of variables made by name had the shape `store_shape`.
#[repr(C)]
#[derive(Clone, Copy)]
struct SiteEntry {
    site_key: SiteKey,
    frame_base: u64,
    store_shape: u64,
    found_cell: u64,
}

/// What one place that reads or writes a variable by name found for its
/// last [`SITE_ENTRY_COUNT`] names (since improvement 15.2), in the
/// program's memory ([`crate::native_layout::NAME_SITE_SIZE`] bytes, all
/// zeros at the start: no names); a fifth takes the oldest's place. A
/// cell is used only for the same name, the same frame and the same
/// [`crate::native_layout::NAME_SHAPE_ADDRESS`]: a frame's own slots
/// never move, and the cells of a table of variables made by name move
/// only when it grows or is let go of, which changes the shape.
#[repr(C)]
pub struct NameSiteCache {
    entry_items: [SiteEntry; SITE_ENTRY_COUNT],
    next_index: u64,
    cache_padding: u64,
}

const _: () = assert!(
    core::mem::size_of::<NameSiteCache>() == crate::native_layout::NAME_SITE_SIZE as usize
);

/// The shape of the tables of variables made by name now.
fn read_store_shape() -> u64 {
    // Safety: the field is in the program's memory, always mapped.
    unsafe { *(crate::native_layout::NAME_SHAPE_ADDRESS as *const u64) }
}

/// A new shape: a table grew or was let go of, and the cells places kept
/// in it are not used again.
fn change_store_shape() {
    // Safety: as in [`read_store_shape`].
    unsafe {
        let shape_field = crate::native_layout::NAME_SHAPE_ADDRESS as *mut u64;
        *shape_field = (*shape_field).wrapping_add(1);
    }
}

/// The 1 to 8 bytes of `name_bytes` as the low bytes of a word, the
/// rest 0: two reads that may overlap, with nothing written to memory
/// first (a copy into 8 bytes read back as a word waits for the copy's
/// small writes, about 5 nanoseconds each time).
#[inline(always)]
fn read_short_word(name_bytes: &[u8]) -> u64 {
    let name_length = name_bytes.len();
    let first_byte = name_bytes.as_ptr();
    // Safety: each read lies inside the 1 to 8 bytes of the slice.
    unsafe {
        if name_length >= 4 {
            let low_half = u64::from((first_byte as *const u32).read_unaligned());
            let high_half =
                u64::from((first_byte.add(name_length - 4) as *const u32).read_unaligned());
            low_half | high_half << ((name_length - 4) * 8)
        } else if name_length >= 2 {
            let low_half = u64::from((first_byte as *const u16).read_unaligned());
            let high_half =
                u64::from((first_byte.add(name_length - 2) as *const u16).read_unaligned());
            low_half | high_half << ((name_length - 2) * 8)
        } else {
            u64::from(*first_byte)
        }
    }
}

/// The key of a name's bytes; `None` for an empty one or one past 16
/// bytes, which no place keeps.
fn create_site_key(name_bytes: &[u8]) -> Option<SiteKey> {
    let name_length = name_bytes.len();
    let (name_head, name_tail) = match name_length {
        1..=8 => (read_short_word(name_bytes), 0),
        9..=16 => (
            u64::from_le_bytes(name_bytes[..8].try_into().ok()?),
            u64::from_le_bytes(name_bytes[name_length - 8..].try_into().ok()?),
        ),
        _ => return None,
    };
    Some(SiteKey {
        name_head,
        name_tail,
        name_length: name_length as u64,
    })
}

/// The key of the string in `name_cell`; `None` for any other value.
///
/// # Safety
/// `name_cell` is a cell with a value.
unsafe fn read_cell_key(name_cell: *const ValueCell) -> Option<SiteKey> {
    if read_tag(name_cell) != TEXT_TAG {
        return None;
    }
    // Safety: a string's payload is its block, and its bytes follow the
    // header.
    let name_bytes = unsafe {
        let text_block = (*name_cell).cell_payload as *mut TextBlock;
        core::slice::from_raw_parts(
            text_heap::find_text_bytes(text_block),
            (*text_block).text_length as usize,
        )
    };
    create_site_key(name_bytes)
}

/// The key of the whole number on the right of a joined name.
fn create_number_key(right_cell: *const ValueCell) -> Option<SiteKey> {
    // Safety: the caller passes a cell; only a whole number's payload is
    // read.
    (read_tag(right_cell) == INTEGER_TAG).then(|| SiteKey {
        name_head: unsafe { (*right_cell).cell_payload },
        name_tail: 0,
        name_length: NUMBER_KEY_LENGTH,
    })
}

/// The cell `site_cache` kept for `site_key` in the frame at
/// `frame_base`, if the shape is the same.
///
/// # Safety
/// `site_cache` is a place's cache in the program's memory.
#[inline(always)]
unsafe fn find_site_cell(
    site_cache: *const NameSiteCache,
    site_key: SiteKey,
    frame_base: *mut ValueCell,
) -> Option<*mut ValueCell> {
    let store_shape = read_store_shape();
    // Safety: as the caller promises.
    let entry_items = unsafe { &(*site_cache).entry_items };
    let is_kept = |site_entry: &&SiteEntry| {
        site_entry.site_key == site_key
            && site_entry.frame_base == frame_base as u64
            && site_entry.store_shape == store_shape
    };
    Some(&entry_items[site_key.choose_entry(entry_items)])
        .filter(is_kept)
        .or_else(|| entry_items.iter().find(is_kept))
        .map(|site_entry| site_entry.found_cell as *mut ValueCell)
}

/// The cell `site_cache` kept for the whole number of `site_key`
/// ([`create_number_key`]) in the frame at `frame_base`, if the shape is
/// the same: a number has one entry it may be in
/// ([`keep_number_cell`]), so nothing is searched.
///
/// # Safety
/// `site_cache` is a place's cache in the program's memory.
#[inline(always)]
unsafe fn find_number_cell(
    site_cache: *const NameSiteCache,
    site_key: SiteKey,
    frame_base: *mut ValueCell,
) -> Option<*mut ValueCell> {
    // Safety: as the caller promises.
    let site_entry =
        unsafe { &(*site_cache).entry_items[site_key.name_head as usize % SITE_ENTRY_COUNT] };
    (site_entry.site_key == site_key
        && site_entry.frame_base == frame_base as u64
        && site_entry.store_shape == read_store_shape())
    .then_some(site_entry.found_cell as *mut ValueCell)
}

/// Keeps the cell found for the whole number of `site_key`, in the entry
/// [`find_number_cell`] looks at.
///
/// # Safety
/// `site_cache` is a place's cache in the program's memory.
unsafe fn keep_number_cell(
    site_cache: *mut NameSiteCache,
    site_key: SiteKey,
    frame_base: *mut ValueCell,
    found_cell: *mut ValueCell,
) {
    // Safety: as the caller promises.
    let site_cache = unsafe { &mut *site_cache };
    site_cache.entry_items[site_key.name_head as usize % SITE_ENTRY_COUNT] = SiteEntry {
        site_key,
        frame_base: frame_base as u64,
        store_shape: read_store_shape(),
        found_cell: found_cell as u64,
    };
}

/// Keeps the cell found for `site_key`, in place of the oldest.
///
/// # Safety
/// `site_cache` is a place's cache in the program's memory.
unsafe fn keep_site_cell(
    site_cache: *mut NameSiteCache,
    site_key: SiteKey,
    frame_base: *mut ValueCell,
    found_cell: *mut ValueCell,
) {
    // Safety: as the caller promises.
    let site_cache = unsafe { &mut *site_cache };
    let store_shape = read_store_shape();
    // Its own old entry first: a name is in one entry only.
    let entry_index = site_cache
        .entry_items
        .iter()
        .position(|site_entry| site_entry.site_key == site_key)
        .unwrap_or_else(|| {
            let next_index = site_cache.next_index as usize % SITE_ENTRY_COUNT;
            site_cache.next_index = (next_index as u64 + 1) % SITE_ENTRY_COUNT as u64;
            next_index
        });
    site_cache.entry_items[entry_index] = SiteEntry {
        site_key,
        frame_base: frame_base as u64,
        store_shape,
        found_cell: found_cell as u64,
    };
}

/// `$$name` is read with no warning.
const QUIET_FLAG: u64 = 1;

/// An array `$$name` reads is taken out of its variable, to be given back
/// once it is changed.
const TAKEN_FLAG: u64 = 2;

/// The variable is the script's own, which `$GLOBALS[<name>]` names: its
/// warning says so.
const GLOBAL_FLAG: u64 = 4;

/// Moves the array of the variable at `found_cell` to `target_cell`, or
/// copies a value of another type.
///
/// # Safety
/// Both are cells, the variable's with a value.
#[inline(never)]
unsafe fn take_found_cell(target_cell: *mut ValueCell, found_cell: *mut ValueCell) {
    // Safety: the caller's promise; the variable's use of its array goes
    // to the target, and the empty array needs no count.
    unsafe {
        if read_tag(found_cell) == ARRAY_TAG {
            release_value(target_cell);
            *target_cell = ValueCell {
                cell_payload: (*found_cell).cell_payload,
                cell_tag: u64::from(ARRAY_TAG),
            };
            (*found_cell).cell_payload = ArrayValue::create_empty().into_address();
        } else {
            copy_cell(target_cell, found_cell);
        }
    }
}

/// `target = $$name`: the variable of the frame at `frame_base`, whose
/// names are in `name_table`, named by the text of `name_cell`. 0 (one
/// with no value is `null`, and its warning is kept unless `read_flags`
/// has [`QUIET_FLAG`]), or the message's length. With [`TAKEN_FLAG`] an
/// array is moved, and the variable has `[]`.
///
/// # Safety
/// `target_cell` and `name_cell` are cells, the name has a value;
/// `frame_base` is the frame's first slot; `name_table` is its table.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_read_by_name(
    target_cell: *mut ValueCell,
    name_cell: *const ValueCell,
    frame_base: *mut ValueCell,
    name_table: *const u8,
    read_flags: u64,
    site_cache: *mut NameSiteCache,
) -> u64 {
    // Safety: the compiled code passes the name's cell and its place's
    // cache; a kept cell is one of the frame or of its table now.
    unsafe {
        if let Some(site_key) = read_cell_key(name_cell)
            && let Some(found_cell) = find_site_cell(site_cache, site_key, frame_base)
            && read_tag(found_cell) != UNSET_TAG
        {
            let found_cell = find_held_cell(found_cell);
            if read_flags & TAKEN_FLAG != 0 {
                take_found_cell(target_cell, found_cell);
            } else {
                copy_cell(target_cell, found_cell);
            }
            return 0;
        }
        read_by_name_slowly(
            target_cell,
            name_cell,
            (frame_base, name_table),
            read_flags,
            site_cache,
        )
    }
}

/// [`nphp_read_by_name`] with a search; keeps the cell it found.
///
/// # Safety
/// As [`nphp_read_by_name`].
#[inline(never)]
unsafe fn read_by_name_slowly(
    target_cell: *mut ValueCell,
    name_cell: *const ValueCell,
    (frame_base, name_table): (*mut ValueCell, *const u8),
    read_flags: u64,
    site_cache: *mut NameSiteCache,
) -> u64 {
    let mut value_buffer = ValueBuffer::default();
    let notice_list = NoticeList::default();
    // Safety: the compiled code passes the name's cell; a text cell's
    // payload is its block, any other tag is read without its payload as
    // a pointer.
    let name_bytes = format_value(unsafe { view_cell(name_cell) }, &mut value_buffer, &notice_list);
    keep_notices(&notice_list);
    if let Err(name_failure) = check_special_name(name_bytes, false) {
        return write_name_failure(name_failure);
    }
    let name_hash = hash_name(name_bytes);
    let found_cell = match find_hashed_slot(name_bytes, name_hash, name_table) {
        // Safety: the slot is one nphp wrote in the frame's table, a cell
        // of the frame at `frame_base`.
        Some(variable_slot) => unsafe { frame_base.add(variable_slot as usize) },
        None => {
            // Safety: the hidden cell's slot is in the table's header, a
            // cell of the frame too.
            let store_cell = unsafe { frame_base.add(read_table_number(name_table, 4) as usize) };
            // Safety: the hidden cell is unset or points at the frame's
            // hash table (only this piece gives it [`STORE_TAG`]).
            unsafe { find_hashed_cell(store_cell, name_bytes, name_hash) }
                .unwrap_or(core::ptr::null_mut())
        }
    };
    if found_cell.is_null() || read_tag(found_cell) == UNSET_TAG {
        if read_flags & QUIET_FLAG == 0 {
            keep_message(E_WARNING, |message_writer| {
                if read_flags & GLOBAL_FLAG != 0 {
                    NameFailure::UnsetGlobal(name_bytes).write_message(message_writer)
                } else {
                    NameFailure::UnsetName(name_bytes).write_message(message_writer)
                }
            });
        }
        // Safety: the target is the compiled code's cell; the name's bytes
        // (maybe of the target's own string) are not used after this.
        unsafe {
            release_value(target_cell);
            (*target_cell) = ValueCell {
                cell_payload: 0,
                cell_tag: u64::from(NULL_TAG),
            };
        }
        return 0;
    }
    if let Some(site_key) = create_site_key(name_bytes) {
        // Safety: the place's cache; the cell found is the frame's or its
        // table's.
        unsafe { keep_site_cell(site_cache, site_key, frame_base, found_cell) };
    }
    // Safety: both are cells with values; `copy_cell` counts the string
    // once more before letting go of the target's, so they may be the same.
    unsafe {
        let found_cell = find_held_cell(found_cell);
        if read_flags & TAKEN_FLAG != 0 {
            take_found_cell(target_cell, found_cell);
        } else {
            copy_cell(target_cell, found_cell);
        }
    }
    0
}

/// The longest name [`nphp_read_by_joined_name`] puts together on the
/// stack.
const JOINED_NAME_SIZE: usize = 64;

/// `target = ${'<text>' . $right}`, when the joined name is read nowhere
/// else: the name is put together on the stack, with no string made. 0
/// when the variable was found and copied; 1, with nothing done, when it
/// has no value, the right side is not a whole number or a string, or the
/// name doesn't fit: the join and the read then run as written, with
/// PHP's messages.
///
/// # Safety
/// `target_cell` and `right_cell` are cells, the right one with a value;
/// `left_bytes` is `left_length` bytes of constant data; `frame_base` is
/// the frame's first slot; `name_table` is its table.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_read_by_joined_name(
    target_cell: *mut ValueCell,
    right_cell: *const ValueCell,
    frame_base: *mut ValueCell,
    name_table: *const u8,
    left_part: *const u64,
    site_cache: *mut NameSiteCache,
) -> u64 {
    // Safety: the compiled code passes the right side's cell and its
    // place's cache; a kept cell is one of the frame or of its table now.
    unsafe {
        if let Some(site_key) = create_number_key(right_cell)
            && let Some(found_cell) = find_number_cell(site_cache, site_key, frame_base)
            && read_tag(found_cell) != UNSET_TAG
        {
            copy_cell(target_cell, find_held_cell(found_cell));
            return 0;
        }
        // The left part's length, then its bytes, in constant data.
        read_joined_slowly(
            target_cell,
            right_cell,
            (frame_base, name_table),
            (left_part.add(1) as *const u8, *left_part),
            site_cache,
        )
    }
}

/// [`nphp_read_by_joined_name`] with a search; keeps the cell it found.
///
/// # Safety
/// As [`nphp_read_by_joined_name`]; `left_bytes` is `left_length` bytes
/// of constant data.
#[inline(never)]
unsafe fn read_joined_slowly(
    target_cell: *mut ValueCell,
    right_cell: *const ValueCell,
    frame_parts: (*mut ValueCell, *const u8),
    left_parts: (*const u8, u64),
    site_cache: *mut NameSiteCache,
) -> u64 {
    // Safety: the caller's promise.
    let found_cell = unsafe { find_joined_cell(right_cell, frame_parts, left_parts, site_cache) };
    if found_cell.is_null() {
        return 1;
    }
    // Safety: both are cells with values.
    unsafe { copy_cell(target_cell, find_held_cell(found_cell)) };
    0
}

/// `${'<text>' . $right} += $added`, when the joined name and the sum are
/// read nowhere else: the name is put together on the stack, with no
/// string made, and the sum is written where the variable is. 0 when it
/// was; 1, with nothing done, when the variable or what is added is no
/// whole number, the sum is none, or [`nphp_read_by_joined_name`] would
/// give 1: the join, the read, the addition and the write then run as
/// written, with PHP's messages.
///
/// # Safety
/// As [`nphp_read_by_joined_name`]; `added_cell` is a cell.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_add_by_joined_name(
    added_cell: *const ValueCell,
    right_cell: *const ValueCell,
    frame_base: *mut ValueCell,
    name_table: *const u8,
    left_part: *const u64,
    site_cache: *mut NameSiteCache,
) -> u64 {
    // Safety: the compiled code passes the cells and its place's cache; a
    // kept cell is one of the frame or of its table now.
    unsafe {
        if read_tag(added_cell) != INTEGER_TAG {
            return 1;
        }
        let kept_cell = match create_number_key(right_cell) {
            Some(site_key) => find_number_cell(site_cache, site_key, frame_base),
            None => None,
        };
        let found_cell = match kept_cell {
            Some(kept_cell) => kept_cell,
            // The left part's length, then its bytes, in constant data.
            None => find_joined_cell(
                right_cell,
                (frame_base, name_table),
                (left_part.add(1) as *const u8, *left_part),
                site_cache,
            ),
        };
        if found_cell.is_null() || read_tag(found_cell) != INTEGER_TAG {
            return 1;
        }
        let held_number = (*found_cell).cell_payload as i64;
        match held_number.checked_add((*added_cell).cell_payload as i64) {
            Some(number_sum) => {
                (*found_cell).cell_payload = number_sum as u64;
                0
            }
            None => 1,
        }
    }
}

/// The cell of the variable `'<text>' . $right` names, kept for the
/// number on the right; null when there is none with a value, the right
/// side is not a whole number or a string, or the name doesn't fit.
///
/// # Safety
/// As [`nphp_read_by_joined_name`]; `left_bytes` is `left_length` bytes
/// of constant data.
#[inline(never)]
unsafe fn find_joined_cell(
    right_cell: *const ValueCell,
    (frame_base, name_table): (*mut ValueCell, *const u8),
    (left_bytes, left_length): (*const u8, u64),
    site_cache: *mut NameSiteCache,
) -> *mut ValueCell {
    let mut value_buffer = ValueBuffer::default();
    let right_bytes = match read_tag(right_cell) {
        // Safety: the right cell has a value of that type.
        TEXT_TAG | INTEGER_TAG => {
            let notice_list = NoticeList::default();
            format_value(unsafe { view_cell(right_cell) }, &mut value_buffer, &notice_list)
        }
        _ => return core::ptr::null_mut(),
    };
    let left_length = left_length as usize;
    let name_length = left_length + right_bytes.len();
    if name_length > JOINED_NAME_SIZE {
        return core::ptr::null_mut();
    }
    let mut name_buffer = [0u8; JOINED_NAME_SIZE];
    // Safety: the caller gives `left_length` bytes of constant data, and
    // both parts fit in the buffer.
    unsafe {
        crate::runtime_support::copy_text_part(name_buffer.as_mut_ptr(), left_bytes, left_length);
        crate::runtime_support::copy_text_part(
            name_buffer.as_mut_ptr().add(left_length),
            right_bytes.as_ptr(),
            right_bytes.len(),
        );
    }
    let name_bytes = &name_buffer[..name_length];
    if check_special_name(name_bytes, false).is_err() {
        return core::ptr::null_mut();
    }
    let name_hash = hash_name(name_bytes);
    let found_cell = match find_hashed_slot(name_bytes, name_hash, name_table) {
        // Safety: as in [`nphp_read_by_name`].
        Some(variable_slot) => unsafe { frame_base.add(variable_slot as usize) },
        None => {
            // Safety: as in [`nphp_read_by_name`].
            let store_cell = unsafe { frame_base.add(read_table_number(name_table, 4) as usize) };
            // Safety: as in [`nphp_read_by_name`].
            unsafe { find_hashed_cell(store_cell, name_bytes, name_hash) }
                .unwrap_or(core::ptr::null_mut())
        }
    };
    if found_cell.is_null() || read_tag(found_cell) == UNSET_TAG {
        return core::ptr::null_mut();
    }
    if let Some(site_key) = create_number_key(right_cell) {
        // Safety: as in [`read_by_name_slowly`].
        unsafe { keep_number_cell(site_cache, site_key, frame_base, found_cell) };
    }
    found_cell
}

/// `$$name = source`: the variable of the frame at `frame_base`, whose
/// names are in `name_table`, named by the text of `name_cell`, gets a
/// copy of the value; it is made when the frame has none of that name.
/// 0, or the message's length.
///
/// # Safety
/// `source_cell` and `name_cell` are cells with values; `frame_base` is
/// the frame's first slot; `name_table` is its table.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_write_by_name(
    source_cell: *const ValueCell,
    name_cell: *const ValueCell,
    frame_base: *mut ValueCell,
    name_table: *const u8,
    _unused_value: u64,
    site_cache: *mut NameSiteCache,
) -> u64 {
    // Safety: as in [`nphp_read_by_name`]; a variable with no value (after
    // `unset`) is written the same way the search would write it.
    unsafe {
        if let Some(site_key) = read_cell_key(name_cell)
            && let Some(found_cell) = find_site_cell(site_cache, site_key, frame_base)
        {
            copy_cell(find_held_cell(found_cell), source_cell);
            return 0;
        }
        write_by_name_slowly(source_cell, name_cell, (frame_base, name_table), site_cache)
    }
}

/// [`nphp_write_by_name`] with a search; keeps the cell it found or made.
///
/// # Safety
/// As [`nphp_write_by_name`].
#[inline(never)]
unsafe fn write_by_name_slowly(
    source_cell: *const ValueCell,
    name_cell: *const ValueCell,
    (frame_base, name_table): (*mut ValueCell, *const u8),
    site_cache: *mut NameSiteCache,
) -> u64 {
    let mut value_buffer = ValueBuffer::default();
    let notice_list = NoticeList::default();
    // Safety: as in [`nphp_read_by_name`].
    let name_bytes = format_value(unsafe { view_cell(name_cell) }, &mut value_buffer, &notice_list);
    keep_notices(&notice_list);
    if let Err(name_failure) = check_special_name(name_bytes, true) {
        return write_name_failure(name_failure);
    }
    let name_hash = hash_name(name_bytes);
    let site_key = create_site_key(name_bytes);
    if let Some(variable_slot) = find_hashed_slot(name_bytes, name_hash, name_table) {
        // Safety: the slot is a cell of the frame; the name's bytes are
        // not used after the copy, which may let go of the name's string.
        unsafe {
            let variable_cell = frame_base.add(variable_slot as usize);
            if let Some(site_key) = site_key {
                keep_site_cell(site_cache, site_key, frame_base, variable_cell);
            }
            copy_cell(find_held_cell(variable_cell), source_cell);
        }
        return 0;
    }
    // Safety: the hidden cell's slot is a cell of the frame.
    let store_cell = unsafe { frame_base.add(read_table_number(name_table, 4) as usize) };
    // Safety: the hidden cell is unset or points at the frame's table.
    match unsafe { make_hashed_cell(store_cell, name_bytes, name_hash, MAX_NAMED_VARIABLES) } {
        // Safety: the stored cell was just made or found (after the table
        // grew, if it did, with the shape that change made); the source is
        // a cell of the frame, never one of the table that may have moved.
        Ok(stored_cell) => unsafe {
            if let Some(site_key) = site_key {
                keep_site_cell(site_cache, site_key, frame_base, stored_cell);
            }
            copy_cell(find_held_cell(stored_cell), source_cell)
        },
        Err(StoreFailure::TooManyNames) => return write_name_failure(NameFailure::TooManyNames),
        Err(StoreFailure::NoMemory) => return write_failure(crate::script_memory::find_text_failure()),
    }
    0
}

/// The link of a name that is a string this place found before, to a
/// variable that is a reference: `linked_cell` gets the reference, with no
/// call and nothing kept in memory. `false` for any other, with nothing
/// done.
///
/// # Safety
/// As [`nphp_link_by_name`].
#[inline(always)]
unsafe fn link_kept_name(
    linked_cell: *mut ValueCell,
    name_cell: *const ValueCell,
    frame_base: *mut ValueCell,
    site_cache: *const NameSiteCache,
) -> bool {
    if read_tag(name_cell) != TEXT_TAG {
        return false;
    }
    // Safety: a string's payload is its block, whose bytes follow the
    // header; each read lies inside the 8 to 16 bytes; the cells and the
    // cache are as the caller promises, and a reference's block is live.
    unsafe {
        let text_block = (*name_cell).cell_payload as *mut TextBlock;
        let name_length = (*text_block).text_length as usize;
        let first_byte: *const u8 = text_heap::find_text_bytes(text_block);
        let (name_head, name_tail) = if name_length.wrapping_sub(9) < 8 {
            (
                (first_byte as *const u64).read_unaligned(),
                (first_byte.add(name_length - 8) as *const u64).read_unaligned(),
            )
        } else if name_length.wrapping_sub(1) < 8 {
            let name_bytes = core::slice::from_raw_parts(first_byte, name_length);
            (read_short_word(name_bytes), 0)
        } else {
            return false;
        };
        let site_key = SiteKey {
            name_head,
            name_tail,
            name_length: name_length as u64,
        };
        let entry_items = &(*site_cache).entry_items;
        let site_entry = &entry_items[site_key.choose_entry(entry_items)];
        // One jump for the five.
        if (site_entry.site_key.name_head ^ name_head)
            | (site_entry.site_key.name_tail ^ name_tail)
            | (site_entry.site_key.name_length ^ name_length as u64)
            | (site_entry.frame_base ^ frame_base as u64)
            | (site_entry.store_shape ^ read_store_shape())
            != 0
        {
            return false;
        }
        let variable_cell = site_entry.found_cell as *const ValueCell;
        if read_tag(variable_cell) != REFERENCE_TAG {
            return false;
        }
        let shared_address = (*variable_cell).cell_payload;
        let old_tag = read_tag(linked_cell);
        if old_tag == REFERENCE_TAG {
            // Also when it is the same one, which a random name makes hard
            // to guess: it has two uses then.
            let old_value = ReferenceValue::from_address((*linked_cell).cell_payload);
            if old_value.is_last() {
                core::mem::forget(old_value);
                return false;
            }
            old_value.end_quickly();
        } else if old_tag >= TEXT_TAG {
            return false;
        }
        let shared_value =
            core::mem::ManuallyDrop::new(ReferenceValue::from_address(shared_address));
        core::mem::forget(shared_value.share_quickly());
        *linked_cell = ValueCell {
            cell_payload: shared_address,
            cell_tag: u64::from(REFERENCE_TAG),
        };
    }
    true
}

/// With this flag of [`nphp_link_by_name`] the variable gets the reference.
const STORED_FLAG: u64 = 8;

/// The variable of the frame at `frame_base`, whose names are in
/// `name_table`, named by the text of `name_cell`, made with `null` when it
/// has no value: `linked_cell` gets its reference, or, with
/// [`STORED_FLAG`], it gets the one that is there, which goes. 0, or the
/// message's length.
///
/// # Safety
/// As [`nphp_write_by_name`]; with the flag `linked_cell` has a value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_link_by_name(
    linked_cell: *mut ValueCell,
    name_cell: *const ValueCell,
    frame_base: *mut ValueCell,
    name_table: *const u8,
    link_flags: u64,
    site_cache: *mut NameSiteCache,
) -> u64 {
    // Safety: the caller's promise.
    unsafe {
        if link_flags & STORED_FLAG == 0
            && link_kept_name(linked_cell, name_cell, frame_base, site_cache)
        {
            return 0;
        }
        link_any_name(linked_cell, name_cell, (frame_base, name_table), link_flags, site_cache)
    }
}

/// [`nphp_link_by_name`] of any name, the first time too.
///
/// # Safety
/// As there.
#[inline(never)]
unsafe fn link_any_name(
    linked_cell: *mut ValueCell,
    name_cell: *const ValueCell,
    (frame_base, name_table): (*mut ValueCell, *const u8),
    link_flags: u64,
    site_cache: *mut NameSiteCache,
) -> u64 {
    // The name may be a variable's that is a reference.
    // Safety: the caller passes a cell with a value.
    let name_cell: *const ValueCell = unsafe { find_held_cell(name_cell.cast_mut()) };
    // Safety: as in [`nphp_write_by_name`].
    let kept_cell = unsafe {
        read_cell_key(name_cell)
            .and_then(|site_key| find_site_cell(site_cache, site_key, frame_base))
    };
    let variable_cell = match kept_cell {
        Some(kept_cell) => kept_cell,
        // Safety: the caller's promise.
        None => match unsafe { make_named_cell(name_cell, (frame_base, name_table), site_cache) } {
            Ok(variable_cell) => variable_cell,
            Err(message_length) => return message_length,
        },
    };
    // Safety: both are cells of the program, never the same one.
    unsafe {
        if link_flags & STORED_FLAG == 0 {
            return share_named_cell(linked_cell, variable_cell);
        }
        // What a call gave that is no reference is only a value.
        let variable_cell = match read_tag(linked_cell) {
            REFERENCE_TAG => variable_cell,
            _ => find_held_cell(variable_cell),
        };
        let old_cell = ValueCell {
            cell_payload: (*variable_cell).cell_payload,
            cell_tag: (*variable_cell).cell_tag,
        };
        *variable_cell = ValueCell {
            cell_payload: (*linked_cell).cell_payload,
            cell_tag: (*linked_cell).cell_tag,
        };
        // The old value goes with the temporary one.
        *linked_cell = old_cell;
        release_value(linked_cell);
        (*linked_cell).cell_tag = u64::from(UNSET_TAG);
    }
    0
}

/// [`nphp_link_by_name`] for a name that is a string and that of no
/// variable of the function that runs, whose names are in `own_table`: 1;
/// 0 for any other, with nothing done, or the message's length.
///
/// # Safety
/// As [`nphp_link_by_name`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_link_plain_name(
    linked_cell: *mut ValueCell,
    name_cell: *const ValueCell,
    frame_base: *mut ValueCell,
    name_table: *const u8,
    own_table: *const u8,
    site_cache: *mut NameSiteCache,
) -> u64 {
    // Safety: the caller's promise; only a plain name is kept.
    unsafe {
        if link_kept_name(linked_cell, name_cell, frame_base, site_cache) {
            return 1;
        }
        link_any_plain(
            linked_cell,
            name_cell,
            (frame_base, name_table),
            own_table,
            site_cache,
        )
    }
}

/// [`nphp_link_plain_name`] of any name, the first time too.
///
/// # Safety
/// As there.
#[inline(never)]
unsafe fn link_any_plain(
    linked_cell: *mut ValueCell,
    name_cell: *const ValueCell,
    (frame_base, name_table): (*mut ValueCell, *const u8),
    own_table: *const u8,
    site_cache: *mut NameSiteCache,
) -> u64 {
    // Safety: the caller passes a cell with a value.
    let name_cell: *const ValueCell = unsafe { find_held_cell(name_cell.cast_mut()) };
    if read_tag(name_cell) != TEXT_TAG {
        return 0;
    }
    // Safety: as in [`nphp_write_by_name`]; only a plain name is kept.
    let kept_cell = unsafe {
        read_cell_key(name_cell)
            .and_then(|site_key| find_site_cell(site_cache, site_key, frame_base))
    };
    let variable_cell = match kept_cell {
        Some(kept_cell) => kept_cell,
        None => {
            let crate::value_rules::ValueView::TextBytes(name_bytes) = (unsafe { view_cell(name_cell) }) else {
                return 0;
            };
            if check_special_name(name_bytes, true).is_err()
                || find_table_slot(name_bytes, own_table).is_some()
            {
                return 0;
            }
            // Safety: the caller's promise.
            match unsafe { make_named_cell(name_cell, (frame_base, name_table), site_cache) } {
                Ok(variable_cell) => variable_cell,
                Err(message_length) => return message_length,
            }
        }
    };
    // Safety: both are cells of the program, never the same one.
    match unsafe { share_named_cell(linked_cell, variable_cell) } {
        0 => 1,
        message_length => message_length,
    }
}

/// The cell of the variable named by the text of `name_cell`, made when the
/// frame has none, or the length of the message of why it can't be.
///
/// # Safety
/// As [`nphp_link_by_name`].
#[inline(never)]
unsafe fn make_named_cell(
    name_cell: *const ValueCell,
    (frame_base, name_table): (*mut ValueCell, *const u8),
    site_cache: *mut NameSiteCache,
) -> Result<*mut ValueCell, u64> {
    let mut value_buffer = ValueBuffer::default();
    let notice_list = NoticeList::default();
    // Safety: as in [`nphp_read_by_name`].
    let name_bytes = format_value(unsafe { view_cell(name_cell) }, &mut value_buffer, &notice_list);
    keep_notices(&notice_list);
    check_special_name(name_bytes, true).map_err(write_name_failure)?;
    let name_hash = hash_name(name_bytes);
    let variable_cell = match find_hashed_slot(name_bytes, name_hash, name_table) {
        // Safety: the slot is a cell of the frame.
        Some(variable_slot) => unsafe { frame_base.add(variable_slot as usize) },
        None => {
            // Safety: the hidden cell is one of the frame, unset or pointing
            // at the frame's table.
            let made_cell = unsafe {
                let store_cell = frame_base.add(read_table_number(name_table, 4) as usize);
                make_hashed_cell(store_cell, name_bytes, name_hash, MAX_NAMED_VARIABLES)
            };
            made_cell.map_err(|store_failure| match store_failure {
                StoreFailure::TooManyNames => write_name_failure(NameFailure::TooManyNames),
                StoreFailure::NoMemory => write_failure(crate::script_memory::find_text_failure()),
            })?
        }
    };
    if let Some(site_key) = create_site_key(name_bytes) {
        // Safety: the place's cache; the cell is the frame's or its table's.
        unsafe { keep_site_cell(site_cache, site_key, frame_base, variable_cell) };
    }
    Ok(variable_cell)
}

/// `linked_cell` gets the reference of the variable at `variable_cell`, which
/// gets one of its value when it has none.
///
/// # Safety
/// Both are cells of the program.
unsafe fn share_named_cell(linked_cell: *mut ValueCell, variable_cell: *mut ValueCell) -> u64 {
    // Safety: the caller's promise; the variable's value goes to its
    // reference, and each use is one cell's.
    unsafe {
        if read_tag(variable_cell) != REFERENCE_TAG {
            if read_tag(variable_cell) == UNSET_TAG {
                (*variable_cell).cell_tag = u64::from(NULL_TAG);
            }
            let held_value = ItemValue::take_cell(read_cell_words(variable_cell));
            (*variable_cell).cell_tag = u64::from(UNSET_TAG);
            let Some(shared_value) = ReferenceValue::create_reference(held_value) else {
                return write_failure(crate::script_memory::find_text_failure());
            };
            *variable_cell = ValueCell {
                cell_payload: shared_value.into_address(),
                cell_tag: u64::from(REFERENCE_TAG),
            };
        }
        if read_tag(linked_cell) >= TEXT_TAG {
            copy_cell(linked_cell, variable_cell);
            return 0;
        }
        let shared_address = (*variable_cell).cell_payload;
        let shared_value =
            core::mem::ManuallyDrop::new(ReferenceValue::from_address(shared_address));
        core::mem::forget((*shared_value).share_quickly());
        *linked_cell = ValueCell {
            cell_payload: shared_address,
            cell_tag: u64::from(REFERENCE_TAG),
        };
    }
    0
}

/// `unset($$name)`: the variable of the frame at `frame_base`, whose names
/// are in `name_table`, named by the text of `name_cell`, has no value any
/// more, if the frame has it. 0, or the message's length.
///
/// # Safety
/// `name_cell` is a cell with a value; `frame_base` is the frame's first
/// slot; `name_table` is its table.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_unset_by_name(
    _source_cell: *const ValueCell,
    name_cell: *const ValueCell,
    frame_base: *mut ValueCell,
    name_table: *const u8,
) -> u64 {
    let mut value_buffer = ValueBuffer::default();
    let notice_list = NoticeList::default();
    // Safety: as in [`nphp_read_by_name`].
    let name_bytes = format_value(unsafe { view_cell(name_cell) }, &mut value_buffer, &notice_list);
    keep_notices(&notice_list);
    if let Err(name_failure) = check_special_name(name_bytes, false) {
        return write_name_failure(name_failure);
    }
    let found_cell = match find_table_slot(name_bytes, name_table) {
        // Safety: the slot is a cell of the frame.
        Some(variable_slot) => unsafe { frame_base.add(variable_slot as usize) },
        None => {
            // Safety: the hidden cell's slot is a cell of the frame, unset
            // or pointing at the frame's hash table.
            unsafe {
                let store_cell = frame_base.add(read_table_number(name_table, 4) as usize);
                find_stored_cell(store_cell, name_bytes).unwrap_or(core::ptr::null_mut())
            }
        }
    };
    if !found_cell.is_null() {
        // Safety: a variable's cell; the name's bytes, which may be its
        // own string's, are not used after this.
        unsafe {
            release_value(found_cell);
            (*found_cell).cell_tag = u64::from(UNSET_TAG);
        }
    }
    0
}

/// Lets go of the variables a scope made by name, at the end of its
/// function: the hidden cell is left with no value.
///
/// # Safety
/// `store_cell` is a scope's hidden cell.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_release_store(store_cell: *mut ValueCell) {
    if read_tag(store_cell) != STORE_TAG {
        return;
    }
    // Safety: the tag says the payload is a table this piece made; each
    // index is below its capacity, and the table is let go of once (the
    // cell is unset after).
    unsafe {
        let name_store = (*store_cell).cell_payload as *mut NameStore;
        for entry_index in 0..(*name_store).entry_capacity {
            let stored_variable = find_entry(name_store, entry_index);
            if (*stored_variable).name_block != 0 {
                release_value(&raw mut (*stored_variable).value_cell);
                release_uncounted((*stored_variable).name_block as *mut TextBlock);
            }
        }
        release_uncounted((*name_store).store_block as *mut TextBlock);
        (*store_cell).cell_tag = u64::from(UNSET_TAG);
    }
    change_store_shape();
}

/// Each variable a name table has: its name, and its slot.
pub(crate) fn list_table_variables(name_table: *const u8) -> impl Iterator<Item = (&'static [u8], u32)> {
    (0..read_table_number(name_table, 0) as usize)
        .map(move |entry_index| read_table_entry(name_table, entry_index))
}

/// The name and the slot of a name table's entry, below its count.
fn read_table_entry(name_table: *const u8, entry_index: usize) -> (&'static [u8], u32) {
    let entry_offset = TABLE_HEADER_SIZE + TABLE_ENTRY_SIZE * entry_index;
    // Safety: the entry is below the table's count, and its offset and
    // length are those nphp wrote for the name's bytes, in the constant
    // data, which lives as long as the program.
    let entry_name = unsafe {
        core::slice::from_raw_parts(
            name_table.add(read_table_number(name_table, entry_offset) as usize),
            (read_table_number(name_table, entry_offset + 4) & !SPECIAL_NAME_FLAG) as usize,
        )
    };
    (entry_name, read_table_number(name_table, entry_offset + 8))
}

/// How many variables the code of a name table's scope names: their
/// slots are the first ones of its frame.
pub(crate) fn count_table_names(name_table: *const u8) -> usize {
    read_table_number(name_table, 0) as usize
}

/// The slot of the hidden cell of the scope a name table is of.
pub(crate) fn find_store_slot(name_table: *const u8) -> u32 {
    read_table_number(name_table, 4)
}

/// Shows `visit_variable` each name the hash table `store_cell` points
/// at has, with its value cell.
///
/// # Safety
/// `store_cell` is unset or points at a table.
pub(crate) unsafe fn visit_stored_cells(
    store_cell: *mut ValueCell,
    mut visit_variable: impl FnMut(&[u8], *mut ValueCell),
) {
    if read_tag(store_cell) != STORE_TAG {
        return;
    }
    // Safety: the tag says the payload is a table this piece made; each
    // index is below its capacity, and a used place has its name's block.
    // `visit_variable` must not add names (which could move the table).
    unsafe {
        let name_store = (*store_cell).cell_payload as *mut NameStore;
        for entry_index in 0..(*name_store).entry_capacity {
            let stored_variable = find_entry(name_store, entry_index);
            let name_block = (*stored_variable).name_block as *mut TextBlock;
            if !name_block.is_null() {
                let name_bytes = core::slice::from_raw_parts(
                    text_heap::find_text_bytes(name_block),
                    (*name_block).text_length as usize,
                );
                visit_variable(name_bytes, &raw mut (*stored_variable).value_cell);
            }
        }
    }
}

/// [`visit_stored_cells`], in the order the names were added; `false`,
/// with nothing shown, when there is no memory for the order.
///
/// # Safety
/// As [`visit_stored_cells`]'s.
pub(crate) unsafe fn visit_ordered_cells(
    store_cell: *mut ValueCell,
    mut visit_variable: impl FnMut(&[u8], *mut ValueCell),
) -> bool {
    if read_tag(store_cell) != STORE_TAG {
        return true;
    }
    // Safety: as in [`visit_stored_cells`]; each used entry has another
    // place in the order, all below the count of the names, which is the
    // room the list of their entries has.
    unsafe {
        let name_store = (*store_cell).cell_payload as *mut NameStore;
        let used_count = (*name_store).used_count as usize;
        visit_in_order(
            used_count,
            |entry_items| {
                for entry_index in 0..(*name_store).entry_capacity {
                    let stored_variable = find_entry(name_store, entry_index);
                    if (*stored_variable).name_block != 0 {
                        let name_order = (*stored_variable).name_hash & ((1 << ORDER_BITS) - 1);
                        *entry_items.add(name_order as usize) = entry_index as u32;
                    }
                }
            },
            |entry_index| {
                let stored_variable = find_entry(name_store, u64::from(entry_index));
                let name_block = (*stored_variable).name_block as *mut TextBlock;
                let name_bytes = core::slice::from_raw_parts(
                    text_heap::find_text_bytes(name_block),
                    (*name_block).text_length as usize,
                );
                visit_variable(name_bytes, &raw mut (*stored_variable).value_cell);
            },
        )
    }
}

/// Shows `visit_index` the `index_count` numbers `fill_indexes` writes, in
/// order; `false` when there is no memory to keep them.
///
/// # Safety
/// `fill_indexes` writes each of the `index_count` numbers it is given
/// room for.
unsafe fn visit_in_order(
    index_count: usize,
    fill_indexes: impl FnOnce(*mut u32),
    mut visit_index: impl FnMut(u32),
) -> bool {
    if index_count == 0 {
        return true;
    }
    let index_block = allocate_uncounted(4 * index_count as u64);
    if index_block.is_null() {
        return false;
    }
    // Safety: the block, not null, has room for the numbers, all written
    // before they are read; it is given back once, after.
    unsafe {
        let index_items = text_heap::find_text_bytes(index_block) as *mut u32;
        fill_indexes(index_items);
        for item_index in 0..index_count {
            visit_index(*index_items.add(item_index));
        }
        release_uncounted(index_block);
    }
    true
}

/// Shows `visit_variable` each variable with a value of the frame at
/// `frame_base`, whose names are in `name_table`: those its code names, in
/// the order it does, then those made by name. `false` when there is no
/// memory for the order. `visit_variable` changes no variable.
///
/// # Safety
/// `frame_base` is the frame's first slot; `name_table` is its table.
pub(crate) unsafe fn visit_scope_variables(
    frame_base: *mut ValueCell,
    name_table: *const u8,
    mut visit_variable: impl FnMut(&[u8], *mut ValueCell),
) -> bool {
    let mut visit_variable = |name_bytes: &[u8], variable_cell: *mut ValueCell| {
        if crate::value_rules::is_listed_name(name_bytes) {
            visit_variable(name_bytes, variable_cell);
        }
    };
    let variable_count = read_table_number(name_table, 0) as usize;
    let find_entry_slot = |entry_index: usize| {
        read_table_number(
            name_table,
            TABLE_HEADER_SIZE + TABLE_ENTRY_SIZE * entry_index + 8,
        ) as usize
    };
    // A table whose entries are in the order of their slots, as a
    // function's is, needs no list of the order.
    let is_ordered = (0..variable_count).all(|entry_index| find_entry_slot(entry_index) == entry_index);
    // Safety: the names' slots are the first ones of the frame, from 0 up,
    // one for each; the hidden cell's slot is a cell of the frame.
    unsafe {
        let is_shown = if is_ordered {
            for entry_index in 0..variable_count {
                let variable_cell = frame_base.add(entry_index);
                if read_tag(variable_cell) != UNSET_TAG {
                    visit_variable(read_table_entry(name_table, entry_index).0, variable_cell);
                }
            }
            true
        } else {
            visit_in_order(
            variable_count,
            |entry_items| {
                for entry_index in 0..variable_count {
                    let entry_offset = TABLE_HEADER_SIZE + TABLE_ENTRY_SIZE * entry_index;
                    let variable_slot = read_table_number(name_table, entry_offset + 8);
                    *entry_items.add(variable_slot as usize) = entry_index as u32;
                }
            },
            |entry_index| {
                let (variable_name, variable_slot) =
                    read_table_entry(name_table, entry_index as usize);
                let variable_cell = frame_base.add(variable_slot as usize);
                if read_tag(variable_cell) != UNSET_TAG {
                    visit_variable(variable_name, variable_cell);
                }
            },
            )
        };
        is_shown && visit_ordered_cells(
            frame_base.add(find_store_slot(name_table) as usize),
            |variable_name, variable_cell| {
                if read_tag(variable_cell) != UNSET_TAG {
                    visit_variable(variable_name, variable_cell);
                }
            },
        )
    }
}

/// The script's own scope: its first slot, and its table of names; `None`
/// in a program that finds none of its variables by name.
pub(crate) fn find_global_scope() -> Option<(*mut ValueCell, *const u8)> {
    // Safety: the program stored them when it started, or has zeros there.
    let (frame_base, name_table) = unsafe {
        (
            *(crate::native_layout::GLOBAL_BASE_ADDRESS as *const *mut ValueCell),
            *(crate::native_layout::GLOBAL_TABLE_ADDRESS as *const *const u8),
        )
    };
    (!name_table.is_null()).then_some((frame_base, name_table))
}

/// Why a name can't be added to a hash table.
pub(crate) enum StoreFailure {
    /// It has as many as it may.
    TooManyNames,
    /// There is no memory for it.
    NoMemory,
}

/// The value cell of a name in the hash table `store_cell` points at,
/// if it has the name.
///
/// # Safety
/// `store_cell` is unset or points at a table.
pub(crate) unsafe fn find_stored_cell(
    store_cell: *mut ValueCell,
    name_bytes: &[u8],
) -> Option<*mut ValueCell> {
    // Safety: as the caller promises.
    unsafe { find_hashed_cell(store_cell, name_bytes, hash_name(name_bytes)) }
}

/// [`find_stored_cell`], written into its caller, for the hottest one.
///
/// # Safety
/// As [`find_stored_cell`]'s.
#[inline(always)]
pub(crate) unsafe fn find_stored_inline(
    store_cell: *mut ValueCell,
    name_bytes: &[u8],
) -> Option<*mut ValueCell> {
    // Safety: as the caller promises.
    unsafe { find_hashed_cell(store_cell, name_bytes, hash_name(name_bytes)) }
}

/// [`find_stored_cell`], with the name's hash.
///
/// # Safety
/// `store_cell` is unset or points at a table.
#[inline(always)]
unsafe fn find_hashed_cell(
    store_cell: *mut ValueCell,
    name_bytes: &[u8],
    name_hash: u64,
) -> Option<*mut ValueCell> {
    if read_tag(store_cell) != STORE_TAG {
        return None;
    }
    // Safety: the tag says the payload is a table this piece made.
    let name_store = unsafe { (*store_cell).cell_payload as *mut NameStore };
    // Safety: a table is never full (at most half).
    let (entry_index, is_found) = unsafe { find_stored_entry(name_store, name_hash, name_bytes) };
    // Safety: the index found is below the table's capacity.
    is_found.then(|| unsafe { &raw mut (*find_entry(name_store, entry_index)).value_cell })
}

/// The value cell of a name in the hash table `store_cell` points at
/// (made, with the table, when there is none), with no value when the
/// name is new. A table has at most `max_count` names.
///
/// # Safety
/// `store_cell` is unset or points at a table.
pub(crate) unsafe fn make_stored_cell(
    store_cell: *mut ValueCell,
    name_bytes: &[u8],
    max_count: usize,
) -> Result<*mut ValueCell, StoreFailure> {
    // Safety: as the caller promises.
    unsafe { make_hashed_cell(store_cell, name_bytes, hash_name(name_bytes), max_count) }
}

/// [`make_stored_cell`], with the name's hash.
///
/// # Safety
/// `store_cell` is unset or points at a table.
#[inline(always)]
unsafe fn make_hashed_cell(
    store_cell: *mut ValueCell,
    name_bytes: &[u8],
    name_hash: u64,
    max_count: usize,
) -> Result<*mut ValueCell, StoreFailure> {
    if read_tag(store_cell) != STORE_TAG {
        // Safety: the first capacity is a power of two.
        let name_store = unsafe { create_store(FIRST_CAPACITY) };
        if name_store.is_null() {
            return Err(StoreFailure::NoMemory);
        }
        // Safety: the caller passes the hidden cell, which holds no value
        // to let go of when it is not a table.
        unsafe {
            (*store_cell) = ValueCell {
                cell_payload: name_store as u64,
                cell_tag: u64::from(STORE_TAG),
            };
        }
    }
    // Safety: the cell points at a table now.
    let mut name_store = unsafe { (*store_cell).cell_payload as *mut NameStore };
    // Safety: a table is never full (at most half).
    let (mut entry_index, is_found) =
        unsafe { find_stored_entry(name_store, name_hash, name_bytes) };
    if !is_found {
        // Safety: the table's header.
        let used_count = unsafe { (*name_store).used_count };
        if used_count >= max_count as u64 {
            return Err(StoreFailure::TooManyNames);
        }
        // At most half full, so a search meets a free place soon.
        // Safety: the table's header.
        if (used_count + 1) * 2 > unsafe { (*name_store).entry_capacity } {
            // Safety: a table this piece made.
            name_store = unsafe { grow_store(name_store) };
            if name_store.is_null() {
                return Err(StoreFailure::NoMemory);
            }
            // Safety: the hidden cell; the old table was given back, so
            // the cell points at the new one from now on.
            unsafe { (*store_cell).cell_payload = name_store as u64 };
            // Safety: the grown table is at most half full.
            entry_index = unsafe { find_stored_entry(name_store, name_hash, name_bytes).0 };
        }
        let name_block = allocate_uncounted(name_bytes.len() as u64);
        if name_block.is_null() {
            return Err(StoreFailure::NoMemory);
        }
        // Safety: the block, not null, has room for the name; the free
        // place found is below the table's capacity.
        unsafe {
            core::ptr::copy_nonoverlapping(
                name_bytes.as_ptr(),
                text_heap::find_text_bytes(name_block),
                name_bytes.len(),
            );
            (*find_entry(name_store, entry_index)) = StoredVariable {
                name_hash: name_hash >> ORDER_BITS << ORDER_BITS | used_count,
                name_block: name_block as u64,
                value_cell: ValueCell {
                    cell_payload: 0,
                    cell_tag: u64::from(UNSET_TAG),
                },
            };
            (*name_store).used_count = used_count + 1;
        }
    }
    // Safety: the place found or filled is below the table's capacity.
    Ok(unsafe { &raw mut (*find_entry(name_store, entry_index)).value_cell })
}

/// Writes a name's failure at MESSAGE_ADDRESS; gives its length.
fn write_name_failure(name_failure: NameFailure<'_>) -> u64 {
    let stop_kind = if name_failure.is_thrown_error() {
        crate::php_messages::ThrownClass::Error as u8
    } else {
        OWN_LIMIT_KIND
    };
    write_stop(stop_kind, |message_writer| name_failure.write_message(message_writer))
}

/// A number of a name table, at `byte_offset`.
fn read_table_number(name_table: *const u8, byte_offset: usize) -> u32 {
    // Safety: the table is one nphp wrote in the constant data, and every
    // offset asked for is of its header or of an entry below its count.
    unsafe { core::ptr::read_unaligned(name_table.add(byte_offset) as *const u32) }
}

/// The slot of the variable a name table has for `name_bytes`.
pub(crate) fn find_table_slot(name_bytes: &[u8], name_table: *const u8) -> Option<u32> {
    find_hashed_slot(name_bytes, hash_name(name_bytes), name_table)
}

/// The slot of the variable a name table has for `name_bytes`, when the
/// name is a plain one (`is_plain_name` of the rules): `extract` has
/// nothing more to check of it.
pub(crate) fn find_plain_slot(name_bytes: &[u8], name_table: *const u8) -> Option<u32> {
    let entry_offset = find_hashed_entry(name_bytes, hash_name(name_bytes), name_table)?;
    (read_table_number(name_table, entry_offset + 4) & SPECIAL_NAME_FLAG == 0)
        .then(|| read_table_number(name_table, entry_offset + 8))
}

/// Whether a name table's entry for the slot `variable_slot` has the
/// plain name `name_parts` make together. Any slot may be asked for.
#[inline(always)]
pub(crate) fn is_plain_entry(
    name_table: *const u8,
    variable_slot: usize,
    name_parts: [&[u8]; 3],
) -> bool {
    // The entries are in the order of the slots.
    if variable_slot >= read_table_number(name_table, 0) as usize {
        return false;
    }
    let entry_offset = TABLE_HEADER_SIZE + TABLE_ENTRY_SIZE * variable_slot;
    let name_length = read_table_number(name_table, entry_offset + 4);
    if name_length & SPECIAL_NAME_FLAG != 0
        || read_table_number(name_table, entry_offset + 8) as usize != variable_slot
    {
        return false;
    }
    // Safety: as in [`read_table_entry`].
    let entry_name = unsafe {
        core::slice::from_raw_parts(
            name_table.add(read_table_number(name_table, entry_offset) as usize),
            name_length as usize,
        )
    };
    crate::scope_rules::is_joined_name(entry_name, name_parts)
}

/// [`find_table_slot`], with the name's hash.
#[inline(always)]
fn find_hashed_slot(name_bytes: &[u8], name_hash: u64, name_table: *const u8) -> Option<u32> {
    find_hashed_entry(name_bytes, name_hash, name_table)
        .map(|entry_offset| read_table_number(name_table, entry_offset + 8))
}

/// Where the entry of `name_bytes` is in a name table: the hash gives a
/// place of the table's index, which has an entry's number, or 0 for
/// none; a name that isn't one of the table's is told at once at most
/// places, and by the half of its hash an entry keeps at the others.
#[inline(always)]
fn find_hashed_entry(name_bytes: &[u8], name_hash: u64, name_table: *const u8) -> Option<usize> {
    let index_offset = read_table_number(name_table, 8) as usize;
    let index_mask = read_table_number(name_table, 16) as usize;
    let mut index_place =
        find_index_place(name_hash, read_table_number(name_table, 12)) & index_mask;
    loop {
        let entry_number = read_table_number(name_table, index_offset + 4 * index_place) as usize;
        if entry_number == 0 {
            return None;
        }
        let entry_offset = TABLE_HEADER_SIZE + TABLE_ENTRY_SIZE * (entry_number - 1);
        if read_table_number(name_table, entry_offset + 12) == (name_hash >> 32) as u32 {
            let name_length =
                (read_table_number(name_table, entry_offset + 4) & !SPECIAL_NAME_FLAG) as usize;
            // Safety: as in [`read_table_entry`].
            let entry_name = unsafe {
                core::slice::from_raw_parts(
                    name_table.add(read_table_number(name_table, entry_offset) as usize),
                    name_length,
                )
            };
            if is_same_name(entry_name, name_bytes) {
                return Some(entry_offset);
            }
        }
        index_place = (index_place + 1) & index_mask;
    }
}

/// A name's hash, for the tables of names and the hash tables.
#[inline(always)]
fn hash_name(name_bytes: &[u8]) -> u64 {
    hash_name_bytes(name_bytes)
}

/// The entry at `entry_index` of a hash table.
///
/// # Safety
/// `entry_index` is below the table's capacity.
unsafe fn find_entry(name_store: *mut NameStore, entry_index: u64) -> *mut StoredVariable {
    // Safety: the entries follow the header, which is one entry's size,
    // and the caller keeps the index below the capacity.
    unsafe { (name_store.add(1) as *mut StoredVariable).add(entry_index as usize) }
}

/// Where a name is in a hash table: (its place, true), or (the free place
/// it would take, false).
///
/// # Safety
/// `name_store` is a table, never full.
#[inline(always)]
unsafe fn find_stored_entry(
    name_store: *mut NameStore,
    name_hash: u64,
    name_bytes: &[u8],
) -> (u64, bool) {
    // Safety: the caller passes a table; its capacity is a power of two.
    let entry_capacity = unsafe { (*name_store).entry_capacity };
    let index_mask = entry_capacity - 1;
    // The highest bits: the hash's last product carries every byte of
    // the name up to them, where its lowest bits lose the bytes past the
    // fourth of each piece (`LIMIT_1` and `LIMIT_2` would share a place).
    let mut entry_index = name_hash >> (64 - entry_capacity.trailing_zeros());
    loop {
        // Safety: the index is masked below the capacity.
        let stored_variable = unsafe { find_entry(name_store, entry_index) };
        // Safety: an entry of the table.
        let name_block = unsafe { (*stored_variable).name_block } as *mut TextBlock;
        if name_block.is_null() {
            return (entry_index, false);
        }
        // Safety: an entry of the table.
        if (unsafe { (*stored_variable).name_hash } ^ name_hash) >> ORDER_BITS == 0 {
            // Safety: a used place's name block holds the name's bytes.
            let stored_name = unsafe {
                core::slice::from_raw_parts(
                    text_heap::find_text_bytes(name_block),
                    (*name_block).text_length as usize,
                )
            };
            if is_same_name(stored_name, name_bytes) {
                return (entry_index, true);
            }
        }
        entry_index = (entry_index + 1) & index_mask;
    }
}

/// A new, empty hash table of `entry_capacity` places, in a block of the
/// string heap (freed blocks are used again, so a function that makes
/// variables by name on each call asks Linux for nothing); null when
/// there is no memory for it.
///
/// # Safety
/// `entry_capacity` is a power of two.
unsafe fn create_store(entry_capacity: u64) -> *mut NameStore {
    let store_size = (entry_capacity + 1) * core::mem::size_of::<StoredVariable>() as u64;
    let store_block = allocate_uncounted(store_size);
    if store_block.is_null() {
        return core::ptr::null_mut();
    }
    // Safety: the block has room for the header and `entry_capacity`
    // entries, all zeroed (free) here.
    unsafe {
        let name_store = text_heap::find_text_bytes(store_block) as *mut NameStore;
        core::ptr::write_bytes(name_store as *mut u8, 0, store_size as usize);
        (*name_store).entry_capacity = entry_capacity;
        (*name_store).store_block = store_block as u64;
        name_store
    }
}

/// The same variables in a table twice as large; the old one is given
/// back. Null when there is no memory for it (the old one stays).
///
/// # Safety
/// `name_store` is a table.
unsafe fn grow_store(name_store: *mut NameStore) -> *mut NameStore {
    // Safety: the old table's entries are copied (names' blocks and
    // values move, nothing is counted twice) into a table twice as large,
    // which never fills; the old block is given back once, after.
    unsafe {
        let old_capacity = (*name_store).entry_capacity;
        let grown_store = create_store(old_capacity * 2);
        if grown_store.is_null() {
            return grown_store;
        }
        for entry_index in 0..old_capacity {
            let stored_variable = find_entry(name_store, entry_index);
            let name_block = (*stored_variable).name_block as *mut TextBlock;
            if name_block.is_null() {
                continue;
            }
            let stored_name = core::slice::from_raw_parts(
                text_heap::find_text_bytes(name_block),
                (*name_block).text_length as usize,
            );
            let (grown_index, _) =
                find_stored_entry(grown_store, (*stored_variable).name_hash, stored_name);
            core::ptr::copy_nonoverlapping(stored_variable, find_entry(grown_store, grown_index), 1);
        }
        (*grown_store).used_count = (*name_store).used_count;
        release_uncounted((*name_store).store_block as *mut TextBlock);
        change_store_shape();
        grown_store
    }
}

const _: () = assert!(TEXT_TAG != STORE_TAG);
