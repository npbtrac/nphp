//! `compact`, `extract`, `get_defined_vars` and `$GLOBALS` as an array, in
//! a compiled program: part of the runtime's piece for names
//! (`names_runtime.rs`). The rules are `src/scope_rules.rs`, as in
//! interpreter mode.

use crate::array_blocks::{ArrayFailure, ArrayValue};
use crate::array_items::{ItemValue, KeyText, create_text_key};
use crate::function_names::write_function_failure;
use crate::native_layout::{ARRAY_TAG, INTEGER_TAG, STORE_TAG, STRICT_SCOPE_USE, TEXT_TAG, UNSET_TAG};
use crate::php_messages::{E_WARNING, NoticeList};
use crate::scope_rules::{
    ScopeFailure, ScopeVariables, VariableState, add_named_item, check_scope_name, collect_names,
    extract_checked, extract_named_places, extract_variables,
};
use crate::value_cells::{
    ValueCell, copy_cell, find_held_cell, keep_message, keep_notices, read_tag, release_value, view_cell,
    write_failure, read_cell_words,
};
use crate::array_blocks::ArrayView;
use crate::value_rules::{
    FunctionFailure, MAX_NAMED_VARIABLES, NameFailure, ScopeUse, ValueView, find_text_key,
};
use crate::variable_names::{
    StoreFailure, count_table_names, find_plain_slot, find_store_slot, find_stored_cell, find_table_slot,
    is_plain_entry,
    make_stored_cell,
    visit_scope_variables,
};

/// The variables of a frame, by its first slot and its table of names.
struct FrameScope {
    frame_base: *mut ValueCell,
    name_table: *const u8,
    /// The name looked for last, by its place, with its cell: `extract`
    /// asks for a variable, then writes it. Forgotten at the write.
    found_place: Option<(*const u8, usize, *mut ValueCell, bool)>,
}

impl FrameScope {
    /// The variable's cell, and whether the frame's code names it; null
    /// when there is none.
    fn find_cell(&self, name_bytes: &[u8]) -> (*mut ValueCell, bool) {
        // Safety: the slot is one nphp wrote in the frame's table, a cell
        // of the frame; so is the hidden cell's, which is unset or points
        // at the frame's hash table.
        unsafe {
            match find_table_slot(name_bytes, self.name_table) {
                Some(variable_slot) => (self.frame_base.add(variable_slot as usize), true),
                None => {
                    let store_cell = self.find_store_cell();
                    (
                        find_stored_cell(store_cell, name_bytes).unwrap_or(core::ptr::null_mut()),
                        false,
                    )
                }
            }
        }
    }

    fn find_store_cell(&self) -> *mut ValueCell {
        // Safety: the hidden cell's slot is a cell of the frame.
        unsafe { self.frame_base.add(find_store_slot(self.name_table) as usize) }
    }
}

impl ScopeVariables for FrameScope {
    type JoinedName = KeyText;

    fn find_state(&mut self, name_bytes: &[u8]) -> Result<VariableState, ScopeFailure> {
        check_scope_name(name_bytes, false)?;
        let (variable_cell, is_named) = self.find_cell(name_bytes);
        self.found_place = Some((name_bytes.as_ptr(), name_bytes.len(), variable_cell, is_named));
        let has_value = !variable_cell.is_null() && read_tag(variable_cell) != UNSET_TAG;
        Ok(match (has_value, is_named) {
            (true, _) => VariableState::HasValue,
            (false, true) => VariableState::NoValue,
            (false, false) => VariableState::MissingName,
        })
    }

    fn copy_value(&mut self, name_bytes: &[u8]) -> Result<Option<ItemValue>, ScopeFailure> {
        check_scope_name(name_bytes, false)?;
        let (variable_cell, _) = self.find_cell(name_bytes);
        if variable_cell.is_null() || read_tag(variable_cell) == UNSET_TAG {
            return Ok(None);
        }
        // Safety: a variable's cell, with a value.
        Ok(Some(unsafe { ItemValue::copy_from(find_held_cell(variable_cell)) }))
    }

