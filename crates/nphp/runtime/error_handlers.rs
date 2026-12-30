//! The error handler (`set_error_handler`) and the functions for the end
//! of the script (`register_shutdown_function`) of a compiled program
//! (epic 16, story 3): their state, which each piece of the runtime
//! builds this file to read and change. The state is a block of the
//! heap, at the address in `HANDLER_STATE_ADDRESS` (0 until a function
//! sets one). A handler is kept with the number of its function, found
//! when it is set, and its name, which `get_error_handler` gives: the
//! script's own string, shared, as PHP keeps it.

use crate::value_types::CallRule;
use crate::closure_blocks::ClosureView;
use crate::native_layout::{
    CALLED_CLOSURE_ADDRESS, CLOSURE_TAG,    CALL_RULE_ADDRESS, INTERNAL_PLACE_FLAG, PLACE_LENGTH_MASK, PLACE_PATH_OFFSET, STRICT_PLACE_FLAG,
    FALSE_TAG, HANDLER_CALL_ADDRESS, HANDLER_STATE_ADDRESS, INTEGER_TAG, PENDING_SIZE,
    RETURN_CELL_ADDRESS, TEXT_TAG, UNSET_TAG,
};
use crate::text_heap::{self, TextBlock, find_text_bytes};
use crate::php_messages::{E_USER_ERROR, ThrownClass, UNHANDLED_LEVELS};
use crate::value_cells::{
    FATAL_KIND, ValueCell, allocate_uncounted, copy_cell, find_heap_state, find_stop_kind,
    release_uncounted, release_value, write_failure, write_stop,
};
use crate::value_rules::{find_closure_address, MAX_HANDLER_DEPTH, OperationFailure, STACK_LIMIT_MESSAGE};

/// The function number of no handler.
pub const NO_HANDLER: i64 = i64::MIN;

/// What [`HandlerState::call_routine`] gives, in its low 2 bits: no
/// handler is set for the error's level, or it gave `false` (for both,
/// PHP prints its own line), it took the error, or its call failed or
/// the error ends the script (the length of the message is in the other
/// bits).
pub const HANDLER_NONE: u64 = 0;
pub const HANDLER_DECLINED: u64 = 1;
pub const HANDLER_TAKEN: u64 = 2;
pub const HANDLER_FAILED: u64 = 3;
pub const HANDLER_ANSWER_MASK: u64 = 3;

/// In the level of a message that waits: the handler had it and gave
/// `false`, so it is only printed.
pub const DECLINED_LEVEL_FLAG: i64 = 1 << 40;

/// The level of an entry that is no message, but what the operation that
/// gave the ones before it gives: its cell's address, then the value, a
/// cell. It is put there once they are shown.
pub const LATE_VALUE_FLAG: i64 = 1 << 41;
/// The level of what is no message: bytes a function prints once the
/// messages before them are (`text_cells.rs`).
pub const LATE_OUTPUT_FLAG: i64 = 1 << 42;

/// The routine that calls the handler (`error_level`, the bytes and the
/// length of the entry the runtime kept, the record of the error's
/// place, the frame there), in the piece of the runtime that made the
/// state: the piece every program carries doesn't carry it.
pub type ErrorHandlerRoutine = unsafe extern "C" fn(i64, *const u8, u64, *const u8, u64) -> u64;
/// The routine that runs the next function for the end (1 when it is the
/// first): gives 0 when none is left, 1 when one ran, or
/// [`HANDLER_FAILED`] with the length of the message.
pub type ShutdownRoutine = unsafe extern "C" fn(u64) -> u64;

/// The routine of the program that calls a function by its number
/// ([`HANDLER_CALL_ADDRESS`]): what it gives is in the return cell; it
/// gives 0, or the length of the message of why the call fails.
pub type HandlerCallRoutine =
    unsafe extern "C" fn(i64, *const ValueCell, u64, *const u8, u64) -> u64;

/// An error handler: its function, the levels it takes, and its name (a
/// string of the heap, which the entry holds one use of; null for no
/// handler).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HandlerEntry {
    pub function_number: i64,
    pub level_mask: i64,
    pub name_block: *mut TextBlock,
}

/// A function for the end: its number, and the values it is called with
/// (a block of cells, null for none).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ShutdownEntry {
    pub function_number: i64,
    pub argument_block: *mut TextBlock,
    pub argument_count: u64,
}

