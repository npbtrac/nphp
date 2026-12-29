//! A script after the front end has read and checked it, with every file
//! it includes: what interpreter mode runs and what compiler mode turns
//! into machine code.
//!
//! A value can be of several types ([`ScriptConstant`] lists them), and
//! every variable has a fixed place (a slot) in its scope: the script's
//! own variables, shared by every file (an included file sees the
//! variables of the file that includes it), or a function's.

use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use crate::array_blocks::ArrayValue;
use crate::scope_names::{ScopeNames, sort_by_order};
use crate::source_files::FileCheck;
use crate::source_lexer::SourceNotice;
use crate::value_rules::{
    ArithmeticOperator, CastKind, ComparisonOperator, FindKind, ScopeUse, StepDirection,
    is_integer_range,
};
use crate::value_types::TypeSet;

/// A map by name: a hash map in nphp, an ordered map in the runtime's
/// piece for code from `eval`, which has no standard library.
#[cfg(not(nphp_runtime))]
pub type NameMap<Key, Value> =
    std::collections::HashMap<Key, Value, crate::name_hasher::NameHashBuilder>;
#[cfg(nphp_runtime)]
pub type NameMap<Key, Value> = sorted_map::SortedMap<Key, Value>;

/// The runtime's map by name. Each kind of key and value a tree map is
/// made for brings some 4 KiB of code into every program with `eval`;
/// this one brings a few hundred bytes, and the code that keeps the
/// order once.
#[cfg(nphp_runtime)]
pub mod sorted_map {
    use alloc::vec::Vec;
    use core::borrow::Borrow;
    use core::cmp::Ordering;

    /// The most places one list of a [`PlaceOrder`] holds: a list with
    /// more is cut in two. A new entry moves the places after it in its
    /// list only, so a map a script fills without end (a function from
    /// each `eval`) costs it no more for each one.
    const MAX_LIST_LENGTH: usize = 48;

    /// A map whose entries are read in the order of their keys, as a
    /// tree map's are, with the part of its methods the runtime uses.
    /// The entries are in one list, a new one at its end; a
    /// [`PlaceOrder`] holds their places in the order of their keys.
    #[derive(Clone)]
    pub struct SortedMap<Key, Value> {
        entry_items: Vec<(Key, Value)>,
        place_order: PlaceOrder,
    }

    /// A place in a [`SortedMap`] for a key: with a value or without.
    pub enum Entry<'map, Key, Value> {
        Occupied(OccupiedEntry<'map, Key, Value>),
        Vacant(VacantEntry<'map, Key, Value>),
    }

    /// The place of a key that is in the map.
    pub struct OccupiedEntry<'map, Key, Value> {
        sorted_map: &'map mut SortedMap<Key, Value>,
        order_place: OrderPlace,
    }

    /// The place of a key that is not in the map.
    pub struct VacantEntry<'map, Key, Value> {
        sorted_map: &'map mut SortedMap<Key, Value>,
        order_place: OrderPlace,
        entry_key: Key,
    }

    /// A map's entries in the order of their keys.
    pub struct OrderedEntries<'map, Key, Value> {
        place_items: core::iter::Flatten<core::slice::Iter<'map, Vec<u32>>>,
        entry_items: &'map [(Key, Value)],
    }

    /// The places of a map's entries in the order of their keys: short
    /// lists in order, one after another, none of them empty. It knows
    /// no key and no value, so its code is in a program once, for every
    /// kind of map.
    #[derive(Clone, Default)]
    struct PlaceOrder {
        list_items: Vec<Vec<u32>>,
    }

    /// Which list of a [`PlaceOrder`], and where in it.
    #[derive(Clone, Copy)]
    struct OrderPlace {
        list_index: usize,
        place_index: usize,
    }

    impl PlaceOrder {
        /// Where the entry a key belongs to is (`Ok`), or where it would
        /// go (`Err`): in the last list that starts at or before it.
        /// `compare_entry` compares the key of the entry at a place of
        /// the map's list with the key that is asked for.
        fn find_place(
            &self,
            compare_entry: &mut dyn FnMut(u32) -> Ordering,
        ) -> Result<OrderPlace, OrderPlace> {
            let later_index = self
                .list_items
                .partition_point(|place_list| compare_entry(place_list[0]) != Ordering::Greater);
            let Some(list_index) = later_index.checked_sub(1) else {
                return Err(OrderPlace {
                    list_index: 0,
                    place_index: 0,
                });
            };
            match self.list_items[list_index]
                .binary_search_by(|&entry_place| compare_entry(entry_place))
            {
                Ok(place_index) => Ok(OrderPlace {
                    list_index,
                    place_index,
                }),
                Err(place_index) => Err(OrderPlace {
                    list_index,
                    place_index,
                }),
            }
        }

        fn read_place(&self, order_place: OrderPlace) -> usize {
            self.list_items[order_place.list_index][order_place.place_index] as usize
        }

        fn write_place(&mut self, order_place: OrderPlace, entry_place: usize) {
            self.list_items[order_place.list_index][order_place.place_index] = entry_place as u32;
        }

        /// Puts an entry's place where `find_place` said it goes: a list
        /// that grew too long is cut in two.
        fn add_place(&mut self, order_place: OrderPlace, entry_place: usize) {
            let entry_place = u32::try_from(entry_place).expect("a map has fewer entries");
            if self.list_items.is_empty() {
                self.list_items.push(Vec::new());
            }
            let place_list = &mut self.list_items[order_place.list_index];
            place_list.insert(order_place.place_index, entry_place);
            if place_list.len() > MAX_LIST_LENGTH {
                let later_list = place_list.split_off(place_list.len() / 2);
                self.list_items
                    .insert(order_place.list_index + 1, later_list);
            }
        }

        fn remove_place(&mut self, order_place: OrderPlace) -> usize {
            let place_list = &mut self.list_items[order_place.list_index];
            let entry_place = place_list.remove(order_place.place_index);
            if place_list.is_empty() {
                self.list_items.remove(order_place.list_index);
            }
            entry_place as usize
        }
    }

    impl<Key, Value> Default for SortedMap<Key, Value> {
        fn default() -> Self {
            SortedMap {
                entry_items: Vec::new(),
                place_order: PlaceOrder::default(),
            }
        }
    }

    impl<Key, Value> core::fmt::Debug for SortedMap<Key, Value> {
        fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
            formatter.write_str("SortedMap")
        }
    }

    impl<Key: PartialEq, Value: PartialEq> PartialEq for SortedMap<Key, Value> {
        fn eq(&self, other_map: &Self) -> bool {
            self.entry_items.len() == other_map.entry_items.len() && self.into_iter().eq(other_map)
        }
    }

    impl<Key: Ord, Value> SortedMap<Key, Value> {
        pub fn new() -> Self {
            SortedMap::default()
        }

        pub fn len(&self) -> usize {
            self.entry_items.len()
        }

        pub fn is_empty(&self) -> bool {
            self.entry_items.is_empty()
        }

        pub fn clear(&mut self) {
            self.entry_items.clear();
            self.place_order.list_items.clear();
        }

        pub fn get<Asked>(&self, asked_key: &Asked) -> Option<&Value>
        where
            Key: Borrow<Asked>,
            Asked: Ord + ?Sized,
        {
            let order_place = self.find_place(asked_key).ok()?;
            Some(&self.entry_items[self.read_place(order_place)].1)
        }

        pub fn get_mut<Asked>(&mut self, asked_key: &Asked) -> Option<&mut Value>
        where
            Key: Borrow<Asked>,
            Asked: Ord + ?Sized,
        {
            let order_place = self.find_place(asked_key).ok()?;
            let entry_place = self.read_place(order_place);
            Some(&mut self.entry_items[entry_place].1)
        }

        pub fn get_key_value<Asked>(&self, asked_key: &Asked) -> Option<(&Key, &Value)>
        where
            Key: Borrow<Asked>,
            Asked: Ord + ?Sized,
        {
            let order_place = self.find_place(asked_key).ok()?;
            let (entry_key, entry_value) = &self.entry_items[self.read_place(order_place)];
            Some((entry_key, entry_value))
        }

        pub fn contains_key<Asked>(&self, asked_key: &Asked) -> bool
        where
            Key: Borrow<Asked>,
            Asked: Ord + ?Sized,
        {
            self.find_place(asked_key).is_ok()
        }

        pub fn insert(&mut self, entry_key: Key, entry_value: Value) -> Option<Value> {
            match self.find_place(&entry_key) {
                Ok(order_place) => {
                    let entry_place = self.read_place(order_place);
                    Some(core::mem::replace(
                        &mut self.entry_items[entry_place].1,
                        entry_value,
                    ))
                }
                Err(order_place) => {
                    self.add_entry(order_place, entry_key, entry_value);
                    None
                }
            }
        }

        pub fn remove<Asked>(&mut self, asked_key: &Asked) -> Option<Value>
        where
            Key: Borrow<Asked>,
            Asked: Ord + ?Sized,
        {
            let order_place = self.find_place(asked_key).ok()?;
            Some(self.remove_entry(order_place))
        }

        pub fn entry(&mut self, entry_key: Key) -> Entry<'_, Key, Value> {
            match self.find_place(&entry_key) {
                Ok(order_place) => Entry::Occupied(OccupiedEntry {
                    sorted_map: self,
                    order_place,
                }),
                Err(order_place) => Entry::Vacant(VacantEntry {
                    sorted_map: self,
                    order_place,
                    entry_key,
                }),
            }
        }

        pub fn iter(&self) -> OrderedEntries<'_, Key, Value> {
            self.into_iter()
        }

        /// In the order of the list, not that of the keys.
        pub fn iter_mut(&mut self) -> impl Iterator<Item = (&Key, &mut Value)> {
            self.entry_items
                .iter_mut()
                .map(|(entry_key, entry_value)| (&*entry_key, entry_value))
        }

        pub fn keys(&self) -> impl Iterator<Item = &Key> {
            self.into_iter().map(|(entry_key, _)| entry_key)
        }

        pub fn values(&self) -> impl Iterator<Item = &Value> {
            self.into_iter().map(|(_, entry_value)| entry_value)
        }

        /// In the order of the list, not that of the keys.
        pub fn values_mut(&mut self) -> impl Iterator<Item = &mut Value> {
            self.entry_items
                .iter_mut()
                .map(|(_, entry_value)| entry_value)
        }

        /// Asks in the order of the list, not that of the keys.
        pub fn retain(&mut self, mut keep_entry: impl FnMut(&Key, &mut Value) -> bool) {
            let mut entry_place = 0;
            while let Some((entry_key, entry_value)) = self.entry_items.get_mut(entry_place) {
                if keep_entry(entry_key, entry_value) {
                    entry_place += 1;
                } else {
                    match self.find_entry(entry_place) {
                        // The last entry is at this place now.
                        Ok(order_place) => drop(self.remove_entry(order_place)),
                        Err(_) => entry_place += 1,
                    }
                }
            }
        }

        /// Where a key's entry is in the order (`Ok`), or where it would
        /// go (`Err`).
        fn find_place<Asked>(&self, asked_key: &Asked) -> Result<OrderPlace, OrderPlace>
        where
            Key: Borrow<Asked>,
            Asked: Ord + ?Sized,
        {
            let entry_items = &self.entry_items;
            self.place_order.find_place(&mut |entry_place| {
                entry_items[entry_place as usize].0.borrow().cmp(asked_key)
            })
        }

        /// Where the entry at a place of the list is in the order.
        fn find_entry(&self, asked_place: usize) -> Result<OrderPlace, OrderPlace> {
            let entry_items = &self.entry_items;
            self.place_order.find_place(&mut |entry_place| {
                entry_items[entry_place as usize]
                    .0
                    .cmp(&entry_items[asked_place].0)
            })
        }

        /// The place in the list of the entry `find_place` found.
        fn read_place(&self, order_place: OrderPlace) -> usize {
            self.place_order.read_place(order_place)
        }

        /// Puts an entry where `find_place` said it goes, and says where
        /// in the list it is.
        fn add_entry(
            &mut self,
            order_place: OrderPlace,
            entry_key: Key,
            entry_value: Value,
        ) -> usize {
            let entry_place = self.entry_items.len();
            self.place_order.add_place(order_place, entry_place);
            self.entry_items.push((entry_key, entry_value));
            entry_place
        }

        /// Takes an entry out: the last entry of the list goes where it
        /// was, and the order is told so.
        fn remove_entry(&mut self, order_place: OrderPlace) -> Value {
            let entry_place = self.place_order.remove_place(order_place);
            let last_place = self.entry_items.len() - 1;
            if entry_place != last_place
                && let Ok(last_order) = self.find_entry(last_place)
            {
                self.place_order.write_place(last_order, entry_place);
            }
            self.entry_items.swap_remove(entry_place).1
        }
    }

    impl<'map, Key: Ord, Value> Entry<'map, Key, Value> {
        pub fn or_insert(self, default_value: Value) -> &'map mut Value {
            self.or_insert_with(|| default_value)
        }

        pub fn or_insert_with(self, make_value: impl FnOnce() -> Value) -> &'map mut Value {
            match self {
                Entry::Occupied(occupied_entry) => occupied_entry.into_mut(),
                Entry::Vacant(vacant_entry) => vacant_entry.insert(make_value()),
            }
        }

        pub fn or_default(self) -> &'map mut Value
        where
            Value: Default,
        {
            self.or_insert_with(Value::default)
        }
    }

    impl<'map, Key: Ord, Value> OccupiedEntry<'map, Key, Value> {
        pub fn get(&self) -> &Value {
            &self.sorted_map.entry_items[self.read_place()].1
        }

        pub fn get_mut(&mut self) -> &mut Value {
            let entry_place = self.read_place();
            &mut self.sorted_map.entry_items[entry_place].1
        }

        pub fn into_mut(self) -> &'map mut Value {
            let entry_place = self.read_place();
            &mut self.sorted_map.entry_items[entry_place].1
        }

        pub fn insert(&mut self, entry_value: Value) -> Value {
            core::mem::replace(self.get_mut(), entry_value)
        }

        pub fn remove(self) -> Value {
            self.sorted_map.remove_entry(self.order_place)
        }

        fn read_place(&self) -> usize {
            self.sorted_map.read_place(self.order_place)
        }
    }

    impl<'map, Key: Ord, Value> VacantEntry<'map, Key, Value> {
        pub fn key(&self) -> &Key {
            &self.entry_key
        }

        pub fn insert(self, entry_value: Value) -> &'map mut Value {
            let entry_place =
                self.sorted_map
                    .add_entry(self.order_place, self.entry_key, entry_value);
            &mut self.sorted_map.entry_items[entry_place].1
        }
    }

    impl<'map, Key, Value> Iterator for OrderedEntries<'map, Key, Value> {
        type Item = (&'map Key, &'map Value);

        fn next(&mut self) -> Option<Self::Item> {
            let (entry_key, entry_value) = &self.entry_items[*self.place_items.next()? as usize];
            Some((entry_key, entry_value))
        }
    }

    impl<Key: Ord, Value> Extend<(Key, Value)> for SortedMap<Key, Value> {
        fn extend<Source: IntoIterator<Item = (Key, Value)>>(&mut self, entry_source: Source) {
            for (entry_key, entry_value) in entry_source {
                self.insert(entry_key, entry_value);
            }
        }
    }

    impl<Key: Ord, Value> FromIterator<(Key, Value)> for SortedMap<Key, Value> {
        fn from_iter<Source: IntoIterator<Item = (Key, Value)>>(entry_source: Source) -> Self {
            let mut sorted_map = SortedMap::default();
            sorted_map.extend(entry_source);
            sorted_map
        }
    }

    impl<Key, Value> IntoIterator for SortedMap<Key, Value> {
        type Item = (Key, Value);
        type IntoIter = alloc::vec::IntoIter<(Key, Value)>;

        fn into_iter(self) -> Self::IntoIter {
            let mut taken_items: Vec<Option<(Key, Value)>> =
                self.entry_items.into_iter().map(Some).collect();
            let ordered_items: Vec<(Key, Value)> = self
                .place_order
                .list_items
                .iter()
                .flatten()
                .filter_map(|&entry_place| taken_items[entry_place as usize].take())
                .collect();
            ordered_items.into_iter()
        }
    }

    impl<'map, Key, Value> IntoIterator for &'map SortedMap<Key, Value> {
        type Item = (&'map Key, &'map Value);
        type IntoIter = OrderedEntries<'map, Key, Value>;

        fn into_iter(self) -> Self::IntoIter {
            OrderedEntries {
                place_items: self.place_order.list_items.iter().flatten(),
                entry_items: &self.entry_items,
            }
        }
    }

    impl<Key: Ord, Value, Asked> core::ops::Index<&Asked> for SortedMap<Key, Value>
    where
        Key: Borrow<Asked>,
        Asked: Ord + ?Sized,
    {
        type Output = Value;

        fn index(&self, asked_key: &Asked) -> &Value {
            self.get(asked_key).expect("the key is in the map")
        }
    }
}

