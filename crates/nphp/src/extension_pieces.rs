//! The extensions a compiled program carries (epic 34, story 1): which it
//! can use, from what the script names, and the piece of the runtime
//! `build.rs` built for each (`runtime/extension_runtime.rs`).

use crate::extension_calls::FunctionFacts;
use crate::extension_registry::{
    EXTENSION_ITEMS, ExtensionFacts, FunctionEntry, FunctionIndex, find_entry,
};
use crate::native_layout::EXTENSION_PLACE_SIZE;

/// The piece of an extension, as `build.rs` built it.
pub struct CompiledPiece {
    pub piece_bytes: &'static [u8],
    pub piece_address: u64,
    /// Where its constant data ends, and where its code starts: a program
    /// maps the two apart, and can't run the first.
    values_end: u64,
    pub code_address: u64,
    /// The addresses of its functions' short entries, 0 for none.
    entries_address: u64,
    /// `nphp_call_extension_slots` and `nphp_ask_extension` of the piece.
    pub slots_address: u64,
    pub ask_address: u64,
}

/// In the order of [`crate::extension_registry::EXTENSION_ITEMS`].
static COMPILED_PIECES: &[CompiledPiece] =
    include!(concat!(env!("OUT_DIR"), "/extension_pieces.rs"));

impl CompiledPiece {
    /// Its constant data, and its code.
    pub fn split_parts(&self) -> (&'static [u8], &'static [u8]) {
        (
            &self.piece_bytes[..(self.values_end - self.piece_address) as usize],
            &self.piece_bytes[(self.code_address - self.piece_address) as usize..],
        )
    }

    /// The address of the short entry of the function `function_index`.
    fn find_short_entry(&self, function_index: u32) -> Option<u64> {
        let entry_offset =
            (self.entries_address - self.piece_address) as usize + 8 * function_index as usize;
        let entry_bytes = self.piece_bytes[entry_offset..entry_offset + 8]
            .try_into()
            .expect("8 bytes");
        Some(u64::from_le_bytes(entry_bytes)).filter(|&entry_address| entry_address != 0)
    }
}

/// An extension a program carries.
pub struct CarriedExtension {
    pub extension_facts: &'static ExtensionFacts,
    pub compiled_piece: &'static CompiledPiece,
    /// Its place in the program's memory (`runtime/extension_place.rs`).
    pub place_address: u64,
    /// The numbers of its functions in calls by name start here.
    pub first_number: u32,
    /// The byte of the program's memory that says whether its code can be
    /// run, for one the script doesn't name: that code is mapped only to
    /// be read, which holds no memory, until something of it is found.
    pub open_address: Option<u32>,
}

impl CarriedExtension {
    /// Whether it has a setting or a constant.
    pub fn has_named_values(&self) -> bool {
        self.extension_facts.setting_count > 0 || !self.extension_facts.constant_items.is_empty()
    }
}

/// The extensions a program carries.
#[derive(Default)]
pub struct CarriedExtensions {
    pub carried_items: Vec<CarriedExtension>,
}

impl CarriedExtensions {
    /// The bytes of the program's memory `extension_count` of them have.
    pub fn count_data_bytes(extension_count: usize) -> u64 {
        (u64::from(EXTENSION_PLACE_SIZE) + 1) * extension_count as u64
    }

    /// Those of these indexes, which the script names or could name, with
    /// their places from `first_place` on (then a byte for each) and their
    /// functions' numbers after the script's.
    pub fn create_items(
        extension_indexes: &[(usize, bool)],
        first_place: u64,
        first_number: u32,
    ) -> CarriedExtensions {
        let mut next_number = first_number;
        let open_start =
            first_place + u64::from(EXTENSION_PLACE_SIZE) * extension_indexes.len() as u64;
        CarriedExtensions {
            carried_items: extension_indexes
                .iter()
                .enumerate()
                .map(|(carried_index, &(extension_index, is_named))| {
                    let extension_facts = &EXTENSION_ITEMS[extension_index];
                    let first_number = next_number;
                    next_number += extension_facts.function_count as u32;
                    CarriedExtension {
                        extension_facts,
                        compiled_piece: &COMPILED_PIECES[extension_index],
                        place_address: first_place
                            + u64::from(EXTENSION_PLACE_SIZE) * carried_index as u64,
                        first_number,
                        open_address: (!is_named)
                            .then_some((open_start + carried_index as u64) as u32),
                    }
                })
                .collect(),
        }
    }

    /// The extension of a function, which the program carries as it calls
    /// it, and the function's entry.
    pub fn find_function(
        &self,
        function_index: FunctionIndex,
    ) -> (&CarriedExtension, &'static FunctionEntry) {
        let function_entry = find_entry(function_index);
        let extension_facts = &EXTENSION_ITEMS[function_entry.extension_index as usize];
        let carried_extension = self
            .carried_items
            .iter()
            .find(|carried_extension| {
                core::ptr::eq(carried_extension.extension_facts, extension_facts)
            })
            .expect("a program carries the extensions it calls");
        (carried_extension, function_entry)
    }

    /// The address of a function's short entry.
    pub fn find_short_entry(&self, function_index: FunctionIndex) -> u64 {
        let (carried_extension, function_entry) = self.find_function(function_index);
        carried_extension
            .compiled_piece
            .find_short_entry(function_entry.function_index)
            .expect("a call with few values is of a function with a short entry")
    }

    /// Every function of them, with its number in calls by name.
    pub fn list_functions(&self) -> impl Iterator<Item = (u32, &'static FunctionFacts)> {
        self.carried_items.iter().flat_map(|carried_extension| {
            let extension_facts = carried_extension.extension_facts;
            (0..extension_facts.function_count).map(move |function_index| {
                let function_entry =
                    find_entry((extension_facts.first_function + function_index) as FunctionIndex);
                (
                    carried_extension.first_number + function_index as u32,
                    function_entry.function_facts,
                )
            })
        })
    }

    /// The name of each, and the bytes its code takes in the program.
    pub fn list_sizes(&self) -> Vec<(&'static str, usize)> {
        self.carried_items
            .iter()
            .map(|carried_extension| {
                (
                    carried_extension.extension_facts.extension_name,
                    carried_extension.compiled_piece.piece_bytes.len(),
                )
            })
            .collect()
    }

    pub fn count_functions(&self) -> usize {
        self.carried_items
            .iter()
            .map(|carried_extension| carried_extension.extension_facts.function_count)
            .sum()
    }
}