    fn write_value(
        &mut self,
        name_bytes: &[u8],
        item_value: &ItemValue,
    ) -> Result<(), ScopeFailure> {
        check_scope_name(name_bytes, true)?;
        let (mut variable_cell, _) = match self.found_place.take() {
            Some((name_start, name_length, variable_cell, is_named))
                if name_start == name_bytes.as_ptr() && name_length == name_bytes.len() =>
            {
                (variable_cell, is_named)
            }
            _ => self.find_cell(name_bytes),
        };
        if variable_cell.is_null() {
            // Safety: the hidden cell is unset or points at the frame's
            // hash table.
            variable_cell = unsafe {
                make_stored_cell(self.find_store_cell(), name_bytes, MAX_NAMED_VARIABLES)
            }
            .map_err(|store_failure| match store_failure {
                StoreFailure::TooManyNames => ScopeFailure::NameFailed(NameFailure::TooManyNames),
                StoreFailure::NoMemory => ScopeFailure::MemoryShortage,
            })?;
        }
        // Safety: both are cells, the source with a value.
        unsafe { copy_cell(find_held_cell(variable_cell), item_value.find_cell()) };
        Ok(())
    }

    fn join_name(name_parts: [&[u8]; 3]) -> Result<KeyText, ScopeFailure> {
        KeyText::create_joined(name_parts).ok_or(ScopeFailure::MemoryShortage)
    }

    fn find_named_place(&mut self, name_bytes: &[u8]) -> Option<usize> {
        find_plain_slot(name_bytes, self.name_table).map(|variable_slot| variable_slot as usize)
    }

    fn find_scope_mark(&self) -> usize {
        self.name_table as usize
    }

    #[inline(always)]
    fn check_place_name(&self, variable_place: usize, name_parts: [&[u8]; 3]) -> bool {
        is_plain_entry(self.name_table, variable_place, name_parts)
    }

    #[inline(always)]
    fn has_place_value(&self, variable_place: usize) -> bool {
        // Safety: the place is a slot of the frame's table, a cell of the
        // frame.
        read_tag(unsafe { self.frame_base.add(variable_place) }) != UNSET_TAG
    }

    #[inline(always)]
    fn write_place(
        &mut self,
        variable_place: usize,
        item_value: &ItemValue,
    ) -> Result<(), ScopeFailure> {
        // Safety: both are cells, the source with a value; two values
        // with no block are copied as their two words.
        unsafe {
            let variable_cell = self.frame_base.add(variable_place);
            let source_cell = item_value.find_cell();
            if read_tag(variable_cell) < TEXT_TAG && read_tag(source_cell) < TEXT_TAG {
                variable_cell.write(read_cell_words(source_cell));
            } else {
                copy_cell(find_held_cell(variable_cell), source_cell);
            }
        }
        Ok(())
    }
}

