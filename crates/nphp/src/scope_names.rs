//! The names of a scope's variables: each has a slot, in the order the
//! code names them. Code that arrives while the script runs (from `eval`
//! or an include with a worked-out path) shares the scope that runs it:
//! its names are that scope's, then those only it has, so that reading it
//! takes no time for the names the scope already has.

use crate::script_program::NameMap;
use alloc::boxed::Box;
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
    /// The highest half of each own name's [`find_text_key`], but for
    /// its lowest bit: set for a name that is no plain one
    /// (`is_plain_name` of the scope's rules).
    own_key_items: Vec<u32>,
    /// Two bits for each own name, from its key: a name with either bit
    /// not set isn't one of them, which takes a few steps to know where
    /// reading every key takes many (a name made by `$$name` is never
    /// one of the names the code has).
    key_filter: [u64; 4],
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
            key_filter: [0; 4],
            slot_map: NameMap::default(),
        }
    }

    /// How many of its names, the first, are those of the scope it shares.
    pub fn count_shared(&self) -> usize {
        self.shared_count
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
        self.find_slot_by_key(name_bytes, find_name_key(name_bytes))
    }

    /// [`ScopeNames::find_slot_by_bytes`], with the name's
    /// [`find_name_key`] worked out already.
    /// Each scope's filter is read where this is called, with no call
    /// for a name it rules out, as a name made by `$$name` always is.
    #[inline(always)]
    pub fn find_slot_by_key(&self, name_bytes: &[u8], name_key: u32) -> Option<u32> {
        let mut scope_names = self;
        loop {
            if !scope_names.is_ruled_out(name_key)
                && let Some(variable_slot) = scope_names.find_own_slot(name_bytes, name_key)
            {
                return Some(variable_slot as u32);
            }
            scope_names = scope_names.shared_names.as_deref()?;
        }
    }

    /// Whether the variable in `variable_slot` has the plain name
    /// `name_parts` make together (`is_plain_name` of the scope's rules).
    #[inline(always)]
    pub fn has_plain_name(&self, variable_slot: usize, name_parts: [&[u8]; 3]) -> bool {
        let mut scope_names = self;
        while variable_slot < scope_names.shared_count {
            let Some(shared_names) = scope_names.shared_names.as_deref() else {
                return false;
            };
            scope_names = shared_names;
        }
        let own_index = variable_slot - scope_names.shared_count;
        match (
            scope_names.own_names.get(own_index),
            scope_names.own_key_items.get(own_index),
        ) {
            (Some(own_name), Some(&own_key)) => {
                own_key & 1 == 0
                    && crate::scope_rules::is_joined_name(own_name.as_bytes(), name_parts)
            }
            _ => false,
        }
    }

    /// Adds a name that has no slot yet; gives its slot.
    pub fn add_name(&mut self, variable_name: &str) -> usize {
        let variable_slot = self.count_names();
        let name_key = find_text_key(variable_name.as_bytes());
        let variable_name: Rc<str> = variable_name.into();
        let special_bit = u32::from(!crate::scope_rules::is_plain_name(variable_name.as_bytes()));
        self.own_key_items
            .push(((name_key >> 32) as u32 & !1) | special_bit);
        for filter_bit in find_filter_bits((name_key >> 32) as u32) {
            self.key_filter[filter_bit >> 6] |= 1 << (filter_bit & 63);
        }
        self.own_names.push(Rc::clone(&variable_name));
        if !self.slot_map.is_empty() {
            self.slot_map.insert(variable_name, variable_slot as u32);
        } else if self.own_names.len() >= MAPPED_NAME_COUNT {
            // `extend`, not `collect`: in the runtime's piece a collected
            // map brings a sort of its own kind of pair with it.
            self.slot_map.extend(
                (self.shared_count as u32..)
                    .zip(&self.own_names)
                    .map(|(own_slot, own_name)| (Rc::clone(own_name), own_slot)),
            );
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

    /// Whether the scope has a name no other scope shares.
    pub fn has_own_names(&self) -> bool {
        !self.own_names.is_empty()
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
        self.find_slot_by_key(name_bytes, find_name_key(name_bytes))
            .map(|variable_slot| variable_slot as usize)
    }

    /// Whether the name whose key is `name_key` is surely none of this
    /// scope's own: a filter bit not set, with no map of names to read.
    #[inline(always)]
    fn is_ruled_out(&self, name_key: u32) -> bool {
        self.slot_map.is_empty()
            && find_filter_bits(name_key)
                .iter()
                .any(|&filter_bit| self.key_filter[filter_bit >> 6] & (1 << (filter_bit & 63)) == 0)
    }

    #[inline(never)]
    fn find_own_slot(&self, name_bytes: &[u8], name_key: u32) -> Option<usize> {
        if !self.slot_map.is_empty() {
            // The map's names are text: one that isn't is in none.
            return self
                .slot_map
                .get(core::str::from_utf8(name_bytes).ok()?)
                .map(|&variable_slot| variable_slot as usize);
        }
        if find_filter_bits(name_key)
            .iter()
            .any(|&filter_bit| self.key_filter[filter_bit >> 6] & (1 << (filter_bit & 63)) == 0)
        {
            return None;
        }
        for (piece_index, key_piece) in self.own_key_items.chunks(8).enumerate() {
            // Every key of the piece, with no stop at one: in few steps.
            if !key_piece.iter().fold(false, |is_found, &own_key| {
                is_found | is_same_key(own_key, name_key)
            }) {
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
                        is_same_key(own_key, name_key)
                            && is_same_bytes(own_name.as_bytes(), name_bytes)
                    })
            {
                return Some(self.shared_count + first_index + own_index);
            }
        }
        None
    }
}