/// The state: the handler now, with the levels handlers take (which PHP
/// keeps apart from the handler: a handler's call takes the handler
/// away, not the levels, and they start as none), those
/// `set_error_handler` set before it (the latest last), the functions
/// for the end, the next of them to run, and whether they run.
#[repr(C)]
pub struct HandlerState {
    pub call_routine: ErrorHandlerRoutine,
    pub shutdown_routine: ShutdownRoutine,
    pub current_handler: HandlerEntry,
    handler_list: EntryList,
    shutdown_list: EntryList,
    shutdown_next: u64,
    is_shutting_down: u64,
    /// The full path last given to a handler, and the part below the root
    /// it was made from (in the program's places, which stay): the next
    /// warning in that file gives the same string.
    path_part: *const u8,
    path_part_length: u64,
    path_block: *mut TextBlock,
    /// How many calls of handlers run inside each other
    /// ([`MAX_HANDLER_DEPTH`]).
    handler_depth: u64,
    /// A block for the messages that wait (of [`PENDING_SIZE`] bytes,
    /// uncounted), kept once they were printed or given to the handler,
    /// for the next message; null for none.
    spare_pending: *mut TextBlock,
    /// The string of the last message a handler took, when the handler
    /// kept none of it (one use, the state's), for the next one; null
    /// for none.
    spare_message: *mut TextBlock,
}

/// A list of entries of one type, in a block of the heap that grows.
#[repr(C)]
struct EntryList {
    list_block: *mut TextBlock,
    item_count: u64,
    item_room: u64,
}

impl HandlerEntry {
    /// No handler.
    pub const fn create_empty() -> HandlerEntry {
        HandlerEntry {
            function_number: NO_HANDLER,
            level_mask: 0,
            name_block: core::ptr::null_mut(),
        }
    }

    /// A handler, with a copy of its name; none when there is no memory.
    pub fn create_entry(function_number: i64, level_mask: i64, name_bytes: &[u8]) -> Option<HandlerEntry> {
        // Safety: the program's only heap state.
        let name_block =
            unsafe { text_heap::allocate_text(find_heap_state(), name_bytes.len() as u64) };
        if name_block.is_null() {
            return None;
        }
        // Safety: the new block holds `name_bytes.len()` bytes.
        unsafe {
            core::ptr::copy_nonoverlapping(
                name_bytes.as_ptr(),
                find_text_bytes(name_block),
                name_bytes.len(),
            );
        }
        Some(HandlerEntry {
            function_number,
            level_mask,
            name_block,
        })
    }

    /// A handler named by the script's string `name_block`, shared: the
    /// entry takes one use of it, with no copy.
    ///
    /// # Safety
    /// `name_block` is a live string of the program's heap.
    pub unsafe fn create_shared(function_number: i64, level_mask: i64, name_block: *mut TextBlock) -> HandlerEntry {
        // Safety: the caller gives a live string.
        unsafe { text_heap::retain_text(name_block) };
        HandlerEntry {
            function_number,
            level_mask,
            name_block,
        }
    }

    /// The closure `function_number` is of, as a handler: the entry takes
    /// one use of it.
    pub fn create_closure(function_number: i64, level_mask: i64) -> HandlerEntry {
        if let Some(closure_address) = find_closure_address(function_number) {
            retain_closure(closure_address);
        }
        HandlerEntry {
            function_number,
            level_mask,
            ..HandlerEntry::create_empty()
        }
    }

    /// Where the handler's closure is, when it is one.
    pub fn find_closure(&self) -> Option<u64> {
        find_closure_address(self.function_number)
    }

    /// Whether this is a handler.
    pub fn is_handler(&self) -> bool {
        self.function_number != NO_HANDLER
    }

    /// The handler's name (empty for none).
    pub fn view_name(&self) -> &'static [u8] {
        if self.name_block.is_null() {
            return b"";
        }
        // Safety: the entry's own copy of the name, live until the entry
        // is let go of.
        unsafe {
            core::slice::from_raw_parts(
                find_text_bytes(self.name_block),
                (*self.name_block).text_length as usize,
            )
        }
    }

    /// Lets go of the name, or of the closure.
    pub fn release_entry(self) {
        release_function(self.function_number);
        if !self.name_block.is_null() {
            // Safety: the entry is taken by value, and the state keeps
            // each entry in one place only, so its use of the name is let
            // go of once.
            unsafe { text_heap::release_text(find_heap_state(), self.name_block) };
        }
    }
}

/// One more use of a closure.
pub fn retain_closure(closure_address: u64) {
    // Safety: whoever gives the address has a use of the closure.
    let closure_view = unsafe { ClosureView::from_address(closure_address) };
    let _ = closure_view.share_closure().into_address();
}