/// The script and every file it includes.
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptProgram {
    /// The files; the script itself is the first.
    pub file_items: Vec<ScriptFile>,
    /// The variables' names of the script's own scope, by slot.
    pub variable_names: Rc<ScopeNames>,
    /// Every function a call or a declaration names, by the index a
    /// [`ScriptExpression::CallFunction`] gives.
    pub function_items: Vec<ScriptFunction>,
    /// Whether the script's own scope finds variables by name (`$$name`),
    /// so its variables' names are kept while it runs.
    pub finds_variables_by_name: bool,
    /// Which of its variables can lose their values.
    pub unset_scope: UnsetScope,
    /// Whether code that arrives while the script runs can declare
    /// functions (`eval`), so a call to a function no file declares is
    /// a call by its name, which finds such a function.
    pub uses_eval: bool,
    /// Whether a call is given a new element of an array: `add($list[])`.
    pub gives_new_elements: bool,
    /// For code that arrives while the script runs: the variables of the
    /// scope that runs it which the code can read or change, by slot;
    /// `None` for all of them (it finds variables by name).
    pub shared_slot_items: Option<Vec<u32>>,
    /// The slot, in the script's own scope, of each variable
    /// `$GLOBALS['name']` names in the script, by the index
    /// [`ScriptExpression::GlobalName`] gives.
    pub global_slot_items: Vec<u32>,
    /// Whether the files it includes have to be the ones that were read:
    /// with `&`, `global` or `static`, one that changed since stops the
    /// run (interpreter mode).
    pub keeps_files: bool,
    /// Whether it makes a closure, or takes a function as a value.
    pub makes_closures: bool,
    /// Whether the program has a `global` or a `static` variable.
    pub links_variables: bool,
    /// The script's own variables that share a reference with one of a
    /// function, by slot: `global` made it.
    pub linked_global_slots: Vec<u32>,
    /// Whether a variable found by its name is given a reference
    /// (`global $$name`, `&$$name`, `&$GLOBALS['name']`).
    pub shares_names: bool,
    /// The scopes any of whose variables may have a reference, as one is
    /// given to a variable whose name is worked out there: by function,
    /// `None` for the script's own (`shared_names.rs`).
    pub sharing_scopes: Vec<Option<u32>>,
    /// Whether a function may give one of the script's own variables a
    /// reference (`global`, `&$GLOBALS['name']`), or run code that arrives,
    /// which may.
    pub links_globals: bool,
    /// Whether functions find the script's own variables by worked-out
    /// names only in `global $$name`, and all those names are known.
    pub links_known_names: bool,
    /// How many slots after the script's variables its `static` variables
    /// have.
    pub static_count: usize,
    pub static_start_items: Vec<StaticStart>,
    /// Whether the program has `$GLOBALS`: a call to one of its functions
    /// may then read or change the script's own variables.
    pub uses_globals: bool,
    /// Whether it writes an element of a variable found by name: a value
    /// read by name is then let go of as soon as it is used, or the array
    /// would be copied when it is written.
    pub changes_named_items: bool,
    /// Whether it is code that arrives while the script runs: its own
    /// scope is that of whatever runs it.
    pub is_arriving_code: bool,
}

/// Says of a function code that arrives calls, by its name, whether other
/// code declared it already, with no parameter `&$name` and no reference
/// as its result. That stays so, as no function is declared twice.
pub type PlainFinder<'finder> = &'finder mut dyn FnMut(&str) -> bool;