/// Whether a name's key is the one kept for one of a scope's own names,
/// whose lowest bit says another thing.
#[inline(always)]
fn is_same_key(own_key: u32, name_key: u32) -> bool {
    (own_key ^ name_key) & !1 == 0
}

/// Values by name, for the variables a scope makes by name
/// (`$$name = ...`). Few, as most scopes have, are found by their keys in
/// a short list, which takes fewer steps than a map's hash; past
/// [`MAPPED_NAME_COUNT`] they are a map, which holds nothing more.
#[derive(Debug, Clone)]
pub enum NamedItems<Value> {
    FewItems {
        /// The highest half of each name's [`find_text_key`].
        key_items: Vec<u32>,
        name_items: Vec<Box<[u8]>>,
        value_items: Vec<Value>,
    },
    ManyItems {
        value_map: NameMap<Box<[u8]>, OrderedItem<Value>>,
        next_order: u32,
    },
}

/// A value of a map, with its place in the order they were added.
#[derive(Debug, Clone)]
pub struct OrderedItem<Value> {
    item_value: Value,
    item_order: u32,
}

impl<Value> Default for NamedItems<Value> {
    fn default() -> NamedItems<Value> {
        NamedItems::FewItems {
            key_items: Vec::new(),
            name_items: Vec::new(),
            value_items: Vec::new(),
        }
    }
}