/// Lets go of the closure that `function_number` is of, if it is of one.
fn release_function(function_number: i64) {
    if let Some(closure_address) = find_closure_address(function_number) {
        let mut closure_cell = ValueCell {
            cell_payload: closure_address,
            cell_tag: u64::from(CLOSURE_TAG),
        };
        // Safety: the entry had a use of it, let go of once.
        unsafe { release_value(&raw mut closure_cell) };
    }
}

impl ShutdownEntry {
    /// The values' cells.
    pub fn find_cells(&self) -> *const ValueCell {
        if self.argument_block.is_null() {
            return core::ptr::null();
        }
        // Safety: the entry's own block of cells.
        unsafe { find_text_bytes(self.argument_block) as *const ValueCell }
    }

    /// Lets go of the values, and of the function when it is a closure.
    pub fn release_entry(self) {
        release_function(self.function_number);
        if self.argument_block.is_null() {
            return;
        }
        let argument_cells = self.find_cells() as *mut ValueCell;
        for argument_index in 0..self.argument_count as usize {
            // Safety: the block holds `argument_count` cells, each with a
            // value of its own (add_shutdown_call copied them).
            unsafe { release_value(argument_cells.add(argument_index)) };
        }
        // Safety: the entry is taken by value, and a function for the end
        // is taken from the list once, so the block is let go of once.
        unsafe { release_uncounted(self.argument_block) };
    }
}

impl HandlerState {
    /// Sets `new_handler` (no handler keeps the levels), and keeps the one
    /// before it for `restore_error_handler`. Gives false, changing
    /// nothing, when the memory limit leaves no room to keep it.
    pub fn push_handler(&mut self, mut new_handler: HandlerEntry) -> bool {
        if !crate::script_memory::reserve_memory(crate::script_memory::HANDLER_ENTRY_SIZE) {
            new_handler.release_entry();
            return false;
        }
        if !new_handler.is_handler() {
            new_handler.level_mask = self.current_handler.level_mask;
        }
        let old_handler = self.current_handler;
        // Safety: the handler list holds HandlerEntry items.
        if !unsafe { self.handler_list.push_item(old_handler) } {
            crate::script_memory::release_memory(crate::script_memory::HANDLER_ENTRY_SIZE);
            new_handler.release_entry();
            return false;
        }
        self.current_handler = new_handler;
        true
    }

    /// `restore_error_handler`: the handler set before this one (none
    /// when there is no other).
    pub fn pop_handler(&mut self) {
        // Safety: the handler list holds HandlerEntry items.
        let old_handler = match unsafe { self.handler_list.pop_item::<HandlerEntry>() } {
            Some(old_handler) => {
                crate::script_memory::release_memory(crate::script_memory::HANDLER_ENTRY_SIZE);
                old_handler
            }
            None => self.create_unset(),
        };
        core::mem::replace(&mut self.current_handler, old_handler).release_entry();
    }

    /// Takes the handler away while it runs (the levels stay).
    pub fn take_handler(&mut self) -> HandlerEntry {
        let unset_handler = self.create_unset();
        core::mem::replace(&mut self.current_handler, unset_handler)
    }

    /// After the handler ran: it is set again, with the levels of the
    /// moment, unless it set another.
    pub fn give_back_handler(&mut self, taken_handler: HandlerEntry) {
        if self.current_handler.is_handler() {
            taken_handler.release_entry();
        } else {
            self.current_handler.release_entry();
            self.current_handler = HandlerEntry {
                level_mask: self.current_handler.level_mask,
                ..taken_handler
            };
        }
    }

    /// No handler, with the levels of the moment.
    fn create_unset(&self) -> HandlerEntry {
        HandlerEntry {
            level_mask: self.current_handler.level_mask,
            ..HandlerEntry::create_empty()
        }
    }

    /// `register_shutdown_function`: the function `function_number`,
    /// with copies of these values; false when there is no memory.
    ///
    /// # Safety
    /// The cells have values.
    pub unsafe fn add_shutdown_call(
        &mut self,
        function_number: i64,
        argument_cells: *const ValueCell,
        argument_count: u64,
    ) -> bool {
        // A call's values are written in the script, so their count is
        // small: neither this nor the block's size below can overflow.
        let entry_bytes = crate::script_memory::SHUTDOWN_ENTRY_SIZE
            + crate::script_memory::SHUTDOWN_VALUE_SIZE * argument_count;
        if !crate::script_memory::reserve_memory(entry_bytes) {
            return false;
        }
        let argument_block = if argument_count == 0 {
            core::ptr::null_mut()
        } else {
            let argument_block =
                allocate_uncounted(argument_count * core::mem::size_of::<ValueCell>() as u64);
            if argument_block.is_null() {
                return false;
            }
            // Safety: the new block holds `argument_count` cells.
            let copied_cells = unsafe { find_text_bytes(argument_block) } as *mut ValueCell;
            for argument_index in 0..argument_count as usize {
                // Safety: each new cell is set unset first, so copy_cell
                // lets go of nothing; the caller's cells have values.
                unsafe {
                    *copied_cells.add(argument_index) = ValueCell {
                        cell_payload: 0,
                        cell_tag: 0,
                    };
                    copy_cell(copied_cells.add(argument_index), argument_cells.add(argument_index));
                }
            }
            argument_block
        };
        if let Some(closure_address) = find_closure_address(function_number) {
            retain_closure(closure_address);
        }
        let shutdown_entry = ShutdownEntry {
            function_number,
            argument_block,
            argument_count,
        };
        // Safety: the shutdown list holds ShutdownEntry items.
        if unsafe { self.shutdown_list.push_item(shutdown_entry) } {
            return true;
        }
        shutdown_entry.release_entry();
        false
    }

