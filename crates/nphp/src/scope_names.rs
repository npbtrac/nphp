//! The names of a scope's variables: each has a slot, in the order the
//! code names them. Code that arrives while the script runs (from `eval`
//! or an include with a worked-out path) shares the scope that runs it:
//! its names are that scope's, then those only it has, so that reading it
//! takes no time for the names the scope already has.

use crate::script_program::NameMap;
use alloc::rc::Rc;
use alloc::vec::Vec;

/// A scope with fewer names of its own than this is searched by their keys,
/// eight at a time, which takes less time than a map.
const MAPPED_NAME_COUNT: usize = 128;

#[derive(Debug, Clone, Default)]
pub struct ScopeNames {
    /// The names of the scope that runs the code, for code that arrives
    /// while the script runs; `None` when it has none.
    shared_names: Option<Rc<ScopeNames>>,
    /// How many names are shared: the slot of the first of its own.
    shared_count: usize,
    own_names: Vec<Rc<str>>,
    /// The highest half of each own name's [`find_text_key`].
    own_key_items: Vec<u32>,
    /// The slot of each of its own names; empty until there are
    /// [`MAPPED_NAME_COUNT`].
    slot_map: NameMap<Rc<str>, u32>,
}

impl ScopeNames {
    /// The names of code that runs in the scope with `shared_names`.
    pub fn share_names(shared_names: &Rc<ScopeNames>) -> ScopeNames {
        // A scope with no names of its own only passes on another's.
        let shared_names = match &shared_names.shared_names {
            Some(outer_names) if shared_names.own_names.is_empty() => outer_names,
            _ => shared_names,
        };
        ScopeNames {
            shared_names: Some(Rc::clone(shared_names)),
            shared_count: shared_names.count_names(),
            own_names: Vec::new(),
            own_key_items: Vec::new(),
            slot_map: NameMap::default(),
        }
    }

    pub fn count_names(&self) -> usize {
        self.shared_count + self.own_names.len()
    }

    /// The name of the variable in `variable_slot`.
    pub fn find_name(&self, variable_slot: usize) -> Option<&str> {
        let mut scope_names = self;
        while variable_slot < scope_names.shared_count {
            scope_names = scope_names.shared_names.as_deref()?;
        }
        scope_names
            .own_names
            .get(variable_slot - scope_names.shared_count)
            .map(|variable_name| &**variable_name)
    }

    /// The slot of the variable named `variable_name`.
    pub fn find_slot(&self, variable_name: &str) -> Option<usize> {
        self.find_byte_slot(variable_name.as_bytes())
    }

    /// [`ScopeNames::find_slot`], by a name's bytes, which are compared as
    /// they are: no variable the code names has a name that isn't UTF-8,
    /// so such a name is found nowhere, with no step to check it.
    pub fn find_slot_by_bytes(&self, name_bytes: &[u8]) -> Option<u32> {
        self.find_byte_slot(name_bytes)
            .map(|variable_slot| variable_slot as u32)
    }

    /// Adds a name that has no slot yet; gives its slot.
    pub fn add_name(&mut self, variable_name: &str) -> usize {
        let variable_slot = self.count_names();
        let name_key = find_text_key(variable_name.as_bytes());
        let variable_name: Rc<str> = variable_name.into();
        self.own_key_items.push((name_key >> 32) as u32);
        self.own_names.push(Rc::clone(&variable_name));
        if !self.slot_map.is_empty() {
            self.slot_map.insert(variable_name, variable_slot as u32);
        } else if self.own_names.len() >= MAPPED_NAME_COUNT {
            self.slot_map = (self.shared_count as u32..)
                .zip(&self.own_names)
                .map(|(own_slot, own_name)| (Rc::clone(own_name), own_slot))
                .collect();
        }
        variable_slot
    }

    /// Frees what finds a slot by its name fast, when nothing will look
    /// for many; frees the list's spare room.
    pub fn forget_slots(&mut self) {
        self.slot_map = NameMap::default();
        self.own_names.shrink_to_fit();
        self.own_key_items.shrink_to_fit();
    }

    /// Every name, by slot.
    pub fn list_names(&self) -> impl Iterator<Item = &str> {
        (0..self.count_names()).filter_map(|variable_slot| self.find_name(variable_slot))
    }

    /// The names that no other scope shares, each with its slot.
    pub fn list_own_names(&self) -> impl Iterator<Item = (usize, &str)> {
        (self.shared_count..).zip(self.own_names.iter().map(|own_name| &**own_name))
    }