impl ScriptProgram {
    /// Whether its calls may find functions of other code: code from
    /// `eval` or an include with a worked-out path runs beside it, or it is
    /// such code.
    pub fn finds_outside_functions(&self) -> bool {
        self.uses_eval || self.is_arriving_code
    }

    /// Whether code that arrives while the script runs is the same as
    /// `other_program`. Never for one that declares a function: a second
    /// declaration of it stops the script, so no two texts share it.
    pub(crate) fn is_same_plain_code(&self, other_program: &ScriptProgram) -> bool {
        let ScriptProgram {
            file_items,
            variable_names,
            function_items,
            finds_variables_by_name,
            unset_scope,
            uses_eval,
            gives_new_elements,
            shared_slot_items,
            global_slot_items,
            keeps_files,
            makes_closures,
            links_variables,
            linked_global_slots,
            shares_names,
            sharing_scopes,
            links_globals,
            links_known_names,
            static_count,
            static_start_items,
            uses_globals,
            changes_named_items,
            is_arriving_code,
        } = self;
        *file_items == other_program.file_items
            && *variable_names == other_program.variable_names
            && *finds_variables_by_name == other_program.finds_variables_by_name
            && *unset_scope == other_program.unset_scope
            && *uses_eval == other_program.uses_eval
            && *gives_new_elements == other_program.gives_new_elements
            && *shared_slot_items == other_program.shared_slot_items
            && *global_slot_items == other_program.global_slot_items
            && *keeps_files == other_program.keeps_files
            && *makes_closures == other_program.makes_closures
            && *links_variables == other_program.links_variables
            && *linked_global_slots == other_program.linked_global_slots
            && *shares_names == other_program.shares_names
            && *sharing_scopes == other_program.sharing_scopes
            && *links_globals == other_program.links_globals
            && *links_known_names == other_program.links_known_names
            && *static_count == other_program.static_count
            && *static_start_items == other_program.static_start_items
            && *uses_globals == other_program.uses_globals
            && *changes_named_items == other_program.changes_named_items
            && *is_arriving_code == other_program.is_arriving_code
            && function_items.len() == other_program.function_items.len()
            && function_items
                .iter()
                .zip(&other_program.function_items)
                .all(|(left_function, right_function)| {
                    left_function.function_body.is_none()
                        && right_function.function_body.is_none()
                        && left_function.function_name == right_function.function_name
                        && left_function.first_name == right_function.first_name
                        && left_function.is_called == right_function.is_called
                        && left_function.is_spread_called == right_function.is_spread_called
                        && left_function.call_index == right_function.call_index
                        && left_function.is_contested == right_function.is_contested
                })
    }
}

/// A function a call or a declaration names.
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptFunction {
    /// The name as the declaration writes it, or the first call when no
    /// file declares it.
    pub function_name: String,
    /// The name as the script writes it first, when the declaration
    /// writes it in another way: that of the calls that don't keep their
    /// own ([`ScriptExpression::CallFunction`]).
    pub first_name: Option<String>,
    /// What a declaration gives; `None` when no file declares it, so a
    /// call to it stops the script.
    pub function_body: Option<FunctionBody>,
    /// Whether the code calls it by this name, or may find it by a
    /// worked-out one for a call that names a parameter of it: code that
    /// arrives while the script runs often only declares functions.
    pub is_called: bool,
    /// Whether a call of it by this name has `...<value>`, which finds it
    /// when it runs.
    pub is_spread_called: bool,
    /// The function its calls run, by index: itself, but for a name that
    /// the script's own file declares at its top level beside other
    /// declarations, whose calls all run that one.
    pub call_index: usize,
    /// Whether something else can take its name before its declaration
    /// runs: another declaration, code that arrives while the script
    /// runs, or PHP, whose function has it. Its declaration then looks
    /// for the name, and a call finds it by its name, when it is not on
    /// from the start.
    pub is_contested: bool,
    /// Whether it is a closure's: no name finds it.
    pub is_unnamed: bool,
}

impl ScriptFunction {
    /// The name as the script writes it first.
    pub fn find_first_name(&self) -> &str {
        self.first_name.as_deref().unwrap_or(&self.function_name)
    }

    /// Whether it exists from the script's start: the script's own file
    /// declares it, at its top level. Any other exists once its
    /// declaration has run.
    pub fn is_on_from_start(&self) -> bool {
        self.function_body.as_ref().is_some_and(|function_body| {
            function_body.is_top_level && function_body.file_index == 0 || self.is_unnamed
        })
    }
}

/// What makes a closure ([`ScriptExpression::CreateClosure`]).
#[derive(Debug, Clone, PartialEq)]
pub struct ClosureCreation {
    /// The function it calls, which no name finds.
    pub function_index: usize,
    /// The values it takes along, in the order of the function's
    /// [`FunctionBody::captured_items`]: variables of the scope it is made
    /// in.
    pub value_items: Vec<CapturedValue>,
    pub line_number: u32,
    /// Written `fn`.
    pub is_arrow: bool,
    /// Written `static function` or `static fn`.
    pub is_static: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CapturedValue {
    /// `use ($name)`, or `use (&$name)` when the value is a
    /// [`ScriptExpression::ShareVariable`].
    GivenValue(ScriptExpression),
    /// A variable an arrow function reads: no value, and no warning, when
    /// it has none.
    ValueIfSet(ScriptExpression),
    /// A reference of the closure's own, with this value at first: what
    /// keeps a `static` variable.
    NewReference(ScriptExpression),
}

/// A variable of a closure's function that has its value from the closure
/// when a call starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapturedVariable {
    pub variable_slot: usize,
    /// Whether what it has is a reference.
    pub is_reference: bool,
    /// Whether it has a value for sure: `use ($name)` gives `null` for a
    /// variable with none, an arrow function takes none.
    pub is_set: bool,
}

/// A declared function: `function name($first, $second) { ... }`.
#[derive(Debug, Clone, PartialEq)]
pub struct FunctionBody {
    /// The file that declares it, by its index in `file_items` (the
    /// first, when several scopes include that file).
    pub file_index: usize,
    /// The line of its `function`, which PHP names for it.
    pub declared_line: u32,
    /// Whether its declaration is at the top level of its file, outside
    /// any `if`, loop and function: PHP declares it before the file's
    /// first statement runs.
    pub is_top_level: bool,
    /// Its parameters, in order: they are its first variables.
    pub parameter_items: Vec<FunctionParameter>,
    /// The variables a closure's function has from its closure; none for
    /// any other.
    pub captured_items: Vec<CapturedVariable>,
    /// The types of what it returns; `None` when it says none.
    pub returned_type: Option<TypeSet>,
    /// The line of its last `}`, where it ends with no `return`.
    pub last_line: u32,
    /// Its variables' names, by slot in its own scope.
    pub variable_names: Rc<ScopeNames>,
    pub statement_list: Vec<ScriptStatement>,
    /// Whether its scope finds variables by name (`$$name`), so its
    /// variables' names are kept while it runs.
    pub finds_variables_by_name: bool,
    /// Which of its variables can lose their values.
    pub unset_scope: UnsetScope,
    /// Whether it asks for the values of its call (`func_num_args`,
    /// `func_get_arg`), so its frame keeps how many it got, and those
    /// past its parameters.
    pub keeps_argument_list: bool,
    /// The line of `...$rest`, when the variable after its parameters is
    /// that: the list of the values past them.
    pub rest_line: Option<u32>,
    /// Whether that is `&...$rest`.
    pub is_rest_reference: bool,
    /// Whether it is `function &name()`: what it gives is always a
    /// reference.
    pub gives_reference: bool,
}

impl FunctionBody {
    /// How many of its parameters a call must give a value: those with no
    /// default value, which come first (PHP takes one before them that has
    /// a default value as one that has none).
    pub fn count_required(&self) -> usize {
        self.parameter_items
            .iter()
            .filter(|function_parameter| function_parameter.default_value.is_none())
            .count()
    }

    /// Whether a call gives it a variable, not its value (`&$name`).
    pub fn has_references(&self) -> bool {
        self.is_rest_reference
            || self
                .parameter_items
                .iter()
                .any(|function_parameter| function_parameter.is_reference)
    }

    /// Whether it says the type of a parameter, or of what it returns.
    pub fn has_types(&self) -> bool {
        self.returned_type.is_some()
            || self
                .parameter_items
                .iter()
                .any(|function_parameter| function_parameter.declared_type.is_some())
    }

    /// Whether a call can leave out a parameter before its last value whose
    /// default value PHP works out before it checks the type of a parameter
    /// before that one.
    pub fn may_fill_first(&self) -> bool {
        let last_filled = self.parameter_items.len().saturating_sub(2);
        self.count_required() <= last_filled
            && self
                .parameter_items
                .iter()
                .take(last_filled)
                .any(|function_parameter| function_parameter.declared_type.is_some())
    }

    /// The parameter of this name (in the case the declaration writes it),
    /// by its place in the list.
    pub fn find_parameter(&self, parameter_name: &[u8]) -> Option<usize> {
        self.list_parameter_names()
            .position(|declared_name| declared_name.as_bytes() == parameter_name)
    }

    /// The parameters' names, in order.
    pub fn list_parameter_names(&self) -> impl Iterator<Item = &str> {
        self.variable_names
            .list_own_names()
            .take(self.parameter_items.len())
            .map(|(_, parameter_name)| &**parameter_name)
    }
}

/// A parameter of a function: `$name` or `$name = <default>`. Its name is
/// its variable's ([`FunctionBody::variable_names`]).
#[derive(Debug, Clone, PartialEq)]
pub struct FunctionParameter {
    /// What it holds when a call gives it no value: a constant expression,
    /// worked out when a call needs it. `None` when each call must give it
    /// one.
    pub default_value: Option<ScriptExpression>,
    /// The types its value may have; `None` when it says none.
    pub declared_type: Option<TypeSet>,
    /// Whether it is `&$name`: the variable a call gives it, not its value.
    pub is_reference: bool,
    /// Its line in the declaration (its type's, when it has one), where PHP
    /// names what goes wrong with it.
    pub line_number: u32,
}