    /// The next function for the end, those added while they run too.
    pub fn take_shutdown_call(&mut self) -> Option<ShutdownEntry> {
        if self.shutdown_next >= self.shutdown_list.item_count {
            return None;
        }
        // Safety: the shutdown list holds ShutdownEntry items, and the
        // index is below the count. The entry is copied out, so a function
        // that adds more (which may move the list) leaves it valid.
        let shutdown_entry = unsafe { self.shutdown_list.read_item::<ShutdownEntry>(self.shutdown_next) };
        self.shutdown_next += 1;
        Some(shutdown_entry)
    }

    /// The functions for the end start; gives false when they ran
    /// already (an error ended one of them: the others don't run).
    pub fn start_shutdown(&mut self) -> bool {
        if self.is_shutting_down != 0 {
            self.shutdown_next = self.shutdown_list.item_count;
            return false;
        }
        self.is_shutting_down = 1;
        true
    }
}

impl EntryList {
    /// Adds an item; false when there is no memory.
    ///
    /// # Safety
    /// The list holds items of type `Item`.
    unsafe fn push_item<Item: Copy>(&mut self, new_item: Item) -> bool {
        let item_size = core::mem::size_of::<Item>() as u64;
        // The heap gives no block past 1 GiB, so the room stays far below
        // what would overflow the doubling or the size.
        if self.item_count == self.item_room {
            let new_room = (self.item_room * 2).max(4);
            let new_block = allocate_uncounted(new_room * item_size);
            if new_block.is_null() {
                return false;
            }
            if !self.list_block.is_null() {
                // Safety: the old block holds `item_count` items, the new
                // one room for more; the old one is let go of once copied.
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        find_text_bytes(self.list_block),
                        find_text_bytes(new_block),
                        (self.item_count * item_size) as usize,
                    );
                    release_uncounted(self.list_block);
                }
            }
            self.list_block = new_block;
            self.item_room = new_room;
        }
        // Safety: the count is below the room here, and the block is
        // aligned to 8 bytes, as every item is.
        unsafe {
            *(find_text_bytes(self.list_block) as *mut Item).add(self.item_count as usize) = new_item;
        }
        self.item_count += 1;
        true
    }

    /// Takes the last item.
    ///
    /// # Safety
    /// As [`EntryList::push_item`].
    unsafe fn pop_item<Item: Copy>(&mut self) -> Option<Item> {
        if self.item_count == 0 {
            return None;
        }
        self.item_count -= 1;
        // Safety: the index is below the count it had.
        Some(unsafe { self.read_item(self.item_count) })
    }

    /// The item at `item_index`.
    ///
    /// # Safety
    /// As [`EntryList::push_item`]; the index is below the count.
    unsafe fn read_item<Item: Copy>(&self, item_index: u64) -> Item {
        // Safety: the caller gives an index below the count, so the list
        // has a block and the item is in it.
        unsafe { *(find_text_bytes(self.list_block) as *const Item).add(item_index as usize) }
    }
}

/// The state, if a function set it.
///
/// The state is never freed or moved, but a handler or a function for the
/// end that runs may change it: no caller keeps what this gives across
/// such a call, and finds it again after it.
pub fn find_handler_state() -> Option<&'static mut HandlerState> {
    // Safety: a fixed field of the program's memory.
    let state_address = unsafe { *(HANDLER_STATE_ADDRESS as *const u64) };
    // Safety: when not 0, the state create_handler_state made.
    (state_address != 0).then(|| unsafe { &mut *(state_address as *mut HandlerState) })
}