/// `compact`, `extract` or `get_defined_vars` (`scope_use` a
/// [`ScopeUse`]'s number, with [`STRICT_SCOPE_USE`] under `strict_types`) on the variables of the frame at `frame_base`,
/// whose names are in `name_table`: what it gives goes in `target_cell`.
/// 0, or the message's length.
///
/// # Safety
/// `target_cell` is a cell; the `argument_count` cells at `argument_cells`
/// have values; `frame_base` is the frame's first slot; `name_table` is
/// its table.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_use_scope(
    target_cell: *mut ValueCell,
    argument_cells: *const ValueCell,
    frame_base: *mut ValueCell,
    name_table: *const u8,
    argument_count: u64,
    scope_use: u64,
) -> u64 {
    let mut frame_scope = FrameScope {
        frame_base,
        name_table,
        found_place: None,
    };
    // Safety: the caller passes `argument_count` cells with values, which
    // are temporary ones, no variables.
    let argument_view = |argument_index: usize| {
        (argument_index < argument_count as usize)
            .then(|| unsafe { view_cell(argument_cells.add(argument_index)) })
    };
    let Some(scope_use_kind) = ScopeUse::find_number(scope_use & !STRICT_SCOPE_USE) else {
        return 0;
    };
    let fail_extract = |function_failure| {
        crate::value_cells::append_frame_views(
            write_function_failure(function_failure),
            "extract",
            (0..argument_count as usize).filter_map(argument_view),
        )
    };
    let given_cell = match scope_use_kind {
        // `extract` of an array, with a whole number and a string where
        // it is given them: nothing changes into another type.
        ScopeUse::ExtractArray
            if let Some(extract_result) =
                // Safety: the caller's promises.
                unsafe { extract_plainly(argument_cells, argument_count, &mut frame_scope) } =>
        {
            match extract_result {
                Ok(variable_count) => ValueCell {
                    cell_payload: variable_count as u64,
                    cell_tag: u64::from(INTEGER_TAG),
                },
                Err(function_failure) => return fail_extract(function_failure),
            }
        }
        // `count(get_defined_vars())`: the step is given a number, and
        // gives how many variables have a value.
        ScopeUse::ListVariables if let Some(ValueView::IntegerNumber(_)) = argument_view(0) => {
            let mut variable_count = 0;
            // Safety: the caller's promises.
            let is_listed =
                unsafe { visit_scope_variables(frame_base, name_table, |_, _| variable_count += 1) };
            if !is_listed {
                return write_failure(ArrayFailure::MemoryShortage.into());
            }
            ValueCell {
                cell_payload: variable_count,
                cell_tag: u64::from(INTEGER_TAG),
            }
        }
        ScopeUse::ListVariables
            if let Some(listed_cell) =
                // Safety: the caller's promises.
                unsafe { fill_name_template(argument_view(0), argument_cells, &frame_scope) } =>
        {
            listed_cell
        }
        ScopeUse::ListVariables => {
            // Safety: the caller's promises.
            match unsafe {
                list_scope(frame_base, name_table, |variables_array, name_bytes, item_value| {
                    add_named_item(variables_array, name_bytes, item_value)
                })
            } {
                Ok(variables_array) => create_array_cell(variables_array),
                Err(array_failure) => return write_failure(array_failure.into()),
            }
        }
        ScopeUse::ExtractArray => {
            let notice_list = NoticeList::default();
            let extract_result = extract_variables(
                &[argument_view(0), argument_view(1), argument_view(2)],
                scope_use & STRICT_SCOPE_USE != 0,
                &notice_list,
                &mut frame_scope,
            );
            keep_notices(&notice_list);
            match extract_result {
                Ok(variable_count) => ValueCell {
                    cell_payload: variable_count as u64,
                    cell_tag: u64::from(INTEGER_TAG),
                },
                Err(function_failure) => return fail_extract(function_failure),
            }
        }
        ScopeUse::CollectNames => {
            let mut result_array = ArrayValue::create_empty();
            for argument_index in 0..argument_count as usize {
                let collect_result = collect_names(
                    argument_view(argument_index).unwrap_or(ValueView::NullValue),
                    argument_index as u32 + 1,
                    &mut frame_scope,
                    &mut result_array,
                    &mut |compact_notice| {
                        keep_message(E_WARNING, |message_writer| {
                            compact_notice.write_message(message_writer)
                        });
                    },
                );
                if let Err(scope_failure) = collect_result {
                    return crate::value_cells::append_frame_views(
                        write_function_failure(scope_failure.create_call_failure()),
                        "compact",
                        (0..argument_count as usize).filter_map(argument_view),
                    );
                }
            }
            create_array_cell(result_array)
        }
    };
    // Safety: the caller passes a cell.
    unsafe {
        release_value(target_cell);
        *target_cell = given_cell;
    }
    0
}

/// What one place that calls `extract` the quick way found for the first
/// [`EXTRACT_ENTRY_COUNT`] elements of its array, each by its order, in
/// the program's memory ([`crate::native_layout::NAME_SITE_SIZE`] bytes,
/// all zeros at the start: nothing kept). An entry is used only for the
/// same string of the program, which no other string ever takes the
/// place of, the same table of names and the same prefix: what it leads
/// to never changes, so nothing is ever taken out.
#[repr(C)]
pub struct ExtractSiteCache {
    entry_items: [ExtractEntry; EXTRACT_ENTRY_COUNT],
    cache_padding: [u64; 2],
}

const _: () = assert!(
    core::mem::size_of::<ExtractSiteCache>() == crate::native_layout::NAME_SITE_SIZE as usize
);

/// How many elements a place that calls `extract` keeps the variables
/// of.
const EXTRACT_ENTRY_COUNT: usize = 8;

/// The variable an element of `extract`'s array goes to: the element
/// whose key has the word `key_word`, a short one or a string of the program,
/// for the call whose frame and prefix `site_mark` stands for.
#[repr(C)]
#[derive(Clone, Copy)]
struct ExtractEntry {
    key_word: u64,
    site_mark: u64,
    variable_place: u64,
}