/// PHP's error for a value that is no variable given to a parameter
/// `&$name`.
pub fn describe_shared_argument(
    script_program: &ScriptProgram,
    function_index: usize,
    parameter_index: usize,
) -> String {
    let script_function = &script_program.function_items[function_index];
    let parameter_name = script_function
        .function_body
        .as_ref()
        .and_then(|function_body| function_body.list_parameter_names().nth(parameter_index));
    format!(
        "{}(): Argument #{}{} could not be passed by reference",
        script_function.function_name,
        parameter_index + 1,
        // PHP has no name for one of `&...$rest`.
        parameter_name
            .map(|parameter_name| format!(" (${parameter_name})"))
            .unwrap_or_default()
    )
}

impl FunctionParameter {
    /// Whether its type is checked on a copy of its value: it is by
    /// reference, and some value is not of the type.
    pub fn is_checked_apart(&self) -> bool {
        self.is_reference
            && self
                .declared_type
                .is_some_and(|type_set| !type_set.has_types(TypeSet::MIXED_TYPE))
    }
}

/// One file of the program, as one scope includes it: a file included
/// by the script and inside a function is read once for each, since its
/// variables are the script's in one and the function's in the other.
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptFile {
    /// The file as nphp names it in messages.
    pub file_name: String,
    /// Where the file is: the folder of an `include` in it.
    pub file_path: String,
    /// The file's path with every link and `..` followed (its path when
    /// it can't be found): an `include_once` of it by another path finds
    /// it ran.
    pub canonical_path: String,
    /// Whether it has `declare(strict_types=1)`: the calls in it convert no
    /// value but a whole number to a float, and what its functions return
    /// is not converted either.
    pub is_strict: bool,
    pub statement_list: Vec<ScriptStatement>,
    /// The function whose variables the file's are, when an `include`
    /// inside that function includes it; `None` for the script's.
    pub frame_function: Option<usize>,
    /// The functions the file declares at its top level, with their lines:
    /// they exist from the moment the file's `include` runs (the script's
    /// own file's, from the start). One inside an `if`, a loop or a
    /// function is a [`ScriptStatement::DeclareFunction`].
    pub declared_function_items: Vec<(usize, u32)>,
    /// What PHP warns about in how the file is written: given each time
    /// the file runs, before its first statement.
    pub notice_items: Vec<SourceNotice>,
    /// In interpreter mode, what says at each `include` whether the file
    /// changed since it was read; `None` for a file that is never read
    /// again (the script's own, and all of them in compiler mode).
    pub file_check: Option<RefCell<FileCheck>>,
}

impl ScriptProgram {
    /// Where a function is declared: its file, by index, and the line;
    /// `None` when no file declares it.
    pub fn find_declared_spot(&self, function_index: usize) -> Option<(usize, u32)> {
        let function_body = self.function_items[function_index].function_body.as_ref()?;
        Some((function_body.file_index, function_body.declared_line))
    }

    /// The functions that have a body, in the order they are listed in
    /// (`get_defined_functions`): file by file, a file's declarations at
    /// its top level first, then those a run declares (inside an `if`, a
    /// loop or a function), each as written.
    #[cfg_attr(nphp_runtime, allow(dead_code))]
    pub fn list_declared_order(&self) -> Vec<usize> {
        let mut is_listed_items: Vec<bool> =
            core::iter::repeat_n(false, self.function_items.len()).collect();
        for &(function_index, _) in self
            .file_items
            .iter()
            .flat_map(|script_file| &script_file.declared_function_items)
        {
            is_listed_items[function_index] = true;
        }
        let mut later_file_items: Vec<Vec<(u32, usize)>> =
            self.file_items.iter().map(|_| Vec::new()).collect();
        for (function_index, &is_listed) in is_listed_items.iter().enumerate() {
            if !is_listed
                && let Some((file_index, declared_line)) = self.find_declared_spot(function_index)
                && let Some(later_items) = later_file_items.get_mut(file_index)
            {
                later_items.push((declared_line, function_index));
            }
        }
        let mut ordered_items = Vec::new();
        for (script_file, mut later_items) in self.file_items.iter().zip(later_file_items) {
            ordered_items.extend(
                script_file
                    .declared_function_items
                    .iter()
                    .map(|&(function_index, _)| function_index),
            );
            sort_by_order(&mut later_items, |&(declared_line, function_index)| {
                u64::from(declared_line) << 32 | function_index as u64
            });
            ordered_items.extend(
                later_items
                    .into_iter()
                    .map(|(_, function_index)| function_index),
            );
        }
        ordered_items
    }

    /// Which variables of a scope can lose their values: a function's, or
    /// the script's own.
    #[cfg_attr(nphp_runtime, allow(dead_code))]
    pub fn find_unset_scope(&self, function_index: Option<usize>) -> &UnsetScope {
        function_index
            .and_then(|function_index| self.function_items[function_index].function_body.as_ref())
            .map_or(&self.unset_scope, |function_body| {
                &function_body.unset_scope
            })
    }
}

/// Which of the four words includes a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IncludeKind {
    IncludeEach,
    IncludeOnce,
    RequireEach,
    RequireOnce,
}

impl IncludeKind {
    pub fn find_word(self) -> &'static str {
        match self {
            IncludeKind::IncludeEach => "include",
            IncludeKind::IncludeOnce => "include_once",
            IncludeKind::RequireEach => "require",
            IncludeKind::RequireOnce => "require_once",
        }
    }

    /// `require` and `require_once`: a file that can't be opened is an
    /// error.
    pub fn is_required(self) -> bool {
        matches!(self, IncludeKind::RequireEach | IncludeKind::RequireOnce)
    }

    pub fn is_once(self) -> bool {
        matches!(self, IncludeKind::IncludeOnce | IncludeKind::RequireOnce)
    }

    /// The kind's number, for compiler mode's runtime (1 to 4; 0 is
    /// `eval`).
    pub fn find_number(self) -> u64 {
        match self {
            IncludeKind::IncludeEach => 1,
            IncludeKind::IncludeOnce => 2,
            IncludeKind::RequireEach => 3,
            IncludeKind::RequireOnce => 4,
        }
    }

    #[cfg_attr(not(nphp_runtime), allow(dead_code))]
    pub fn find_kind_of(kind_number: u64) -> Option<IncludeKind> {
        [
            IncludeKind::IncludeEach,
            IncludeKind::IncludeOnce,
            IncludeKind::RequireEach,
            IncludeKind::RequireOnce,
        ]
        .into_iter()
        .find(|include_kind| include_kind.find_number() == kind_number)
    }
}

/// Some of a scope's variables, by slot: a bit for each, 64 to a word, up
/// to the last one here.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SlotSet {
    word_items: Vec<u64>,
}

impl SlotSet {
    /// Adds a slot; `false` when it was here.
    pub fn add_slot(&mut self, variable_slot: usize) -> bool {
        let word_index = variable_slot / 64;
        let slot_bit = 1 << (variable_slot % 64);
        if word_index >= self.word_items.len() {
            self.word_items.resize(word_index + 1, 0);
        }
        let is_new = self.word_items[word_index] & slot_bit == 0;
        self.word_items[word_index] |= slot_bit;
        is_new
    }

    pub fn has_slot(&self, variable_slot: usize) -> bool {
        self.word_items
            .get(variable_slot / 64)
            .is_some_and(|slot_word| slot_word >> (variable_slot % 64) & 1 != 0)
    }

    /// Takes the slots here out of `slot_words`, which has a bit for each
    /// slot too.
    pub fn clear_slots(&self, slot_words: &mut [u64]) {
        for (left_word, slot_word) in slot_words.iter_mut().zip(&self.word_items) {
            *left_word &= !slot_word;
        }
    }
}

/// The variables of a scope that code in it can take the value of away
/// (`unset`), by name or not.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnsetScope {
    /// Whether it can be any of them: by its name (`unset($$name)`), or in
    /// code that arrives while the script runs.
    pub reaches_any_variable: bool,
    /// The slots of those `unset` names, in order.
    pub slot_items: SlotSet,
    /// Whether the scope has labels, which `goto` reaches from places
    /// where fewer variables have a value.
    pub has_labels: bool,
    /// The variables of the script's own scope `unset($GLOBALS['name'])`
    /// names, in any scope: no place in the code surely has them set.
    pub outside_slots: SlotSet,
    /// Whether `unset($GLOBALS[<value>])` can name any of them.
    pub reaches_outside: bool,
    /// Whether the scope changes an array or a string where it is: writes
    /// or takes out an element, moves an array's pointer, or `.=`. That
    /// copies one that something else holds too, so in such a scope what a
    /// call was given goes as soon as the call ends.
    pub changes_in_place: bool,
    /// Whether one of them is an array: anything but `$name .= <value>`.
    pub changes_arrays: bool,
}

impl UnsetScope {
    /// Whether the code of a function can take the variable's value away.
    pub fn is_reached_outside(&self, variable_slot: usize) -> bool {
        self.reaches_outside || self.outside_slots.has_slot(variable_slot)
    }

    /// Whether what calls hold must go when they end: also when code that
    /// arrives while the scope runs may change its variables.
    pub fn may_change_in_place(&self) -> bool {
        self.changes_in_place || self.reaches_any_variable
    }

    /// The same for an array that a value the scope is done with holds.
    pub fn may_change_arrays(&self) -> bool {
        self.changes_arrays || self.reaches_any_variable
    }

    /// The scope changes an array where it is.
    pub fn note_array_change(&mut self) {
        self.changes_in_place = true;
        self.changes_arrays = true;
    }

    /// Whether any variable can lose its value.
    pub fn may_unset_any(&self) -> bool {
        self.reaches_any_variable || !self.slot_items.word_items.is_empty()
    }

    /// Whether a variable that had a value may have none for sure further
    /// on.
    pub fn may_forget_any(&self) -> bool {
        self.has_labels || self.may_unset_any()
    }