/// The state, made when it is not yet; none when there is no memory.
pub fn create_handler_state() -> Option<&'static mut HandlerState> {
    if let Some(handler_state) = find_handler_state() {
        return Some(handler_state);
    }
    let state_block = allocate_uncounted(core::mem::size_of::<HandlerState>() as u64);
    if state_block.is_null() {
        return None;
    }
    // Safety: a new block of the state's size, aligned to 8 bytes as all
    // blocks are; it is written whole before it is read.
    let handler_state = unsafe { &mut *(find_text_bytes(state_block) as *mut HandlerState) };
    *handler_state = HandlerState {
        call_routine: call_error_handler,
        shutdown_routine: run_next_shutdown,
        current_handler: HandlerEntry::create_empty(),
        handler_list: EntryList {
            list_block: core::ptr::null_mut(),
            item_count: 0,
            item_room: 0,
        },
        shutdown_list: EntryList {
            list_block: core::ptr::null_mut(),
            item_count: 0,
            item_room: 0,
        },
        shutdown_next: 0,
        is_shutting_down: 0,
        path_part: core::ptr::null(),
        path_part_length: 0,
        path_block: core::ptr::null_mut(),
        handler_depth: 0,
        spare_pending: core::ptr::null_mut(),
        spare_message: core::ptr::null_mut(),
    };
    // Safety: a fixed field of the program's memory.
    unsafe { *(HANDLER_STATE_ADDRESS as *mut u64) = handler_state as *mut HandlerState as u64 };
    Some(handler_state)
}

/// The block kept for the messages that wait, taken (null for none):
/// [`PENDING_SIZE`] bytes of the heap, uncounted.
pub fn take_spare_pending() -> *mut TextBlock {
    match find_handler_state() {
        Some(handler_state) => core::mem::replace(&mut handler_state.spare_pending, core::ptr::null_mut()),
        None => core::ptr::null_mut(),
    }
}

/// Lets go of a block of the messages that wait, once they were
/// printed: kept for the next message when it is of [`PENDING_SIZE`]
/// bytes and none is kept yet.
///
/// # Safety
/// `pending_block` is a live block of allocate_uncounted that nothing
/// else holds, its size in its bytes 8 to 16, as keep_message writes it.
pub unsafe fn release_pending(pending_block: *mut TextBlock) {
    // Safety: as the caller promises.
    let block_size = unsafe { *(find_text_bytes(pending_block).add(8) as *const u64) };
    if let Some(handler_state) = find_handler_state()
        && handler_state.spare_pending.is_null()
        && block_size == PENDING_SIZE
    {
        handler_state.spare_pending = pending_block;
        return;
    }
    // Safety: as the caller promises.
    unsafe { release_uncounted(pending_block) };
}

/// The handler set for errors of `error_level`, if any.
pub fn find_level_handler(error_level: i64) -> Option<&'static mut HandlerState> {
    find_handler_state().filter(|handler_state| {
        handler_state.current_handler.is_handler()
            && handler_state.current_handler.level_mask & error_level & !UNHANDLED_LEVELS != 0
    })
}

/// Whose rules the types of a function follow that the runtime calls for
/// what happened at a place: its file's, or PHP's own for a call one of
/// its functions makes.
///
/// # Safety
/// The record is null or one nphp wrote.
unsafe fn find_place_rule(place_record: *const u8) -> CallRule {
    if place_record.is_null() {
        return CallRule::InternalCall;
    }
    // Safety: the length of the path, with the place's flags, is 4 bytes
    // into the record.
    let place_flags = unsafe { *(place_record.add(4) as *const u32) };
    if place_flags & INTERNAL_PLACE_FLAG != 0 {
        CallRule::InternalCall
    } else {
        CallRule::create_code(place_flags & STRICT_PLACE_FLAG != 0)
    }
}

/// Calls the function `function_number` with these values through the
/// program's routine, as a call made at `place_record` (null: none) from
/// the frame `frame_pointer`; gives 0, with its value in the return cell,
/// or the length of the message of why it fails.
///
/// # Safety
/// The cells have values; the program calls functions by name, so the
/// routine is there; the record and the frame are the program's.
pub unsafe fn call_numbered_function(
    function_number: i64,
    argument_cells: *const ValueCell,
    argument_count: u64,
    place_record: *const u8,
    frame_pointer: u64,
) -> u64 {
    // Safety: a fixed field of the program's memory.
    let routine_address = unsafe { *(HANDLER_CALL_ADDRESS as *const u64) };
    if routine_address == 0 {
        return 0;
    }
    let rule_field = CALL_RULE_ADDRESS as *mut u64;
    // Safety: the record is the program's; the field is in its memory.
    let saved_rule = unsafe { rule_field.replace(find_place_rule(place_record) as u64) };
    // Safety: the program wrote there the address of its routine, a C
    // function of this type ([`HandlerCallRoutine`]).
    let call_routine: HandlerCallRoutine = unsafe { core::mem::transmute(routine_address) };
    // Safety: the caller's promises are the routine's.
    unsafe {
        let message_length = call_routine(
            function_number,
            argument_cells,
            argument_count,
            place_record,
            frame_pointer,
        );
        // The call this one came in the middle of keeps its own.
        *rule_field = saved_rule;
        message_length
    }
}