/// `target = extract($array, <flags>, '<prefix>')` the quick way
/// ([`extract_named_places`]), the array read where its variable is and
/// the flags and the prefix as the script wrote them (at `extract_part`:
/// the flags, then 256 with a prefix; the prefix's length; its bytes):
/// 0 when it was done; 1, with nothing done, for a call that runs as
/// written. `site_cache`, when the place has one of its own, keeps where
/// the elements go ([`ExtractSiteCache`]).
///
/// # Safety
/// `target_cell` and `array_cell` are cells; `frame_base` is the frame's
/// first slot; `name_table` is its table; `extract_part` is as said;
/// `site_cache` is null or the place's own.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_extract_slot(
    target_cell: *mut ValueCell,
    array_cell: *const ValueCell,
    frame_base: *mut ValueCell,
    name_table: *const u8,
    extract_part: *const u64,
    site_cache: *mut ExtractSiteCache,
) -> u64 {
    if read_tag(array_cell) != ARRAY_TAG {
        return 1;
    }
    // Safety: the caller's promises; the array stays its variable's while
    // its elements are read, as none is written there.
    unsafe {
        let array_view = ArrayView::from_address((*array_cell).cell_payload);
        let extract_flags = *extract_part & 0xFF;
        // The array's own place in the frame; a cell of another frame is
        // at none of its places.
        let own_place = (array_cell as usize).wrapping_sub(frame_base as usize)
            / core::mem::size_of::<ValueCell>();
        let site_mark = name_table as u64 ^ (extract_part as u64).rotate_left(32);
        let kept_count = if site_cache.is_null() {
            None
        } else {
            extract_by_site(
                array_view,
                frame_base,
                (own_place as u64, extract_flags, site_mark),
                site_cache,
            )
        };
        let variable_count = match kept_count {
            Some(variable_count) => variable_count,
            None => {
                match extract_and_keep(
                    array_view,
                    (frame_base, name_table, own_place),
                    extract_part,
                    (site_cache, site_mark),
                ) {
                    Some(variable_count) => variable_count,
                    None => return 1,
                }
            }
        };
        release_value(target_cell);
        *target_cell = ValueCell {
            cell_payload: variable_count as u64,
            cell_tag: u64::from(INTEGER_TAG),
        };
    }
    0
}

/// `target = count(get_defined_vars())` of a frame with no variable made
/// by name: 0 when it was done; 1, with nothing done, for a frame that
/// has some, whose count is made as written.
///
/// # Safety
/// `target_cell` is a cell; `frame_base` is the frame's first slot;
/// `name_table` is its table.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_count_variables(
    target_cell: *mut ValueCell,
    frame_base: *mut ValueCell,
    name_table: *const u8,
) -> u64 {
    // Safety: the caller's promises; the names' slots are the first ones
    // of the frame, one for each, and the hidden cell's is a cell of it.
    unsafe {
        if read_tag(frame_base.add(find_store_slot(name_table) as usize)) != UNSET_TAG {
            return 1;
        }
        let variable_count = count_table_names(name_table);
        let mut value_count = 0;
        for variable_slot in 0..variable_count {
            value_count += u64::from(read_tag(frame_base.add(variable_slot)) != UNSET_TAG);
        }
        release_value(target_cell);
        *target_cell = ValueCell {
            cell_payload: value_count,
            cell_tag: u64::from(INTEGER_TAG),
        };
    }
    0
}

/// `target = $GLOBALS`: the variables of the frame at `frame_base`, the
/// script's own, by name, a whole number's name as that number. 0, or the
/// message's length.
///
/// # Safety
/// As [`nphp_use_scope`]'s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_list_globals(
    target_cell: *mut ValueCell,
    _unused_cell: *const ValueCell,
    frame_base: *mut ValueCell,
    name_table: *const u8,
) -> u64 {
    // Safety: the caller's promises.
    unsafe {
        match list_scope(frame_base, name_table, |globals_array, name_bytes, item_value| {
            let is_reference = item_value.is_reference();
            globals_array.set_item(
                find_text_key(name_bytes),
                || create_text_key(name_bytes),
                item_value,
            )?;
            if is_reference {
                globals_array.mark_references();
            }
            Ok(())
        }) {
            Ok(globals_array) => {
                release_value(target_cell);
                *target_cell = create_array_cell(globals_array);
                0
            }
            Err(array_failure) => write_failure(array_failure.into()),
        }
    }
}