    /// Whether the variable in `variable_slot` can lose its value.
    pub fn may_unset(&self, variable_slot: usize) -> bool {
        self.reaches_any_variable || self.slot_items.has_slot(variable_slot)
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(not(nphp_runtime), derive(PartialEq))]
pub enum ScriptStatement {
    /// Text outside the tags.
    PrintText(Vec<u8>),
    /// `echo <value>;`
    EchoValue {
        echo_value: ScriptExpression,
        /// The line of the value's last token, where PHP says a value
        /// can't be printed.
        line_number: u32,
    },
    /// `unset($name);`: the variable has no value any more; nothing
    /// happens when it has none.
    UnsetVariable {
        assign_target: AssignTarget,
        line_number: u32,
    },
    /// An expression whose value isn't used: `$a = 1;`, `$i++;`,
    /// `(void)find_item();`.
    EvaluateExpression(ScriptExpression),
    /// `if (...) { ... }`, its `elseif`s in order, and its `else` (empty
    /// when there is none).
    IfBranch {
        branch_items: Vec<ConditionBranch>,
        else_list: Vec<ScriptStatement>,
    },
    /// `while (condition) { ... }`.
    WhileLoop {
        condition_value: ScriptExpression,
        body_list: Vec<ScriptStatement>,
        /// The line of `while`.
        line_number: u32,
    },
    /// `do { ... } while (condition);`.
    DoLoop {
        body_list: Vec<ScriptStatement>,
        condition_value: ScriptExpression,
        /// The line of `do`.
        line_number: u32,
    },
    /// `for (<start>; <condition>; <step>) { <body> }`: each part is any
    /// number of expressions; the last condition decides, and a loop with
    /// none goes on.
    ForLoop {
        start_items: Vec<ScriptExpression>,
        condition_items: Vec<ScriptExpression>,
        step_items: Vec<ScriptExpression>,
        body_list: Vec<ScriptStatement>,
        /// The line of `for`.
        line_number: u32,
    },
    /// `foreach (<value> as <key> => <value>)`, or with no key: over the
    /// array as it was when the loop started.
    WalkArray {
        walked_value: ScriptExpression,
        value_target: AssignTarget,
        key_target: Option<AssignTarget>,
        body_list: Vec<ScriptStatement>,
        /// The line of the `foreach`.
        line_number: u32,
    },
    /// `switch (<subject>) { case <value>: ... default: ... }`: runs from
    /// the first case equal to the subject (`==`), through those after it,
    /// to a `break`.
    SwitchBranch {
        subject_value: ScriptExpression,
        case_items: Vec<SwitchCase>,
        /// The line of `switch`.
        line_number: u32,
    },
    /// `break <levels>;` (`continue` of a `switch` too): goes on after the
    /// loop or `switch` that many levels up.
    LeaveLoop { level_count: u32 },
    /// `continue <levels>;`: goes on with the next turn of the loop that
    /// many levels up.
    ContinueLoop { level_count: u32 },
    /// `function name() { ... }` inside an `if`, a loop, a `switch` or
    /// another function: the function exists from the moment this runs.
    DeclareFunction {
        function_index: usize,
        /// The line of `function`.
        line_number: u32,
    },
    /// `<label>:`, by the label's number in its file.
    PlaceLabel(usize),
    /// `goto <label>;`.
    JumpToLabel {
        label_index: usize,
        line_number: u32,
    },
    /// Goes on at the label when one of the variables is a reference
    /// (`plain_loops.rs`).
    #[cfg(not(nphp_runtime))]
    LeavePlain {
        slot_items: Box<[u32]>,
        /// Also when a handler of errors is set.
        looks_for_handler: bool,
        label_index: usize,
    },
    /// The `foreach` after it has the same temporary values as the other
    /// with this number, as a jump goes from the one's body to the
    /// other's.
    #[cfg(not(nphp_runtime))]
    ShareWalk(usize),
    /// `return <value>;` or `return;`: ends the call, which gives the
    /// value (`null` when there is none); at the top level of code
    /// `eval` runs, ends that code, and `eval` gives the value.
    ReturnValue {
        return_value: Option<ScriptExpression>,
        line_number: u32,
    },
    /// `global $name;` or `static $name = <value>;` (`linked_variables.rs`).
    LinkVariable(LinkedBox),
}

#[cfg(not(nphp_runtime))]
type LinkedBox = Box<LinkedVariable>;
/// Code that arrives while the script runs has none.
#[cfg(nphp_runtime)]
type LinkedBox = LinkedVariable;

/// None, so that the program's runtime is built without what links one.
#[cfg(nphp_runtime)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkedPlace {}

/// What a variable of a scope is linked with, in the script's own frame.
#[cfg(not(nphp_runtime))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkedPlace {
    /// The script's variable of that name, by its place in
    /// [`ScriptProgram::global_slot_items`].
    GlobalVariable(usize),
    /// The slot of that number after the script's variables, which keeps
    /// what a `static` variable has. One whose first value is worked out
    /// when its declaration first runs has the slot after it too, which
    /// says whether that happened.
    StaticVariable(usize),
}

/// One variable of a `global` or `static` statement.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkedVariable {
    pub variable_slot: usize,
    pub linked_place: LinkedPlace,
    /// The value a `static` variable starts with; none for a `global`, and
    /// for one that has it from the start ([`StaticStart`]).
    pub initial_value: Option<ScriptExpression>,
    /// The variable, when the declaration makes it and the linked one
    /// share a reference; none when each use is one of the linked slot, or
    /// the variable is the script's own.
    pub shared_target: Option<AssignTarget>,
}

/// What a `static` variable has when the file `file_index` starts.
#[derive(Debug, Clone, PartialEq)]
pub struct StaticStart {
    pub file_index: usize,
    /// Its slot, as [`LinkedPlace::StaticVariable`] has it.
    pub static_index: usize,
    /// The value written for it; none when it is worked out later.
    pub start_value: Option<ScriptExpression>,
    /// Whether it is one of a file's own code, which is new each time the
    /// file runs.
    pub is_fresh: bool,
}

#[cfg(not(nphp_runtime))]
impl ScriptStatement {
    /// The lists of statements inside it, in the order they are written:
    /// they are not there until [`Self::give_inner_lists`] has them back.
    pub fn take_inner_lists(&mut self) -> Vec<Vec<ScriptStatement>> {
        self.list_inner_lists()
            .into_iter()
            .map(core::mem::take)
            .collect()
    }

    pub fn give_inner_lists(&mut self, inner_lists: Vec<Vec<ScriptStatement>>) {
        for (own_list, inner_list) in self.list_inner_lists().into_iter().zip(inner_lists) {
            *own_list = inner_list;
        }
    }

    pub(crate) fn list_inner_lists(&mut self) -> Vec<&mut Vec<ScriptStatement>> {
        match self {
            ScriptStatement::IfBranch {
                branch_items,
                else_list,
            } => branch_items
                .iter_mut()
                .map(|condition_branch| &mut condition_branch.body_list)
                .chain([else_list])
                .collect(),
            ScriptStatement::WhileLoop { body_list, .. }
            | ScriptStatement::DoLoop { body_list, .. }
            | ScriptStatement::ForLoop { body_list, .. }
            | ScriptStatement::WalkArray { body_list, .. } => vec![body_list],
            ScriptStatement::SwitchBranch { case_items, .. } => case_items
                .iter_mut()
                .map(|switch_case| &mut switch_case.body_list)
                .collect(),
            ScriptStatement::PrintText(_)
            | ScriptStatement::EchoValue { .. }
            | ScriptStatement::UnsetVariable { .. }
            | ScriptStatement::EvaluateExpression(_)
            | ScriptStatement::LeaveLoop { .. }
            | ScriptStatement::ContinueLoop { .. }
            | ScriptStatement::DeclareFunction { .. }
            | ScriptStatement::PlaceLabel(_)
            | ScriptStatement::JumpToLabel { .. }
            | ScriptStatement::ReturnValue { .. }
            | ScriptStatement::LinkVariable(_) => Vec::new(),
            #[cfg(not(nphp_runtime))]
            ScriptStatement::LeavePlain { .. } | ScriptStatement::ShareWalk(_) => Vec::new(),
        }
    }
}

/// The program's runtime compares prepared code only, whose statements are
/// thrown away: two lists that have some are not the same.
#[cfg(nphp_runtime)]
impl PartialEq for ScriptStatement {
    fn eq(&self, _: &ScriptStatement) -> bool {
        false
    }
}

/// A value written in the script.
#[derive(Debug, Clone, PartialEq)]
pub enum ScriptConstant {
    NullValue,
    BooleanValue(bool),
    IntegerNumber(i64),
    FloatNumber(f64),
    TextBytes(Vec<u8>),
    /// An array whose keys and values are all written in the script: made
    /// once, when its code is compiled.
    ArrayItems(ArrayValue),
}

/// `<key> => <value>` or `<value>` between `[` and `]`.
#[derive(Debug, Clone, PartialEq)]
pub struct ArrayElement {
    pub key_value: Option<ScriptExpression>,
    pub element_value: ScriptExpression,
    /// `...<value>`: the value's own elements.
    pub is_spread: bool,
    /// Where the value starts: the line PHP names.
    pub line_number: u32,
}

/// A condition and the statements it runs.
#[derive(Debug, Clone, PartialEq)]
pub struct ConditionBranch {
    pub condition_value: ScriptExpression,
    pub body_list: Vec<ScriptStatement>,
}

/// `case <value>:` or `default:`, and the statements up to the next one.
#[derive(Debug, Clone, PartialEq)]
pub struct SwitchCase {
    /// `None` for `default`.
    pub case_value: Option<ScriptExpression>,
    /// Where the value ends: the line PHP names when it compares it.
    pub line_number: u32,
    pub body_list: Vec<ScriptStatement>,
}

/// `<value>, <value> => <result>` in a `match`.
#[derive(Debug, Clone, PartialEq)]
pub struct MatchArm {
    /// Each value with the line it ends on; none for `default`.
    pub condition_items: Vec<(ScriptExpression, u32)>,
    pub arm_value: ScriptExpression,
}

/// `&&` or `||`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogicOperator {
    LogicalAnd,
    LogicalOr,
}