/// Calls the handler for an error of `error_level` with this message
/// ([`ErrorHandlerRoutine`]), as PHP does: with the level, the message,
/// the file's full path (`Unknown` for no place) and the line, as a call
/// made at the error's place, with no handler while it runs (it is set
/// again after it, unless it set another).
///
/// # Safety
/// The message is `message_length` bytes; the record and the frame are
/// the program's; a handler is set.
unsafe extern "C" fn call_error_handler(
    error_level: i64,
    entry_start: *const u8,
    entry_length: u64,
    place_record: *const u8,
    frame_pointer: u64,
) -> u64 {
    // Safety: the caller gives the entry's bytes and their length.
    let entry_bytes = unsafe { core::slice::from_raw_parts(entry_start, entry_length as usize) };
    // `E_USER_ERROR` while a handler was set: the call's frame, the
    // message, the frame's length (4 bytes).
    let (message_bytes, frame_bytes) = match error_level {
        E_USER_ERROR if entry_bytes.len() >= 4 => {
            let (entry_rest, length_bytes) = entry_bytes.split_at(entry_bytes.len() - 4);
            let frame_length = (u32::from_le_bytes(length_bytes.try_into().unwrap_or_default())
                as usize)
                .min(entry_rest.len());
            let (frame_bytes, message_bytes) = entry_rest.split_at(frame_length);
            (message_bytes, Some(frame_bytes))
        }
        _ => (entry_bytes, None),
    };
    let handler_answer = if find_level_handler(error_level).is_some() {
        // Safety: the caller's promises, and a handler is set.
        unsafe {
            let message_block = find_handler_state().map_or(core::ptr::null_mut(), |handler_state| {
                create_message_block(handler_state, message_bytes)
            });
            call_level_handler(error_level, message_block, place_record, frame_pointer)
        }
    } else {
        HANDLER_NONE
    };
    match frame_bytes {
        // Not taken: it ends the script there.
        Some(frame_bytes) if handler_answer & HANDLER_ANSWER_MASK < HANDLER_TAKEN => {
            let message_length = write_stop(FATAL_KIND, |message_writer| {
                message_writer.write_bytes(message_bytes)?;
                message_writer.write_bytes(&[0])?;
                message_writer.write_bytes(frame_bytes)
            });
            HANDLER_FAILED | message_length << 2
        }
        _ => handler_answer,
    }
}

/// Counts one more handler's call running (`1`), or one less (`-1`).
/// The state is found again: the handler may have changed it.
fn change_handler_depth(depth_change: i64) {
    if let Some(handler_state) = find_handler_state() {
        handler_state.handler_depth = handler_state.handler_depth.wrapping_add_signed(depth_change);
    }
}

/// Runs the next function for the end ([`ShutdownRoutine`]), with no
/// place (`[internal function]`). The first time, once an error ended
/// one of them, none runs again.
unsafe extern "C" fn run_next_shutdown(is_start: u64) -> u64 {
    let Some(handler_state) = find_handler_state() else {
        return 0;
    };
    if is_start != 0 && !handler_state.start_shutdown() {
        return 0;
    }
    let Some(shutdown_entry) = handler_state.take_shutdown_call() else {
        return 0;
    };
    // Safety: the entry's own cells, with values; a function for the end
    // is called with no place and no frame. `handler_state` is not used
    // after this: the function may change the state.
    let message_length = unsafe {
        call_numbered_function(
            shutdown_entry.function_number,
            shutdown_entry.find_cells(),
            shutdown_entry.argument_count,
            core::ptr::null(),
            0,
        )
    };
    shutdown_entry.release_entry();
    if message_length != 0 {
        return HANDLER_FAILED | message_length << 2;
    }
    let return_cell = RETURN_CELL_ADDRESS as *mut ValueCell;
    // Safety: the return cell is a fixed cell of the program's memory,
    // holding what the function gave, which nothing else keeps.
    unsafe {
        release_value(return_cell);
        (*return_cell).cell_tag = u64::from(UNSET_TAG);
    }
    1
}