impl<Value> NamedItems<Value> {
    pub fn count_items(&self) -> usize {
        match self {
            NamedItems::FewItems { key_items, .. } => key_items.len(),
            NamedItems::ManyItems { value_map, .. } => value_map.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.count_items() == 0
    }

    #[inline]
    pub fn get(&self, name_bytes: &[u8]) -> Option<&Value> {
        self.get_by_key(name_bytes, find_name_key(name_bytes))
    }

    #[inline]
    pub fn get_mut(&mut self, name_bytes: &[u8]) -> Option<&mut Value> {
        self.get_mut_by_key(name_bytes, find_name_key(name_bytes))
    }

    /// [`NamedItems::get`], with the name's [`find_name_key`] worked out
    /// already.
    /// The short list is read where this is called; only a map is read
    /// by a call.
    #[inline(always)]
    pub fn get_by_key(&self, name_bytes: &[u8], name_key: u32) -> Option<&Value> {
        match self {
            NamedItems::FewItems {
                key_items,
                name_items,
                value_items,
            } => find_item_index(key_items, name_items, name_bytes, name_key)
                .map(|item_index| &value_items[item_index]),
            NamedItems::ManyItems { value_map, .. } => find_mapped_value(value_map, name_bytes),
        }
    }

    /// The short list is read where this is called; only a map is read
    /// by a call.
    #[inline(always)]
    pub fn get_mut_by_key(&mut self, name_bytes: &[u8], name_key: u32) -> Option<&mut Value> {
        match self {
            NamedItems::FewItems {
                key_items,
                name_items,
                value_items,
            } => find_item_index(key_items, name_items, name_bytes, name_key)
                .map(|item_index| &mut value_items[item_index]),
            NamedItems::ManyItems { value_map, .. } => find_mapped_value_mut(value_map, name_bytes),
        }
    }

    /// Where a name is in the short list; `None` when it isn't, or the
    /// values are a map, whose values have no index.
    #[inline(always)]
    pub fn find_index_by_key(&self, name_bytes: &[u8], name_key: u32) -> Option<usize> {
        match self {
            NamedItems::FewItems {
                key_items,
                name_items,
                ..
            } => find_item_index(key_items, name_items, name_bytes, name_key),
            NamedItems::ManyItems { .. } => None,
        }
    }

    /// The value at an index of the short list.
    #[inline(always)]
    pub fn get_at(&self, item_index: usize) -> Option<&Value> {
        match self {
            NamedItems::FewItems { value_items, .. } => value_items.get(item_index),
            NamedItems::ManyItems { .. } => None,
        }
    }

    /// [`NamedItems::get_at`], to change.
    #[inline(always)]
    pub fn get_at_mut(&mut self, item_index: usize) -> Option<&mut Value> {
        match self {
            NamedItems::FewItems { value_items, .. } => value_items.get_mut(item_index),
            NamedItems::ManyItems { .. } => None,
        }
    }

    /// Gives `name_bytes` the value; gives the value it had.
    pub fn insert(&mut self, name_bytes: Box<[u8]>, item_value: Value) -> Option<Value> {
        if let Some(old_value) = self.get_mut(&name_bytes) {
            return Some(core::mem::replace(old_value, item_value));
        }
        match self {
            NamedItems::FewItems {
                key_items,
                name_items,
                value_items,
            } if key_items.len() < MAPPED_NAME_COUNT => {
                key_items.push(find_name_key(&name_bytes));
                name_items.push(name_bytes);
                value_items.push(item_value);
            }
            NamedItems::FewItems {
                name_items,
                value_items,
                ..
            } => {
                let mut next_order = 0;
                // `extend`, not `collect`, as in `NameList`.
                let mut value_map: NameMap<Box<[u8]>, OrderedItem<Value>> = NameMap::default();
                value_map.extend(
                    core::mem::take(name_items)
                        .into_iter()
                        .chain(core::iter::once(name_bytes))
                        .zip(
                            core::mem::take(value_items)
                                .into_iter()
                                .chain(core::iter::once(item_value)),
                        )
                        .map(|(name_bytes, item_value)| {
                            next_order += 1;
                            let ordered_item = OrderedItem {
                                item_value,
                                item_order: next_order - 1,
                            };
                            (name_bytes, ordered_item)
                        }),
                );
                *self = NamedItems::ManyItems {
                    value_map,
                    next_order,
                };
            }
            NamedItems::ManyItems {
                value_map,
                next_order,
            } => {
                value_map.insert(
                    name_bytes,
                    OrderedItem {
                        item_value,
                        item_order: *next_order,
                    },
                );
                *next_order = next_order.wrapping_add(1);
            }
        }
        None
    }

    pub fn remove(&mut self, name_bytes: &[u8]) -> Option<Value> {
        match self {
            NamedItems::FewItems {
                key_items,
                name_items,
                value_items,
            } => {
                let item_index =
                    find_item_index(key_items, name_items, name_bytes, find_name_key(name_bytes))?;
                key_items.remove(item_index);
                name_items.remove(item_index);
                Some(value_items.remove(item_index))
            }
            NamedItems::ManyItems { value_map, .. } => value_map
                .remove(name_bytes)
                .map(|ordered_item| ordered_item.item_value),
        }
    }

    /// The names and values, in the order they were added.
    pub fn iter(&self) -> NamedItemsIter<'_, Value> {
        match self {
            NamedItems::FewItems {
                name_items,
                value_items,
                ..
            } => NamedItemsIter::FewItems(name_items.iter().zip(value_items.iter())),
            NamedItems::ManyItems { value_map, .. } => {
                let mut ordered_items: Vec<_> = value_map.iter().collect();
                sort_by_order(&mut ordered_items, |(_, ordered_item)| {
                    ordered_item.item_order as u64
                });
                NamedItemsIter::ManyItems(ordered_items.into_iter())
            }
        }
    }
}

/// Each name with its value and its place in the order.
type OrderedPairs<'items, Value> =
    alloc::vec::IntoIter<(&'items Box<[u8]>, &'items OrderedItem<Value>)>;

/// The names and values of [`NamedItems`].
// The names as the map keeps them, for both ways to give the same type.
#[allow(clippy::borrowed_box)]
pub enum NamedItemsIter<'items, Value> {
    FewItems(
        core::iter::Zip<core::slice::Iter<'items, Box<[u8]>>, core::slice::Iter<'items, Value>>,
    ),
    ManyItems(OrderedPairs<'items, Value>),
}