/// The variable an expression changes.
#[derive(Debug, Clone, PartialEq)]
pub enum AssignTarget {
    /// `$name`, by its slot.
    VariableSlot(usize),
    /// `$$name` or `${<name>}`, by the value of its name.
    NamedVariable {
        name_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `$text[key]` or a longer one (`$text[0][1]`), by the variable and
    /// its keys, in order; `None` for `[]`.
    TextOffset {
        base_target: Box<AssignTarget>,
        key_items: Vec<Option<ScriptExpression>>,
        line_number: u32,
    },
    /// `[$first, , [$second]]` or `list(...)`: what takes the elements of
    /// an array; `None` for one that is passed over.
    ElementList {
        pattern_items: Vec<Option<PatternElement>>,
    },
    /// `&$name` or `&$list[...]`, only as what a `foreach` gives its value
    /// to and in a [`AssignTarget::ElementList`]: it becomes the element
    /// itself.
    SharedTarget(Box<AssignTarget>),
}

impl ScriptExpression {
    /// Whether it gives a reference, not a value: `&$name` in an array.
    pub fn is_shared_element(&self) -> bool {
        matches!(
            self,
            ScriptExpression::ShareVariable { .. } | ScriptExpression::ShareElement { .. }
        ) || matches!(self, ScriptExpression::SharedCall(shared_call)
            if shared_call.shared_use != SharedUse::ReadValue)
    }
}

impl AssignTarget {
    /// Whether it takes an element itself, not its value: `&$name`, or a
    /// list with one in it.
    pub fn has_shared_target(&self) -> bool {
        match self {
            AssignTarget::SharedTarget(_) => true,
            AssignTarget::ElementList { pattern_items } => has_shared_pattern(pattern_items),
            _ => false,
        }
    }
}

/// [`AssignTarget::has_shared_target`] of a list.
pub fn has_shared_pattern(pattern_items: &[Option<PatternElement>]) -> bool {
    pattern_items
        .iter()
        .flatten()
        .any(|pattern_element| pattern_element.element_target.has_shared_target())
}

/// `<key> => <target>` or `<target>` in a list that takes an array apart.
#[derive(Debug, Clone, PartialEq)]
pub struct PatternElement {
    /// `None` when the list has no keys: the place in it is the key.
    pub key_value: Option<ScriptExpression>,
    pub element_target: AssignTarget,
    pub line_number: u32,
}

/// A string with variables in it: one of its parts, and its line.
#[derive(Debug, Clone, PartialEq)]
pub struct TemplatePart {
    pub part_value: ScriptExpression,
    pub line_number: u32,
}

/// What `<operator>=` does with the variable's value and the other one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombineOperator {
    /// `+=`, `-=`, `*=`, `/=`, `%=`, `**=`, `&=`, `|=`, `^=`, `<<=`, `>>=`.
    ComputeNumber(ArithmeticOperator),
    /// `.=`.
    JoinText,
}