/// Calls the handler set for `error_level` ([`call_error_handler`]).
///
/// The state is found here, not given: the handler may change it while
/// it runs (set or restore handlers, add functions for the end), so no
/// reference to it may live across the handler's call, as a parameter's
/// would; it is found again after the call.
///
/// The message is a string this call has a use of, which it lets go of
/// or keeps for the next message; null when there was no memory for it.
///
/// # Safety
/// As [`call_error_handler`]; the message is null or a live string.
pub unsafe fn call_level_handler(
    error_level: i64,
    message_block: *mut TextBlock,
    place_record: *const u8,
    frame_pointer: u64,
) -> u64 {
    let Some(handler_state) = find_handler_state() else {
        return HANDLER_NONE;
    };
    // A handler that calls itself without end: PHP's error, where the
    // error that would call it once more was given.
    if handler_state.handler_depth >= u64::from(MAX_HANDLER_DEPTH) {
        let message_length = write_stop(find_stop_kind(Some(ThrownClass::Error)), |message_writer| {
            message_writer.write_bytes(STACK_LIMIT_MESSAGE.as_bytes())
        });
        return HANDLER_FAILED | message_length << 2;
    }
    let taken_handler = handler_state.take_handler();
    // A place's record: the line (4 bytes), the length of the path below
    // the root (4), 8 more bytes, then the path's address
    // (`runtime/call_places.rs`).
    let (place_line, place_part) = if place_record.is_null() {
        (0, &b""[..])
    } else {
        // Safety: nphp wrote the record in the program's constant data:
        // the line, the path's length, 8 more bytes, the path's address.
        unsafe {
            (
                *(place_record as *const u32),
                core::slice::from_raw_parts(
                    *(place_record.add(PLACE_PATH_OFFSET) as *const u64) as *const u8,
                    (*(place_record.add(4) as *const u32) & PLACE_LENGTH_MASK) as usize,
                ),
            )
        }
    };
    let visit_path = |visit_piece: &mut dyn FnMut(&[u8])| {
        if place_record.is_null() {
            visit_piece(b"Unknown");
        } else {
            crate::site_places::visit_site_path(place_part, visit_piece);
        }
    };
    // Safety: when not null, a path of the program's places, which stay.
    let kept_part = (!handler_state.path_part.is_null()).then(|| unsafe {
        core::slice::from_raw_parts(handler_state.path_part, handler_state.path_part_length as usize)
    });
    let is_kept_path = !place_record.is_null()
        && kept_part.is_some_and(|kept_part| {
            // The same bytes of the program most often: nothing to compare.
            core::ptr::eq(kept_part, place_part) || kept_part == place_part
        });
    if !is_kept_path {
        let mut path_length = 0;
        visit_path(&mut |path_piece| path_length += path_piece.len());
        let path_block = create_text_block(path_length, |text_bytes| {
            let mut written_length = 0;
            visit_path(&mut |path_piece| {
                // The pieces are those counted above; were they ever more,
                // the path would be cut, not the program stopped.
                if let Some(target_bytes) =
                    text_bytes.get_mut(written_length..written_length + path_piece.len())
                {
                    target_bytes.copy_from_slice(path_piece);
                }
                written_length += path_piece.len();
            });
        });
        if !handler_state.path_block.is_null() {
            // Safety: the state's own use of the path it kept, replaced
            // right after.
            unsafe { text_heap::release_text(find_heap_state(), handler_state.path_block) };
        }
        handler_state.path_block = path_block;
        // `Unknown` is not kept: no part names it.
        handler_state.path_part = if place_record.is_null() || path_block.is_null() {
            core::ptr::null()
        } else {
            place_part.as_ptr()
        };
        handler_state.path_part_length = place_part.len() as u64;
    }
    // The last use of `handler_state`: the handler may change the state.
    let path_block = handler_state.path_block;
    if !path_block.is_null() {
        // The call's use of it; the state keeps its own, which a warning
        // in the handler may let go of.
        // Safety: a live block the state holds.
        unsafe { text_heap::retain_text(path_block) };
    }
    // What the code's call left in the return cell, for the code to take
    // after this.
    let return_cell = RETURN_CELL_ADDRESS as *mut ValueCell;
    // Safety: the return cell is a fixed cell of the program's memory; its
    // value moves to `kept_cell`, and it is left unset.
    let kept_cell = unsafe {
        ValueCell {
            cell_payload: (*return_cell).cell_payload,
            cell_tag: core::mem::replace(&mut (*return_cell).cell_tag, u64::from(UNSET_TAG)),
        }
    };
    let failure_length = if message_block.is_null() || path_block.is_null() {
        write_failure(crate::script_memory::find_text_failure())
    } else {
        let argument_cells = [
            ValueCell {
                cell_payload: error_level as u64,
                cell_tag: u64::from(INTEGER_TAG),
            },
            ValueCell {
                cell_payload: message_block as u64,
                cell_tag: u64::from(TEXT_TAG),
            },
            ValueCell {
                cell_payload: path_block as u64,
                cell_tag: u64::from(TEXT_TAG),
            },
            ValueCell {
                cell_payload: u64::from(place_line),
                cell_tag: u64::from(INTEGER_TAG),
            },
        ];
        change_handler_depth(1);
        // A closure whose function starts gets its values after this.
        // Safety: a field of the program's memory.
        let called_closure = unsafe { *(CALLED_CLOSURE_ADDRESS as *const u64) };
        // Safety: four cells with values, which this keeps until after
        // the call; the record and the frame are the caller's.
        let failure_length = unsafe {
            call_numbered_function(
                taken_handler.function_number,
                argument_cells.as_ptr(),
                argument_cells.len() as u64,
                place_record,
                frame_pointer,
            )
        };
        change_handler_depth(-1);
        // Safety: as above.
        unsafe { *(CALLED_CLOSURE_ADDRESS as *mut u64) = called_closure };
        failure_length
    };
    if !path_block.is_null() {
        // Safety: this call's own use of it, let go of once.
        unsafe { text_heap::release_text(find_heap_state(), path_block) };
    }
    if let Some(handler_state) = find_handler_state() {
        handler_state.give_back_handler(taken_handler);
        // Safety: this call's own use of the message, given to the state
        // or let go of once.
        unsafe { keep_message_block(handler_state, message_block) };
    } else if !message_block.is_null() {
        // Safety: as above.
        unsafe { text_heap::release_text(find_heap_state(), message_block) };
    }
    // Safety: the return cell holds what the handler gave, or nothing.
    let is_declined = unsafe { (*return_cell).cell_tag } as u8 == FALSE_TAG;
    // Safety: what the handler gave is let go of, and the value kept
    // before the call goes back, used once as before.
    unsafe {
        release_value(return_cell);
        *return_cell = kept_cell;
    }
    if failure_length != 0 {
        HANDLER_FAILED | failure_length << 2
    } else if is_declined {
        HANDLER_DECLINED
    } else {
        HANDLER_TAKEN
    }
}

