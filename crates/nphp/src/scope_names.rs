//! The names of a scope's variables: each has a slot, in the order the
//! code names them. Code that arrives while the script runs (from `eval`
//! or an include with a worked-out path) shares the scope that runs it:
//! its names are that scope's, then those only it has, so that reading it
//! takes no time for the names the scope already has.

use crate::script_program::NameMap;
use alloc::rc::Rc;
use alloc::vec::Vec;

/// A scope with fewer names of its own than this is searched from its
/// first name to its last, which takes less time than a map.
const MAPPED_NAME_COUNT: usize = 12;

#[derive(Debug, Clone, Default)]
pub struct ScopeNames {
    /// The names of the scope that runs the code, for code that arrives
    /// while the script runs; `None` when it has none.
    shared_names: Option<Rc<ScopeNames>>,
    /// How many names are shared: the slot of the first of its own.
    shared_count: usize,
    own_names: Vec<Rc<str>>,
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
        let mut scope_names = self;
        loop {
            if let Some(variable_slot) = scope_names.find_own_slot(variable_name) {
                return Some(variable_slot);
            }
            scope_names = scope_names.shared_names.as_deref()?;
        }
    }

    /// [`ScopeNames::find_slot`], by a name's bytes: no variable the code
    /// names has a name that isn't UTF-8.
    pub fn find_slot_by_bytes(&self, name_bytes: &[u8]) -> Option<u32> {
        self.find_slot(core::str::from_utf8(name_bytes).ok()?)
            .map(|variable_slot| variable_slot as u32)
    }

    /// Adds a name that has no slot yet; gives its slot.
    pub fn add_name(&mut self, variable_name: &str) -> usize {
        let variable_slot = self.count_names();
        let variable_name: Rc<str> = variable_name.into();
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
    }

    /// Every name, by slot.
    pub fn list_names(&self) -> impl Iterator<Item = &str> {
        (0..self.count_names()).filter_map(|variable_slot| self.find_name(variable_slot))
    }

    /// The names that no other scope shares, each with its slot.
    pub fn list_own_names(&self) -> impl Iterator<Item = (usize, &str)> {
        (self.shared_count..).zip(self.own_names.iter().map(|own_name| &**own_name))
    }

    fn find_own_slot(&self, variable_name: &str) -> Option<usize> {
        if !self.slot_map.is_empty() {
            return self
                .slot_map
                .get(variable_name)
                .map(|&variable_slot| variable_slot as usize);
        }
        self.own_names
            .iter()
            .position(|own_name| **own_name == *variable_name)
            .map(|own_index| self.shared_count + own_index)
    }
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
        for name_count in [1, 5, 40] {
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