/// `compact('name')`, `null` or no value in the variable: the element, or
/// PHP's warning. 0, or the message's length.
///
/// # Safety
/// `target_cell` holds the array being made, `name_cell` a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_compact_slot(
    target_cell: *mut ValueCell,
    name_cell: *const ValueCell,
    variable_cell: *const ValueCell,
) -> u64 {
    // Safety: the caller's promises.
    let ValueView::TextBytes(name_bytes) = (unsafe { view_cell(name_cell) }) else {
        return 0;
    };
    if read_tag(variable_cell) == UNSET_TAG {
        keep_message(E_WARNING, |message_writer| {
            crate::scope_rules::CompactNotice::UndefinedName(name_bytes)
                .write_message(message_writer)
        });
        return 0;
    }
    // Safety: the variable has a value; the target's array is moved out and
    // back.
    unsafe {
        let mut result_array = ArrayValue::from_address((*target_cell).cell_payload);
        let add_result =
            add_named_item(&mut result_array, name_bytes, (*(variable_cell as *const ItemValue)).see_through().clone());
        (*target_cell).cell_payload = result_array.into_address();
        match add_result {
            Ok(()) => 0,
            Err(array_failure) => write_failure(array_failure.into()),
        }
    }
}

/// `extract` of an array whose every key is the one `site_cache` kept
/// for its order: each element written where the entry says, by the
/// flags' rule. `None`, with nothing written, for any other array.
///
/// # Safety
/// `frame_base` is the first slot of the frame the entries were kept for
/// (`site_mark`); `site_cache` is the place's own.
#[inline(always)]
unsafe fn extract_by_site(
    array_view: ArrayView<'_>,
    frame_base: *mut ValueCell,
    (own_place, extract_flags, site_mark): (u64, u64, u64),
    site_cache: *const ExtractSiteCache,
) -> Option<i64> {
    // Safety: the caller's promises; an entry's place is one the search
    // found in this frame's table.
    unsafe {
        let entry_items = &(*site_cache).entry_items;
        let mut item_values = [core::ptr::null::<ItemValue>(); EXTRACT_ENTRY_COUNT];
        let element_count = array_view.count_places();
        if element_count > EXTRACT_ENTRY_COUNT {
            return None;
        }
        for (place_index, kept_value) in item_values.iter_mut().enumerate().take(element_count) {
            // A string of the program stays where it is, so the one at
            // the address kept is that string.
            let (item_value, place_key) = array_view.find_keyed_value(place_index)?;
            let site_entry = &entry_items[place_index];
            if site_entry.key_word != place_key.read_word()
                || site_entry.site_mark != site_mark
                || site_entry.variable_place == own_place
            {
                return None;
            }
            *kept_value = item_value;
        }
        let mut variable_count = 0;
        for (site_entry, &item_value) in entry_items.iter().zip(&item_values[..element_count]) {
            let variable_cell = frame_base.add(site_entry.variable_place as usize);
            let has_value = read_tag(variable_cell) != UNSET_TAG;
            // `EXTR_SKIP` and `EXTR_IF_EXISTS`; the other flags write.
            let is_written = match extract_flags {
                1 => !has_value,
                6 => has_value,
                _ => true,
            };
            if is_written {
                let source_cell = (*item_value).find_cell();
                if read_tag(variable_cell) < TEXT_TAG && read_tag(source_cell) < TEXT_TAG {
                    variable_cell.write(read_cell_words(source_cell));
                } else {
                    copy_cell(find_held_cell(variable_cell), source_cell);
                }
                variable_count += 1;
            }
        }
        Some(variable_count)
    }
}

/// [`nphp_extract_slot`] for an array the place kept nothing of: the
/// rules' quick way, which looks for each variable; the place keeps what
/// it finds for the keys written in the program.
///
/// # Safety
/// As [`nphp_extract_slot`]'s.
#[inline(never)]
unsafe fn extract_and_keep(
    array_view: ArrayView<'_>,
    (frame_base, name_table, own_place): (*mut ValueCell, *const u8, usize),
    extract_part: *const u64,
    (site_cache, site_mark): (*mut ExtractSiteCache, u64),
) -> Option<i64> {
    let mut frame_scope = FrameScope {
        frame_base,
        name_table,
        found_place: None,
    };
    // Safety: the caller's promises.
    unsafe {
        let prefix_bytes = (*extract_part & 256 != 0).then(|| {
            core::slice::from_raw_parts(
                extract_part.add(2) as *const u8,
                *extract_part.add(1) as usize,
            )
        });
        extract_named_places(
            array_view,
            (*extract_part & 0xFF) as i64,
            prefix_bytes,
            own_place,
            &mut frame_scope,
            |element_index, key_text, variable_place| {
                if let (false, Some(key_word), true) = (
                    site_cache.is_null(),
                    key_text.find_lasting_word(),
                    element_index < EXTRACT_ENTRY_COUNT,
                ) {
                    (*site_cache).entry_items[element_index] = ExtractEntry {
                        key_word,
                        site_mark,
                        variable_place: variable_place as u64,
                    };
                }
            },
        )
    }
}