/// A string of a message for a handler, one use the caller's: the one
/// the state kept, when nothing else uses it and it has room; else a new
/// one. Null when there is no memory.
fn create_message_block(handler_state: &mut HandlerState, message_bytes: &[u8]) -> *mut TextBlock {
    let spare_block = core::mem::replace(&mut handler_state.spare_message, core::ptr::null_mut());
    if !spare_block.is_null() {
        // Safety: the state's use of a live block, which is now the
        // caller's or let go of.
        unsafe {
            let reused_block = text_heap::reuse_text(find_heap_state(), spare_block, message_bytes.len() as u64);
            if !reused_block.is_null() {
                core::ptr::copy_nonoverlapping(message_bytes.as_ptr(), find_text_bytes(reused_block), message_bytes.len());
                return reused_block;
            }
            text_heap::release_text(find_heap_state(), spare_block);
        }
    }
    create_text_block(message_bytes.len(), |text_bytes| {
        text_bytes.copy_from_slice(message_bytes);
    })
}

/// The call's use of a message's string, once the handler ran: kept by
/// the state when the handler kept none of it and none is kept, else let
/// go of.
///
/// # Safety
/// `message_block` is null or a live block the caller holds a use of.
unsafe fn keep_message_block(handler_state: &mut HandlerState, message_block: *mut TextBlock) {
    if message_block.is_null() {
        return;
    }
    // Safety: as the caller promises.
    if handler_state.spare_message.is_null() && unsafe { (*message_block).reference_count } == 1 {
        handler_state.spare_message = message_block;
    } else {
        // Safety: as the caller promises.
        unsafe { text_heap::release_text(find_heap_state(), message_block) };
    }
}

/// A new string of `text_length` bytes, which `write_text` writes; null
/// when there is no memory.
fn create_text_block(text_length: usize, write_text: impl FnOnce(&mut [u8])) -> *mut TextBlock {
    // Safety: the program's only heap state.
    let text_block = unsafe { text_heap::allocate_text(find_heap_state(), text_length as u64) };
    if !text_block.is_null() {
        // Safety: a new block of `text_length` bytes, used by nothing else.
        write_text(unsafe { core::slice::from_raw_parts_mut(find_text_bytes(text_block), text_length) });
    }
    text_block
}