    fn find_byte_slot(&self, name_bytes: &[u8]) -> Option<usize> {
        let name_key = (find_text_key(name_bytes) >> 32) as u32;
        let mut scope_names = self;
        loop {
            if let Some(variable_slot) = scope_names.find_own_slot(name_bytes, name_key) {
                return Some(variable_slot);
            }
            scope_names = scope_names.shared_names.as_deref()?;
        }
    }

    #[inline]
    fn find_own_slot(&self, name_bytes: &[u8], name_key: u32) -> Option<usize> {
        if !self.slot_map.is_empty() {
            // The map's names are text: one that isn't is in none.
            return self
                .slot_map
                .get(core::str::from_utf8(name_bytes).ok()?)
                .map(|&variable_slot| variable_slot as usize);
        }
        for (piece_index, key_piece) in self.own_key_items.chunks(8).enumerate() {
            // Every key of the piece, with no stop at one: in few steps.
            if !key_piece
                .iter()
                .fold(false, |is_found, &own_key| is_found | (own_key == name_key))
            {
                continue;
            }
            let first_index = piece_index * 8;
            let piece_names = &self.own_names[first_index..first_index + key_piece.len()];
            // Only the name whose key is the same is read.
            if let Some(own_index) =
                key_piece
                    .iter()
                    .zip(piece_names)
                    .position(|(&own_key, own_name)| {
                        own_key == name_key && own_name.as_bytes() == name_bytes
                    })
            {
                return Some(self.shared_count + first_index + own_index);
            }
        }
        None
    }
}

/// A string's key: its length, and its first and last eight bytes.
#[inline]
pub(crate) fn find_text_key(text_bytes: &[u8]) -> u64 {
    let (first_number, last_number) = match (text_bytes.first_chunk(), text_bytes.last_chunk()) {
        (Some(first_bytes), Some(last_bytes)) => (
            u64::from_le_bytes(*first_bytes),
            u64::from_le_bytes(*last_bytes),
        ),
        _ => (
            text_bytes.iter().fold(0, |text_number, &text_byte| {
                text_number << 8 | u64::from(text_byte)
            }),
            0,
        ),
    };
    (first_number ^ last_number.rotate_left(29))
        .wrapping_add(text_bytes.len() as u64)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

/// The same names in the same order, however they are shared.
impl PartialEq for ScopeNames {
    fn eq(&self, other_names: &ScopeNames) -> bool {
        self.count_names() == other_names.count_names()
            && self.list_names().eq(other_names.list_names())
    }
}

#[cfg(test)]
mod scope_names_tests {
    use super::ScopeNames;
    use alloc::rc::Rc;
    use alloc::string::ToString;

    /// A shared scope's names come first, then the code's own, with few
    /// names and with many.
    #[test]
    fn finds_shared_and_own_names() {
        for name_count in [1, 5, 40, 300] {
            let mut outer_names = ScopeNames::default();
            for name_index in 0..name_count {
                let variable_name = "outer".to_string() + &name_index.to_string();
                assert_eq!(outer_names.find_slot(&variable_name), None);
                assert_eq!(outer_names.add_name(&variable_name), name_index);
            }
            let outer_names = Rc::new(outer_names);
            // A level with no names of its own changes nothing.
            let middle_names = Rc::new(ScopeNames::share_names(&outer_names));
            assert!(*middle_names == *outer_names);
            let mut inner_names = ScopeNames::share_names(&middle_names);
            for name_index in 0..name_count {
                let variable_name = "inner".to_string() + &name_index.to_string();
                assert_eq!(
                    inner_names.add_name(&variable_name),
                    name_count + name_index
                );
            }
            assert_eq!(inner_names.count_names(), 2 * name_count);
            for (variable_slot, variable_name) in inner_names.list_names().enumerate() {
                assert_eq!(inner_names.find_slot(variable_name), Some(variable_slot));
                assert_eq!(inner_names.find_name(variable_slot), Some(variable_name));
            }
            assert_eq!(inner_names.list_names().count(), 2 * name_count);
            assert_eq!(inner_names.find_slot_by_bytes(b"outer0"), Some(0));
            assert_eq!(inner_names.find_slot_by_bytes(b"\xFF"), None);
            assert_eq!(inner_names.find_name(2 * name_count), None);
            inner_names.forget_slots();
            assert_eq!(inner_names.find_slot("inner0"), Some(name_count));
        }
    }
}