impl<'items, Value> Iterator for NamedItemsIter<'items, Value> {
    type Item = (&'items Box<[u8]>, &'items Value);

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            NamedItemsIter::FewItems(item_iter) => item_iter.next(),
            NamedItemsIter::ManyItems(item_iter) => item_iter
                .next()
                .map(|(name_bytes, ordered_item)| (name_bytes, &ordered_item.item_value)),
        }
    }
}

impl<'items, Value> IntoIterator for &'items NamedItems<Value> {
    type Item = (&'items Box<[u8]>, &'items Value);
    type IntoIter = NamedItemsIter<'items, Value>;

    fn into_iter(self) -> NamedItemsIter<'items, Value> {
        self.iter()
    }
}

impl<Value> IntoIterator for NamedItems<Value> {
    type Item = (Box<[u8]>, Value);
    type IntoIter = alloc::vec::IntoIter<(Box<[u8]>, Value)>;

    fn into_iter(self) -> Self::IntoIter {
        let item_list: Vec<(Box<[u8]>, Value)> = match self {
            NamedItems::FewItems {
                name_items,
                value_items,
                ..
            } => name_items.into_iter().zip(value_items).collect(),
            NamedItems::ManyItems { value_map, .. } => {
                let mut ordered_items: Vec<_> = value_map.into_iter().collect();
                sort_by_order(&mut ordered_items, |(_, ordered_item)| {
                    ordered_item.item_order as u64
                });
                ordered_items
                    .into_iter()
                    .map(|(name_bytes, ordered_item)| (name_bytes, ordered_item.item_value))
                    .collect()
            }
        };
        item_list.into_iter()
    }
}

/// A map's value, by a call: kept out of the code that reads a short
/// list.
#[inline(never)]
fn find_mapped_value<'map, Value>(
    value_map: &'map NameMap<Box<[u8]>, OrderedItem<Value>>,
    name_bytes: &[u8],
) -> Option<&'map Value> {
    value_map
        .get(name_bytes)
        .map(|ordered_item| &ordered_item.item_value)
}

/// [`find_mapped_value`], to change.
#[inline(never)]
fn find_mapped_value_mut<'map, Value>(
    value_map: &'map mut NameMap<Box<[u8]>, OrderedItem<Value>>,
    name_bytes: &[u8],
) -> Option<&'map mut Value> {
    value_map
        .get_mut(name_bytes)
        .map(|ordered_item| &mut ordered_item.item_value)
}

/// Where `name_bytes` is in a short list of names and their keys: its
/// key compared first, and its
/// bytes only when the key is the same. A plain loop, which stays where
/// it is called.
#[inline(always)]
fn find_item_index(
    key_items: &[u32],
    name_items: &[Box<[u8]>],
    name_bytes: &[u8],
    name_key: u32,
) -> Option<usize> {
    for (item_index, &item_key) in key_items.iter().enumerate() {
        if item_key == name_key
            && let Some(item_name) = name_items.get(item_index)
            && is_same_bytes(item_name, name_bytes)
        {
            return Some(item_index);
        }
    }
    None
}

/// The key a name is found by in [`ScopeNames`] and [`NamedItems`]: the
/// highest half of its [`find_text_key`].
#[inline(always)]
pub fn find_name_key(name_bytes: &[u8]) -> u32 {
    (find_text_key(name_bytes) >> 32) as u32
}

/// Whether two names are the same, with no call for a short one.
#[inline(always)]
pub(crate) fn is_same_bytes(left_bytes: &[u8], right_bytes: &[u8]) -> bool {
    let byte_count = left_bytes.len();
    if byte_count != right_bytes.len() {
        return false;
    }
    let read_number = |text_bytes: &[u8], byte_offset: usize| {
        u64::from_le_bytes(
            text_bytes[byte_offset..byte_offset + 8]
                .try_into()
                .expect("8 bytes"),
        )
    };
    match byte_count {
        // Two pieces of 8 bytes that overlap: all of each.
        8..=16 => {
            read_number(left_bytes, 0) == read_number(right_bytes, 0)
                && read_number(left_bytes, byte_count - 8)
                    == read_number(right_bytes, byte_count - 8)
        }
        0..8 => left_bytes
            .iter()
            .zip(right_bytes)
            .all(|(left_byte, right_byte)| left_byte == right_byte),
        _ => left_bytes == right_bytes,
    }
}