#[derive(Debug, Clone)]
#[cfg_attr(not(nphp_runtime), derive(PartialEq))]
pub enum ScriptExpression {
    ConstantValue(ScriptConstant),
    /// `[<value>, <key> => <value>]` or `array(...)`.
    ArrayLiteral {
        element_items: Vec<ArrayElement>,
        line_number: u32,
    },
    /// `__FILE__` or `__DIR__`: the full path of a file of the site, or
    /// its folder, then `added_bytes`. Interpreter mode gives
    /// `place_text`; a compiled program gives the root of the place it
    /// runs in and the part of `place_text` below the site's root (epic
    /// 16, story 1). `added_bytes` are texts written after it with `.`
    /// (`__DIR__ . '/lib'`), which the path is joined with once, when it
    /// is made.
    PlacePath {
        place_text: String,
        added_bytes: Vec<u8>,
    },
    /// Reading a variable; stops the script if it has no value yet.
    VariableRead {
        variable_slot: usize,
        line_number: u32,
    },
    /// `$$name` or `${<value>}`: the variable whose name is the value's
    /// text, in the scope that runs; stops the script if it has no value.
    VariableByName {
        name_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// The name in `$GLOBALS[<name>]`, as the name of a
    /// [`ScriptExpression::VariableByName`] and of the others by name: the
    /// variable is the script's own, whatever scope runs. `global_index`:
    /// its place in [`ScriptProgram::global_slot_items`], when the name is
    /// written in the script.
    GlobalName {
        name_value: Box<ScriptExpression>,
        global_index: Option<usize>,
    },
    /// `global $$name;`: the variable of the scope that has the name the
    /// value gives, and the script's own of that name, share a reference.
    LinkNames {
        name_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// Whether the name is a string and that of no variable of the scope;
    /// then the variable in `linked_slot` has the reference of the
    /// script's own of that name (`plain_names.rs`).
    LinkPlainName {
        name_value: Box<ScriptExpression>,
        linked_slot: usize,
        line_number: u32,
    },
    /// Whether none of these variables is a reference (`plain_loops.rs`).
    #[cfg(not(nphp_runtime))]
    ArePlain {
        slot_items: Box<[u32]>,
        /// And no handler of errors is set.
        looks_for_handler: bool,
    },
    /// `$GLOBALS`: a copy of the script's own variables, as an array by
    /// their names.
    ListGlobals {
        line_number: u32,
    },
    /// `compact(...)`, `extract(...)` or `get_defined_vars()`: works on
    /// the variables of the scope that runs.
    UseScope {
        scope_use: ScopeUse,
        argument_items: Vec<ScriptExpression>,
        line_number: u32,
    },
    /// `compact('first', 'second')` with only names written in the script:
    /// each with the slot of its variable.
    CompactNames {
        name_items: Vec<(String, usize)>,
        line_number: u32,
    },
    /// `$$name = <value>` or `${<name>} = <value>`: the name is worked
    /// out first, then the value; gives the value. Makes the variable when
    /// the scope has none of that name.
    AssignByName {
        name_value: Box<ScriptExpression>,
        assigned_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `$name(<values>)` or `call_user_func(<name>, <values>)`: the
    /// function the name's value names is found first, then the values
    /// are worked out, then it is called.
    CallByName {
        name_value: Box<ScriptExpression>,
        argument_items: Vec<ScriptExpression>,
        /// The line each value ends on, when one is not on the call's.
        argument_lines: Box<[u32]>,
        find_kind: FindKind,
        /// Whether it is a call of one of nphp's own functions as any
        /// other's, `min(1, 2)`
        /// ([`crate::value_rules::find_named_number`]).
        is_named: bool,
        line_number: u32,
    },
    /// `function (...) use (...) { ... }` or `fn (...) => ...`: a closure
    /// with the values it takes along.
    CreateClosure(Box<ClosureCreation>),
    /// `name(...)`: the function the name's value names, as a closure.
    FunctionValue {
        name_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `<left> |> <right>`: the left value is worked out, then the call,
    /// in which [`Self::PipedValue`] is that value.
    PipeValue {
        left_value: Box<ScriptExpression>,
        piped_call: Box<ScriptExpression>,
    },
    /// The left side of the [`Self::PipeValue`] it is in, innermost first.
    PipedValue,
    /// `function_exists(<value>)` or `is_callable(<value>)`: `true` or
    /// `false`.
    CheckFunction {
        checked_value: Box<ScriptExpression>,
        find_kind: FindKind,
        line_number: u32,
    },
    /// `func_num_args()`.
    CountArguments {
        line_number: u32,
    },
    /// `func_get_args()`.
    ListArguments {
        line_number: u32,
    },
    /// `...<value>` among the values of a call: the value's elements.
    SpreadValue {
        spread_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `[$first, $second] = <value>`: the value's elements go into the
    /// targets, in order. Gives the value.
    TakeApart {
        pattern_items: Vec<Option<PatternElement>>,
        source_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// A constant read by the name written in the script (`TAX_PERCENT`),
    /// which `define` makes while the script runs.
    ReadConstant {
        constant_name: String,
        line_number: u32,
    },
    /// `func_get_arg(<position>)`.
    ReadArgument {
        position_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `$name = <value>`, which gives the value.
    AssignVariable {
        variable_slot: usize,
        assigned_value: Box<ScriptExpression>,
        /// The variable's line, where PHP reads a value that is a
        /// variable itself.
        line_number: u32,
    },
    /// `<condition> ? <chosen> : <other>`, or, with no chosen value,
    /// `<condition> ?: <other>`, which gives the condition's own value
    /// when it is true.
    ChooseValue {
        condition_value: Box<ScriptExpression>,
        chosen_value: Option<Box<ScriptExpression>>,
        other_value: Box<ScriptExpression>,
        /// Where the condition ends.
        line_number: u32,
    },
    /// A string with variables in it (`"n{$loop_value}"`, a heredoc): its
    /// parts' texts, one after the other.
    JoinParts {
        part_items: Vec<TemplatePart>,
    },
    /// `<container>[<key>]`: an array's element or a string's character.
    ReadOffset {
        container_value: Box<ScriptExpression>,
        key_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `$list[<key>] = <value>`: the value is what is written; of a
    /// string, the character, or `null` when it has no such place.
    AssignOffset {
        assign_target: AssignTarget,
        assigned_value: Box<ScriptExpression>,
    },
    /// `$name = &$other`: both have one value from now on, which is the
    /// expression's.
    AssignReference {
        assign_target: AssignTarget,
        source_target: AssignTarget,
        line_number: u32,
    },
    /// The name of a variable that is a slot of the script's own frame for
    /// the whole function, as `global` and `static` make it: only where
    /// [`ScriptExpression::SharedName`] can be.
    LinkedName {
        linked_place: LinkedPlace,
    },
    /// The name of a variable of the scope that is used with `&`, by its
    /// slot: only as the name of a [`ScriptExpression::VariableByName`] or
    /// an [`AssignTarget::NamedVariable`], which every use of such a
    /// variable becomes (`shared_variables.rs`). `is_global`: written as
    /// `$GLOBALS['name']`, which PHP's warning says.
    SharedName {
        variable_slot: usize,
        is_global: bool,
    },
    /// `&$list[...]` in an array, as what a list with `&` or a `foreach` by
    /// reference takes apart, or given to a parameter `&$name`: the
    /// element's reference.
    ShareElement {
        element_target: AssignTarget,
        /// `$list[]` given to a function, which nothing has said takes it
        /// by reference yet.
        is_argument: bool,
    },
    /// The variable a `foreach` by reference goes over: it needs no
    /// reference for that where nothing unsets it.
    WalkVariable {
        variable_slot: usize,
    },
    /// A variable given to a parameter `&$name`: the two have one value from
    /// then on. Also where [`Self::ShareElement`] is.
    ShareVariable {
        variable_slot: usize,
    },
    /// Any other value given to the parameter `&$name` with this index of
    /// this function: PHP's notice when a call gives it, its error when
    /// not.
    ShareResult {
        shared_value: Box<ScriptExpression>,
        function_index: usize,
        parameter_index: usize,
        line_number: u32,
    },
    /// A value of a call that finds its function while the script runs,
    /// where one it may find has a parameter `&$name`.
    ShareFound(Box<FoundArgument>),
    /// `<checked> ?? <other>`: the first value, or, when it is `null` or a
    /// variable with no value (no warning), the other one, worked out only
    /// then.
    FallbackValue {
        checked_value: Box<ScriptExpression>,
        other_value: Box<ScriptExpression>,
    },
    /// `$name += <value>` and the other forms that work on the variable's
    /// value: the value is worked out first, then the variable is read
    /// and given the result, which is the expression's value.
    CombineAssign {
        assign_target: AssignTarget,
        combine_operator: CombineOperator,
        right_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `$name ??= <value>`: the variable's value, or, when it has none or
    /// is `null`, the value, worked out only then and given to it.
    FillAssign {
        assign_target: AssignTarget,
        filling_value: Box<ScriptExpression>,
        /// The variable's line.
        line_number: u32,
    },
    /// `<left> + <right>`, and `-`, `*`, `/`, `%`; `-<value>` is
    /// `<value> * -1`, as in PHP.
    ArithmeticValue {
        arithmetic_operator: ArithmeticOperator,
        left_value: Box<ScriptExpression>,
        right_value: Box<ScriptExpression>,
        line_number: u32,
        /// In a `const` or a default value, PHP never looks at the right
        /// side first ([`ScriptExpression::settle_constant_form`]).
        keeps_sides: bool,
    },
    /// `<left> . <right>`: the two values' texts, joined.
    JoinValues {
        left_value: Box<ScriptExpression>,
        right_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `<left> == <right>` and the other comparisons: `true` or `false`.
    CompareValues {
        comparison_operator: ComparisonOperator,
        left_value: Box<ScriptExpression>,
        right_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `!<value>`: `true` when the value counts as false.
    NotValue(Box<ScriptExpression>),
    /// `@<value>`: while it is worked out, only the errors that end the
    /// script are reported.
    SilencedValue(Box<ScriptExpression>),
    /// `<left> && <right>` or `<left> || <right>`: `true` or `false`; the
    /// right side is worked out only when the left one doesn't decide.
    LogicValue {
        logic_operator: LogicOperator,
        left_value: Box<ScriptExpression>,
        right_value: Box<ScriptExpression>,
    },
    /// `(int)<value>` and the other casts.
    CastValue {
        cast_kind: CastKind,
        inner_value: Box<ScriptExpression>,
        /// Where the value ends: the line PHP names.
        line_number: u32,
    },
    /// `isset(<value>, <value>)`: whether each is there and not `null`,
    /// with no warning, up to the first that isn't. Each is a variable or
    /// an offset of a value.
    CheckPresent {
        checked_items: Vec<ScriptExpression>,
    },
    /// `empty(<value>)`: whether the value is not there (no warning) or
    /// counts as false.
    CheckEmpty(Box<ScriptExpression>),
    /// `$name++` or `$name--`, which gives the value before, or
    /// `++$name` or `--$name`, which gives the new one.
    StepVariable {
        assign_target: AssignTarget,
        step_direction: StepDirection,
        gives_new_value: bool,
        line_number: u32,
    },
    /// `print <value>`: prints it, and gives 1.
    PrintValue {
        printed_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `match (<subject>) { ... }`: the result of the first arm with a
    /// value identical to the subject (`===`); stops the script when there
    /// is none.
    MatchValue {
        subject_value: Box<ScriptExpression>,
        arm_items: Vec<MatchArm>,
        /// Where the subject ends.
        line_number: u32,
    },
    /// `rand(<min>, <max>)`.
    RandomNumber {
        minimum_value: Box<ScriptExpression>,
        maximum_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `include '<name>'` with a fixed name (or `include_once`,
    /// `require`, `require_once`): runs the file, then gives the value of
    /// its `return`, or 1; `true` when it is `include_once` (or `require_once`) and it ran already.
    IncludeFile {
        file_index: usize,
        include_kind: IncludeKind,
        /// The name as written, when the file may be read again
        /// ([`ScriptFile::file_check`]).
        checked_name: Option<String>,
        line_number: u32,
    },
    /// `include <path>` with a path worked out while the script runs:
    /// the file is read and checked when the include runs, and runs in the
    /// scope that runs, as code from `eval` does.
    IncludePath {
        path_value: Box<ScriptExpression>,
        include_kind: IncludeKind,
        line_number: u32,
    },
    /// `eval(<code>)`: reads the value's text as PHP code, and runs it in
    /// the scope that runs, which gives the value of its `return`.
    EvalCode {
        code_value: Box<ScriptExpression>,
        line_number: u32,
    },
    /// `name(<value>, <value>)`: a call of the program's function
    /// `function_index`, with the values worked out from left to right.
    CallFunction {
        function_index: usize,
        /// The name as this call writes it, when that is not how the
        /// script writes it first: PHP names a function that doesn't
        /// exist as its call does.
        written_name: Option<Box<str>>,
        argument_items: Vec<ScriptExpression>,
        /// The line each value ends on, when one is not on the call's.
        argument_lines: Box<[u32]>,
        /// The line of the call's start, where PHP names a failed call.
        line_number: u32,
    },
    /// A call that gives its last values by name: `name(1, size: 2)`.
    NamedCall(Box<NamedCall>),
    /// A call with the values of an array, which may call a function with
    /// parameters by reference.
    SpreadCall(Box<SpreadCall>),
    /// What a call gives, where it may be a reference.
    SharedCall(Box<SharedCall>),
    /// `$name = &call()`: a reference becomes the variable's, any other
    /// value goes to it, with a notice.
    AssignShared(Box<AssignShared>),
}

/// Of prepared code, the default values of parameters are left: here only
/// constants are ever the same. Any other two make the runtime prepare the
/// code again, in place of using what it kept.
#[cfg(nphp_runtime)]
impl PartialEq for ScriptExpression {
    fn eq(&self, other_expression: &ScriptExpression) -> bool {
        match (self, other_expression) {
            (
                ScriptExpression::ConstantValue(left_constant),
                ScriptExpression::ConstantValue(right_constant),
            ) => left_constant == right_constant,
            _ => false,
        }
    }
}

/// A call whose last values each name their parameter.
#[derive(Debug, Clone, PartialEq)]
pub struct NamedCall {
    /// The call, a [`ScriptExpression::CallFunction`] or a
    /// [`ScriptExpression::CallByName`] with all its values, in the order
    /// they are written.
    pub call_expression: ScriptExpression,
    /// The names of its last values, in order.
    pub name_items: Vec<ArgumentName>,
}

/// A call that may give a reference, or, for [`SharedUse::GivenReference`],
/// any other value.
#[derive(Debug, Clone, PartialEq)]
pub struct SharedCall {
    pub call_expression: ScriptExpression,
    pub shared_use: SharedUse,
    pub line_number: u32,
}

/// What is done with what a call gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharedUse {
    /// Its value is read.
    ReadValue,
    /// Its reference is taken, if it is one.
    TakenReference,
    /// `$name = &call()`.
    AssignedReference,
    /// `return` in a function that gives a reference.
    GivenReference,
}

impl SharedUse {
    /// PHP's notice for what is no reference.
    pub fn find_notice(self) -> Option<&'static str> {
        match self {
            SharedUse::ReadValue | SharedUse::TakenReference => None,
            SharedUse::AssignedReference => Some("Only variables should be assigned by reference"),
            SharedUse::GivenReference => {
                Some("Only variable references should be returned by reference")
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AssignShared {
    pub assign_target: AssignTarget,
    /// A [`ScriptExpression::SharedCall`].
    pub source_value: ScriptExpression,
    pub line_number: u32,
}

/// `name(...$values)` or `call_user_func_array`, with the functions that
/// take some of its values by reference.
#[derive(Debug, Clone, PartialEq)]
pub struct SpreadCall {
    pub call_expression: ScriptExpression,
    /// What each of the functions takes so: its index, and the bytes
    /// [`crate::reference_blocks::SpreadSharing`] reads.
    pub sharing_items: Vec<(usize, Vec<u8>)>,
    /// Whether the call may be one of another function.
    pub is_found: bool,
    /// How the values are given to a function of other code than this
    /// program's, which says itself what it takes by reference; `None` when
    /// the call can't be one of such a function.
    pub asked_way: Option<u8>,
}

/// A value for a function a call finds while the script runs.
#[derive(Debug, PartialEq)]
pub struct FoundArgument {
    pub argument_value: ScriptExpression,
    /// The functions that take it by reference.
    pub sharing_items: Vec<SharingFunction>,
    /// The parameter it is for in a function of other code than this
    /// program's, which is asked when the call finds it; `None` when it
    /// can't find such a one.
    pub asked_parameter: Option<AskedParameter>,
    /// Whether `call_user_func` gives it.
    pub is_user_call: bool,
    /// Whether it is a variable nphp can't give by reference yet: one
    /// found by its name, or an element of what a call gives. The script
    /// stops when the call finds one of those functions.
    pub is_unbuilt: bool,
    pub line_number: u32,
}

impl Clone for FoundArgument {
    /// Its own code, which few scripts run: the copy of an expression is
    /// four times as long with this one's in it.
    #[cold]
    #[inline(never)]
    fn clone(&self) -> FoundArgument {
        FoundArgument {
            argument_value: self.argument_value.clone(),
            sharing_items: self.sharing_items.clone(),
            asked_parameter: self.asked_parameter.clone(),
            is_user_call: self.is_user_call,
            is_unbuilt: self.is_unbuilt,
            line_number: self.line_number,
        }
    }
}

/// A parameter of a function that isn't known when the code is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskedParameter {
    /// The one at this place, from 0.
    PlaceNumber(u32),
    ParameterName(String),
}

/// A function with a parameter `&$name` a call may find.
#[derive(Debug, Clone, PartialEq)]
pub struct SharingFunction {
    pub function_index: usize,
    /// The parameter the value is for.
    pub parameter_index: usize,
    /// PHP's warning when `call_user_func` calls it, which always gives
    /// values.
    pub user_warning: Option<String>,
}

/// The name of a value of a call: `size` in `name(size: 2)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArgumentName {
    pub argument_name: String,
    /// Where its value starts: the line PHP names when no parameter has
    /// that name.
    pub line_number: u32,
}

impl ScriptExpression {
    /// Whether it is what a call gives, as PHP sees it: some of PHP's own
    /// functions are worked out with no call.
    pub fn is_call_result(&self) -> bool {
        match self {
            ScriptExpression::CallFunction { .. }
            | ScriptExpression::NamedCall(_)
            | ScriptExpression::SpreadCall(_)
            | ScriptExpression::SharedCall(_)
            | ScriptExpression::CheckFunction { .. }
            | ScriptExpression::ReadArgument { .. }
            | ScriptExpression::RandomNumber { .. }
            | ScriptExpression::IncludeFile { .. }
            | ScriptExpression::IncludePath { .. }
            | ScriptExpression::EvalCode { .. } => true,
            ScriptExpression::PipeValue { piped_call, .. } => piped_call.is_call_result(),
            ScriptExpression::CallByName {
                name_value,
                argument_items,
                find_kind: FindKind::VariableCall,
                ..
            } if let ScriptExpression::ConstantValue(ScriptConstant::TextBytes(name_bytes)) =
                &**name_value =>
            {
                !matches!(
                    (name_bytes.as_slice(), argument_items.as_slice()),
                    (b"count" | b"sizeof" | b"dechex", [_])
                        | (b"min" | b"max", [_, _])
                        | (b"defined", [ScriptExpression::ConstantValue(_)])
                )
            }
            ScriptExpression::CallByName { .. } => true,
            ScriptExpression::SilencedValue(silenced_value) => silenced_value.is_call_result(),
            _ => false,
        }
    }

    /// Whether the expression gives `true` or `false`, whatever its
    /// values.
    pub fn gives_boolean(&self) -> bool {
        matches!(
            self,
            ScriptExpression::CompareValues { .. }
                | ScriptExpression::LogicValue { .. }
                | ScriptExpression::NotValue(_)
                | ScriptExpression::CheckPresent { .. }
                | ScriptExpression::CheckEmpty(_)
                | ScriptExpression::CastValue {
                    cast_kind: CastKind::BooleanValue,
                    ..
                }
                | ScriptExpression::ConstantValue(ScriptConstant::BooleanValue(_))
        )
    }

    /// Whether PHP works the expression out when it compiles the file:
    /// values written in it and operations on them. Gives what it knows
    /// of the value.
    pub fn find_fixed_kind(&self) -> Option<FixedKind> {
        match self {
            ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(_)) => {
                Some(FixedKind::WholeNumber)
            }
            ScriptExpression::ConstantValue(ScriptConstant::TextBytes(_)) => {
                Some(FixedKind::TextBytes)
            }
            ScriptExpression::ConstantValue(_) => Some(FixedKind::OtherValue),
            ScriptExpression::ArithmeticValue {
                arithmetic_operator,
                left_value,
                right_value,
                ..
            } => {
                let left_kind = left_value.find_fixed_kind()?;
                let right_kind = right_value.find_fixed_kind()?;
                let is_whole = left_kind == FixedKind::WholeNumber
                    && right_kind == FixedKind::WholeNumber
                    && !matches!(
                        arithmetic_operator,
                        ArithmeticOperator::DivideOperator | ArithmeticOperator::PowerOperator
                    );
                Some(if is_whole {
                    FixedKind::WholeNumber
                } else {
                    FixedKind::OtherValue
                })
            }
            ScriptExpression::JoinValues {
                left_value,
                right_value,
                ..
            } => {
                left_value.find_fixed_kind()?;
                right_value.find_fixed_kind()?;
                Some(FixedKind::TextBytes)
            }
            ScriptExpression::CompareValues {
                left_value,
                right_value,
                ..
            }
            | ScriptExpression::LogicValue {
                left_value,
                right_value,
                ..
            } => {
                left_value.find_fixed_kind()?;
                right_value.find_fixed_kind()?;
                Some(FixedKind::OtherValue)
            }
            ScriptExpression::NotValue(inner_value) => {
                inner_value.find_fixed_kind()?;
                Some(FixedKind::OtherValue)
            }
            ScriptExpression::CastValue {
                cast_kind,
                inner_value,
                ..
            } => {
                // PHP leaves the casts that warn for when the script runs.
                if let ScriptExpression::ConstantValue(ScriptConstant::FloatNumber(float_value)) =
                    **inner_value
                    && *cast_kind == CastKind::IntegerNumber
                    && !is_integer_range(float_value)
                {
                    return None;
                }
                inner_value.find_fixed_kind()?;
                Some(match cast_kind {
                    CastKind::IntegerNumber => FixedKind::WholeNumber,
                    CastKind::TextBytes => FixedKind::TextBytes,
                    _ => FixedKind::OtherValue,
                })
            }
            ScriptExpression::ReadOffset {
                container_value,
                key_value,
                ..
            } => {
                let container_kind = container_value.find_fixed_kind()?;
                key_value.find_fixed_kind()?;
                Some(match container_kind {
                    FixedKind::TextBytes => FixedKind::TextBytes,
                    _ => FixedKind::OtherValue,
                })
            }
            ScriptExpression::ArrayLiteral { element_items, .. } => {
                for array_element in element_items {
                    if array_element.is_spread {
                        return None;
                    }
                    if let Some(key_value) = &array_element.key_value {
                        key_value.find_fixed_kind()?;
                    }
                    array_element.element_value.find_fixed_kind()?;
                }
                Some(FixedKind::OtherValue)
            }
            ScriptExpression::ChooseValue {
                condition_value,
                chosen_value,
                other_value,
                ..
            } => {
                let condition_kind = condition_value.find_fixed_kind()?;
                let chosen_kind = match chosen_value {
                    Some(chosen_value) => chosen_value.find_fixed_kind()?,
                    None => condition_kind,
                };
                let other_kind = other_value.find_fixed_kind()?;
                Some(if chosen_kind == other_kind {
                    chosen_kind
                } else {
                    FixedKind::OtherValue
                })
            }
            _ => None,
        }
    }

    /// Makes the expression the value of a `const` or a parameter: values,
    /// constants, closures with nothing from outside, and operations on
    /// them; PHP's message when it takes no such value. Each operation is then on
    /// `line_number`, as PHP works them out where the `const` is, and
    /// keeps its sides as they are written.
    pub fn settle_constant_form(&mut self, line_number: u32) -> Result<(), &'static str> {
        if let ScriptExpression::ArithmeticValue {
            line_number: value_line,
            ..
        }
        | ScriptExpression::JoinValues {
            line_number: value_line,
            ..
        }
        | ScriptExpression::CompareValues {
            line_number: value_line,
            ..
        }
        | ScriptExpression::ReadOffset {
            line_number: value_line,
            ..
        }
        | ScriptExpression::CastValue {
            line_number: value_line,
            ..
        }
        | ScriptExpression::ChooseValue {
            line_number: value_line,
            ..
        }
        | ScriptExpression::FunctionValue {
            line_number: value_line,
            ..
        } = self
        {
            *value_line = line_number;
        }
        if let ScriptExpression::ArithmeticValue { keeps_sides, .. } = self {
            *keeps_sides = true;
        }
        match self {
            ScriptExpression::ConstantValue(_)
            | ScriptExpression::PlacePath { .. }
            | ScriptExpression::ReadConstant { .. } => Ok(()),
            ScriptExpression::FunctionValue { name_value, .. } => match **name_value {
                ScriptExpression::ConstantValue(ScriptConstant::TextBytes(_)) => Ok(()),
                _ => Err("Cannot use dynamic function name in constant expression"),
            },
            ScriptExpression::CreateClosure(closure_creation) => {
                closure_creation.line_number = line_number;
                let ClosureCreation {
                    is_arrow,
                    is_static,
                    ref value_items,
                    ..
                } = **closure_creation;
                let takes_values = value_items
                    .iter()
                    .any(|captured_value| matches!(captured_value, CapturedValue::GivenValue(_)));
                if is_arrow {
                    Err(INVALID_OPERATIONS)
                } else if !is_static {
                    Err("Closures in constant expressions must be static")
                } else if takes_values {
                    Err("Cannot use(...) variables in constant expression")
                } else {
                    Ok(())
                }
            }
            ScriptExpression::ArithmeticValue {
                left_value,
                right_value,
                ..
            }
            | ScriptExpression::JoinValues {
                left_value,
                right_value,
                ..
            }
            | ScriptExpression::CompareValues {
                left_value,
                right_value,
                ..
            }
            | ScriptExpression::LogicValue {
                left_value,
                right_value,
                ..
            }
            | ScriptExpression::FallbackValue {
                checked_value: left_value,
                other_value: right_value,
            }
            | ScriptExpression::ReadOffset {
                container_value: left_value,
                key_value: right_value,
                ..
            } => {
                left_value.settle_constant_form(line_number)?;
                right_value.settle_constant_form(line_number)
            }
            // PHP refuses `(array)` there only for what isn't written out.
            ScriptExpression::NotValue(inner_value)
            | ScriptExpression::CastValue { inner_value, .. } => {
                inner_value.settle_constant_form(line_number)
            }
            ScriptExpression::ArrayLiteral {
                element_items,
                line_number: value_line,
            } => {
                *value_line = line_number;
                for array_element in element_items {
                    array_element.line_number = line_number;
                    if let Some(key_value) = &mut array_element.key_value {
                        key_value.settle_constant_form(line_number)?;
                    }
                    array_element
                        .element_value
                        .settle_constant_form(line_number)?;
                }
                Ok(())
            }
            ScriptExpression::ChooseValue {
                condition_value,
                chosen_value,
                other_value,
                ..
            } => {
                condition_value.settle_constant_form(line_number)?;
                if let Some(chosen_value) = chosen_value {
                    chosen_value.settle_constant_form(line_number)?;
                }
                other_value.settle_constant_form(line_number)
            }
            _ => Err(INVALID_OPERATIONS),
        }
    }
}

/// PHP's message for an expression that can't be a constant's value.
const INVALID_OPERATIONS: &str = "Constant expression contains invalid operations";

/// What is known of a value PHP works out when it compiles a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixedKind {
    WholeNumber,
    TextBytes,
    OtherValue,
}