/// `get_defined_vars()` from the array of a function's names, the call's
/// value (`find_name_template` of the bytecode): a copy with each
/// variable's value in its place. `None` when there is no such array, a
/// variable has no value, or one was made by name.
///
/// # Safety
/// `template_cell` is the cell `template_view` is of; the frame is as
/// [`nphp_use_scope`]'s.
unsafe fn fill_name_template(
    template_view: Option<ValueView<'_>>,
    template_cell: *const ValueCell,
    frame_scope: &FrameScope,
) -> Option<ValueCell> {
    let ValueView::ArrayItems(name_template) = template_view? else {
        return None;
    };
    let variable_count = name_template.count_places();
    // Safety: the array has a place for each of the frame's variables,
    // which are its first cells; the hidden cell is one of the frame's.
    unsafe {
        if read_tag(frame_scope.find_store_cell()) == STORE_TAG
            || (0..variable_count)
                .any(|variable_slot| read_tag(frame_scope.frame_base.add(variable_slot)) == UNSET_TAG)
        {
            return None;
        }
        let mut listed_item = ItemValue::copy_from(template_cell);
        let listed_array = listed_item.find_array_mut()?;
        for variable_slot in 0..variable_count {
            let variable_cell = frame_scope.frame_base.add(variable_slot);
            // A value with no block is its two words.
            let item_value = if read_tag(variable_cell) < TEXT_TAG {
                ItemValue::take_cell(read_cell_words(variable_cell))
            } else {
                (*(variable_cell as *const ItemValue)).copy_item()
            };
            let is_reference = item_value.is_reference();
            listed_array.replace_item(variable_slot, item_value).ok()?;
            if is_reference {
                listed_array.mark_references();
            }
        }
        Some(listed_item.into_cell())
    }
}

/// `extract` when it is given an array, then a whole number, then a
/// string, each of the three or none after the array: `None` for any
/// other call, with nothing done.
///
/// # Safety
/// The `argument_count` cells at `argument_cells` have values.
#[inline(always)]
unsafe fn extract_plainly(
    argument_cells: *const ValueCell,
    argument_count: u64,
    frame_scope: &mut FrameScope,
) -> Option<Result<i64, FunctionFailure<'static>>> {
    if !(1..=3).contains(&argument_count) || read_tag(argument_cells) != ARRAY_TAG {
        return None;
    }
    // Safety: the caller's promise; a cell is read when the call has it.
    unsafe {
        let extract_flags = if argument_count >= 2 {
            let flags_cell = argument_cells.add(1);
            if read_tag(flags_cell) != INTEGER_TAG {
                return None;
            }
            (*flags_cell).cell_payload as i64
        } else {
            0
        };
        let prefix_bytes = if argument_count == 3 {
            let prefix_cell = argument_cells.add(2);
            if read_tag(prefix_cell) != TEXT_TAG {
                return None;
            }
            let ValueView::TextBytes(prefix_bytes) = view_cell(prefix_cell) else {
                return None;
            };
            Some(prefix_bytes)
        } else {
            None
        };
        Some(extract_checked(
            ArrayView::from_address((*argument_cells).cell_payload),
            extract_flags,
            prefix_bytes,
            frame_scope,
        ))
    }
}

/// A new array of the variables with a value of the frame at
/// `frame_base`, each added by `add_variable`.
///
/// # Safety
/// As [`nphp_use_scope`]'s.
unsafe fn list_scope(
    frame_base: *mut ValueCell,
    name_table: *const u8,
    mut add_variable: impl FnMut(&mut ArrayValue, &[u8], ItemValue) -> Result<(), ArrayFailure>,
) -> Result<ArrayValue, ArrayFailure> {
    let mut variables_array = ArrayValue::create_empty();
    let mut add_result = Ok(());
    // Safety: the caller's promises; each cell shown has a value.
    let is_listed = unsafe {
        visit_scope_variables(frame_base, name_table, |name_bytes, variable_cell| {
            if add_result.is_ok() {
                add_result = add_variable(
                    &mut variables_array,
                    name_bytes,
                    (*(variable_cell as *const ItemValue)).copy_item(),
                );
            }
        })
    };
    add_result?;
    if is_listed {
        Ok(variables_array)
    } else {
        Err(ArrayFailure::MemoryShortage)
    }
}

fn create_array_cell(array_value: ArrayValue) -> ValueCell {
    ValueCell {
        cell_payload: array_value.into_address(),
        cell_tag: u64::from(ARRAY_TAG),
    }
}