/// The two bits of [`ScopeNames`]'s filter for a name's key.
#[inline(always)]
fn find_filter_bits(name_key: u32) -> [usize; 2] {
    [(name_key & 255) as usize, ((name_key >> 8) & 255) as usize]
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
        if self.count_names() != other_names.count_names() {
            return false;
        }
        // Code read again in the same scope shares that scope's names:
        // only its own are left to compare.
        match (&self.shared_names, &other_names.shared_names) {
            (Some(shared_names), Some(other_shared))
                if Rc::ptr_eq(shared_names, other_shared)
                    && self.shared_count == other_names.shared_count =>
            {
                self.own_names == other_names.own_names
            }
            _ => self.list_names().eq(other_names.list_names()),
        }
    }
}

/// Puts the items in the order `find_order` gives for each, no two the
/// same. It is small, as the pieces of the runtime that have it are in
/// every compiled program with `eval`: the library's sort takes some 4 KiB
/// for each type of item.
pub fn sort_by_order<Item>(item_list: &mut [Item], find_order: impl Fn(&Item) -> u64) {
    sort_places(item_list.len(), &mut |sort_step| match sort_step {
        SortStep::ComparePlaces(first_place, second_place) => {
            find_order(&item_list[first_place]) < find_order(&item_list[second_place])
        }
        SortStep::SwapPlaces(first_place, second_place) => {
            item_list.swap(first_place, second_place);
            true
        }
    });
}

/// What [`sort_places`] asks for: whether the item at the first place
/// comes before the one at the second, or that they change places.
enum SortStep {
    ComparePlaces(usize, usize),
    SwapPlaces(usize, usize),
}

/// [`sort_by_order`], in one copy for every type of item.
#[inline(never)]
fn sort_places(item_count: usize, run_step: &mut dyn FnMut(SortStep) -> bool) {
    // A heap with the last item on top: those of its first half are put in
    // place, then the top goes to the end, time after time.
    let mut sift_start = item_count / 2;
    let mut heap_end = item_count;
    while heap_end > 1 {
        if sift_start > 0 {
            sift_start -= 1;
        } else {
            heap_end -= 1;
            run_step(SortStep::SwapPlaces(0, heap_end));
        }
        let mut item_place = sift_start;
        loop {
            let mut next_place = 2 * item_place + 1;
            if next_place >= heap_end {
                break;
            }
            if next_place + 1 < heap_end
                && run_step(SortStep::ComparePlaces(next_place, next_place + 1))
            {
                next_place += 1;
            }
            if !run_step(SortStep::ComparePlaces(item_place, next_place)) {
                break;
            }
            run_step(SortStep::SwapPlaces(item_place, next_place));
            item_place = next_place;
        }
    }
}

#[cfg(test)]
mod scope_names_tests {
    use super::{ScopeNames, sort_by_order};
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

    /// Names that share a scope are the same when their own are; names
    /// that share another scope with the same names are too.
    #[test]
    fn compares_shared_and_own_names() {
        let create_outer = || {
            let mut outer_names = ScopeNames::default();
            for variable_name in ["first", "second"] {
                outer_names.add_name(variable_name);
            }
            Rc::new(outer_names)
        };
        let create_inner = |outer_names: &Rc<ScopeNames>, own_name_items: &[&str]| {
            let mut inner_names = ScopeNames::share_names(outer_names);
            for own_name in own_name_items {
                inner_names.add_name(own_name);
            }
            inner_names
        };
        let outer_names = create_outer();
        let other_outer = create_outer();
        let inner_names = create_inner(&outer_names, &["third"]);
        assert!(inner_names == create_inner(&outer_names, &["third"]));
        assert!(inner_names == create_inner(&other_outer, &["third"]));
        assert!(inner_names != create_inner(&outer_names, &["fourth"]));
        assert!(inner_names != create_inner(&other_outer, &["fourth"]));
        assert!(inner_names != create_inner(&outer_names, &["third", "fourth"]));
        // The same names, shared or each scope's own.
        let mut whole_names = ScopeNames::default();
        for variable_name in ["first", "second", "third"] {
            whole_names.add_name(variable_name);
        }
        assert!(inner_names == whole_names);
    }

    #[test]
    fn sort_lists_of_each_length() {
        for item_count in 0..70u64 {
            let mut item_list: Vec<(u64, u64)> = (0..item_count)
                .map(|item_index| ((item_index * 37 + 11) % 71, item_index))
                .collect();
            let mut expected_list = item_list.clone();
            expected_list.sort();
            sort_by_order(&mut item_list, |&(item_order, _)| item_order);
            assert_eq!(item_list, expected_list);
        }
    }
}
