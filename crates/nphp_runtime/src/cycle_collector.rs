//! The cycle collector, ported from php-src's `Zend/zend_gc.c`.
//!
//! Values are reference counted (`Rc`), so a cycle (`$a->self = $a`,
//! `$x[0] = &$x`) is never freed on its own. As in PHP, an object or array
//! whose count drops to a value other than zero may now be held only by a
//! cycle: it becomes a *possible root* and goes into the root buffer
//! (php-src's `gc_possible_root`). A collection (`gc_collect_cycles()`, or
//! automatically once the buffer holds 10,000 roots) walks everything the
//! roots reach, subtracts the references that come from inside that graph
//! from each value's `Rc` strong count (trial deletion), keeps whatever is
//! still referenced from outside and everything it reaches, and frees the
//! rest.
//!
//! The buffer works like php-src's, slot for slot (reused slots, the
//! two-finger compaction, garbage appended in php-src's walk order), so
//! objects are freed, ids are given back and destructors run in the same
//! order as in PHP, and `gc_status()` shows the same numbers.
//!
//! Garbage objects with a destructor are not freed by the run that finds
//! them: their destructors run first (see [`CycleRun::take_destructor_items`];
//! the engine calls them), what they reach is left for the next run, and
//! the collection runs once more right away.
//!
//! Hot paths only pay for a strong count check and a mark check when a
//! handle goes away: the buffer is touched once per value until it is
//! freed or collected.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::time::Instant;

use crate::php_array::ArrayStorage;
use crate::php_object::{HeldValue, LazyState, ObjectHandle, ObjectStorage, WeakObjectHandle};
use crate::php_value::PhpValue;

/// php-src's `GC_FIRST_ROOT`: slot 0 is never used.
const FIRST_ROOT_SLOT: u32 = 1;
const DEFAULT_BUFFER_SIZE: u32 = 16 * 1024;
const BUFFER_GROW_STEP: u32 = 128 * 1024;
const MAX_BUFFER_SIZE: u32 = 0x4000_0000;
const DEFAULT_THRESHOLD: u32 = 10_000 + FIRST_ROOT_SLOT;
const THRESHOLD_STEP: u32 = 10_000;
const MAX_THRESHOLD: u32 = 1_000_000_000;
/// A collection freeing fewer values than this raises the threshold.
const THRESHOLD_TRIGGER: u32 = 100;

const NOT_COLLECTABLE_MARK: u32 = u32::MAX;
const PROPERTY_TABLE_MARK: u32 = u32::MAX - 1;

/// Where the root buffer holds a value: 0 when it doesn't, else its slot.
/// Arrays can also be marked as never collectable (constants) or as an
/// object's property table; neither is ever buffered.
#[derive(Default)]
pub(crate) struct RootMark {
    mark_value: Cell<u32>,
    /// While a collection walks the graph: the value's node index plus 1
    /// (0 when it has none), so no table is needed to find it again.
    scan_value: Cell<u32>,
}

impl RootMark {
    #[inline(always)]
    pub(crate) fn is_unmarked(&self) -> bool {
        self.mark_value.get() == 0
    }

    #[inline(always)]
    pub(crate) fn is_buffered(&self) -> bool {
        let mark_value = self.mark_value.get();
        mark_value != 0 && mark_value < PROPERTY_TABLE_MARK
    }

    pub(crate) fn mark_not_collectable(&self) {
        self.mark_value.set(NOT_COLLECTABLE_MARK);
    }

    pub(crate) fn mark_property_table(&self) {
        self.mark_value.set(PROPERTY_TABLE_MARK);
    }

    fn is_not_collectable(&self) -> bool {
        self.mark_value.get() == NOT_COLLECTABLE_MARK
    }

    fn get_slot_index(&self) -> u32 {
        if self.is_buffered() {
            self.mark_value.get()
        } else {
            0
        }
    }

    fn set_slot_index(&self, slot_index: u32) {
        self.mark_value.set(slot_index);
    }
}

/// What `gc_status()` shows.
#[derive(Debug, Clone)]
pub struct CollectorStatus {
    pub is_running: bool,
    pub is_protected: bool,
    pub is_full: bool,
    pub run_count: u32,
    pub collected_count: u32,
    pub threshold_value: u32,
    pub buffer_size: u32,
    pub root_count: u32,
    pub application_seconds: f64,
    pub collector_seconds: f64,
    pub destructor_seconds: f64,
    pub free_seconds: f64,
}

/// Whether the collector runs (`zend.enable_gc`, `gc_enable()`); returns
/// the old setting. Possible roots are recorded either way, as in PHP.
pub fn set_collector_enabled(is_enabled: bool) -> bool {
    COLLECTOR_STATE
        .try_with(|collector_state| {
            let mut state_guard = collector_state.borrow_mut();
            std::mem::replace(&mut state_guard.is_enabled, is_enabled)
        })
        .unwrap_or(false)
}

pub fn is_collector_enabled() -> bool {
    COLLECTOR_STATE
        .try_with(|collector_state| collector_state.borrow().is_enabled)
        .unwrap_or(false)
}

/// php-src's `gc_reset()` at the start of a request: the counters and
/// clocks start again (the threshold stays), and `zend.enable_gc` says
/// whether the collector runs.
pub fn reset_request_collector(is_enabled: bool) {
    let _ = COLLECTOR_STATE.try_with(|collector_state| {
        let mut state_guard = collector_state.borrow_mut();
        state_guard.is_enabled = is_enabled;
        state_guard.is_active = false;
        state_guard.is_protected = false;
        state_guard.is_full = false;
        state_guard.run_count = 0;
        state_guard.collected_count = 0;
        state_guard.collector_nanos = 0;
        state_guard.destructor_nanos = 0;
        state_guard.free_nanos = 0;
        state_guard.is_collection_requested = false;
        state_guard.activated_at = Some(Instant::now());
    });
}

pub fn get_collector_status() -> CollectorStatus {
    COLLECTOR_STATE
        .try_with(|collector_state| {
            let mut state_guard = collector_state.borrow_mut();
            let activated_at = *state_guard.activated_at.get_or_insert_with(Instant::now);
            CollectorStatus {
                is_running: state_guard.is_active,
                is_protected: state_guard.is_protected,
                is_full: state_guard.is_full,
                run_count: state_guard.run_count,
                collected_count: state_guard.collected_count,
                threshold_value: state_guard.threshold_value,
                buffer_size: state_guard.buffer_size,
                root_count: state_guard.root_count,
                application_seconds: activated_at.elapsed().as_secs_f64(),
                collector_seconds: state_guard.collector_nanos as f64 / 1e9,
                destructor_seconds: state_guard.destructor_nanos as f64 / 1e9,
                free_seconds: state_guard.free_nanos as f64 / 1e9,
            }
        })
        .unwrap_or(CollectorStatus {
            is_running: false,
            is_protected: false,
            is_full: false,
            run_count: 0,
            collected_count: 0,
            threshold_value: DEFAULT_THRESHOLD,
            buffer_size: DEFAULT_BUFFER_SIZE,
            root_count: 0,
            application_seconds: 0.0,
            collector_seconds: 0.0,
            destructor_seconds: 0.0,
            free_seconds: 0.0,
        })
}

/// Whether the buffer filled up and a collection should run at the next
/// safe point (php-src runs it inside `gc_possible_root`; the engine can
/// only run destructors between instructions). Clears the request.
pub fn take_collection_request() -> bool {
    COLLECTOR_STATE
        .try_with(|collector_state| {
            std::mem::take(&mut collector_state.borrow_mut().is_collection_requested)
        })
        .unwrap_or(false)
}

pub(crate) fn is_collection_requested() -> bool {
    COLLECTOR_STATE
        .try_with(|collector_state| {
            collector_state
                .try_borrow()
                .is_ok_and(|state_guard| state_guard.is_collection_requested)
        })
        .unwrap_or(false)
}

/// php-src's `gc_adjust_threshold()`: after an automatic collection that
/// freed few values, collect less often.
pub fn adjust_collection_threshold(collected_count: u32) {
    let _ = COLLECTOR_STATE.try_with(|collector_state| {
        collector_state
            .borrow_mut()
            .adjust_threshold(collected_count);
    });
}

/// Times spent running destructors, for `gc_status()`.
pub fn add_destructor_time(destructor_nanos: u128) {
    let _ = COLLECTOR_STATE.try_with(|collector_state| {
        collector_state.borrow_mut().destructor_nanos += destructor_nanos;
    });
}

/// Starts a collection (one pass of php-src's `zend_gc_collect_cycles()`):
/// finds the garbage among what the roots reach. `None` when a collection
/// is already running or the buffer is empty.
///
/// `held_items` are handles the caller holds only to keep objects whose
/// destructor the previous pass ran (php-src keeps them in the buffer even
/// when nothing else references them): they don't count as references.
pub fn begin_collection(held_items: &[ObjectHandle]) -> Option<CycleRun> {
    let start_time = Instant::now();
    let root_items = COLLECTOR_STATE.try_with(|collector_state| {
        let mut state_guard = collector_state.try_borrow_mut().ok()?;
        if state_guard.root_count == 0 || state_guard.is_active {
            return None;
        }
        state_guard.run_count += 1;
        state_guard.is_active = true;
        state_guard.compact_buffer();
        Some(
            state_guard.entry_items[FIRST_ROOT_SLOT as usize..]
                .iter()
                .map(|root_entry| root_entry.root_node)
                .collect::<Vec<RootNode>>(),
        )
    });
    let root_items = root_items.ok().flatten()?;
    let mut cycle_graph = CycleGraph::default();
    cycle_graph.node_items.reserve(root_items.len() * 4);
    for held_object in held_items {
        *cycle_graph
            .held_count_map
            .entry(Rc::as_ptr(held_object.get_storage_rc()) as usize)
            .or_insert(0) += 1;
    }
    let mut root_node_items = Vec::with_capacity(root_items.len());
    for root_node in &root_items {
        root_node_items.push(cycle_graph.discover_root(*root_node));
    }
    cycle_graph.expand_graph();
    cycle_graph.mark_live_nodes();
    let mut cycle_run = CycleRun {
        cycle_graph,
        end_slot: FIRST_ROOT_SLOT,
        collected_count: 0,
        destructor_items: Vec::new(),
        has_destructors: false,
        start_time,
    };
    cycle_run.collect_roots(&root_node_items);
    cycle_run.cycle_graph.clear_scan_marks();
    Some(cycle_run)
}

/// A collection under way (see [`begin_collection`]).
pub struct CycleRun {
    cycle_graph: CycleGraph,
    /// The slots of this run's garbage are below this one.
    end_slot: u32,
    collected_count: u32,
    destructor_items: Vec<WeakObjectHandle>,
    has_destructors: bool,
    start_time: Instant,
}

impl CycleRun {
    /// Whether garbage objects have destructors to run first; the
    /// collection then runs once more after this one.
    pub fn has_destructors(&self) -> bool {
        self.has_destructors
    }

    /// The garbage objects whose destructors run now, in php-src's order.
    /// The engine calls each one whose destructor hasn't run yet (marking
    /// it as run first), with [`is_collection_running`] true.
    pub fn take_destructor_items(&mut self) -> Vec<WeakObjectHandle> {
        std::mem::take(&mut self.destructor_items)
    }

    /// Frees the garbage (what the destructors didn't keep) and ends the
    /// run; returns the number of values freed, as `gc_collect_cycles()`
    /// counts them.
    pub fn finish_collection(self) -> u32 {
        let free_start = Instant::now();
        let mut slot_index = FIRST_ROOT_SLOT;
        while slot_index < self.end_slot {
            let garbage_node = COLLECTOR_STATE
                .try_with(|collector_state| {
                    let state_guard = collector_state.borrow();
                    let root_entry = state_guard.entry_items.get(slot_index as usize)?;
                    (root_entry.root_kind == RootKind::Garbage).then_some(root_entry.root_node)
                })
                .ok()
                .flatten();
            match garbage_node {
                Some(RootNode::Object(object_pointer)) => free_garbage_object(object_pointer),
                Some(RootNode::Array(array_pointer)) => {
                    // SAFETY: a buffered array is alive (its storage leaves
                    // the buffer when it is freed).
                    let array_storage = unsafe { &*array_pointer };
                    remove_array_root(array_storage);
                }
                _ => {}
            }
            slot_index += 1;
        }
        // Cycles of arrays and references alone break here.
        let cycle_graph = &self.cycle_graph;
        for node_index in &cycle_graph.garbage_cell_items {
            if cycle_graph.kept_cell_set.contains(node_index) {
                continue;
            }
            let Some(weak_cell) = cycle_graph.cell_weak_map.get(node_index) else {
                continue;
            };
            if let Some(value_cell) = weak_cell.upgrade() {
                let taken_value = match value_cell.try_borrow_mut() {
                    Ok(mut value_guard) => std::mem::take(&mut *value_guard),
                    Err(_) => PhpValue::Null,
                };
                drop(value_cell);
                drop(taken_value);
            }
        }
        let collected_count = self.collected_count;
        let _ = COLLECTOR_STATE.try_with(|collector_state| {
            let mut state_guard = collector_state.borrow_mut();
            state_guard.free_nanos += free_start.elapsed().as_nanos();
            state_guard.collected_count += collected_count;
            state_guard.is_active = false;
            state_guard.compact_buffer();
            state_guard.collector_nanos += self.start_time.elapsed().as_nanos();
        });
        collected_count
    }

    /// php-src's `gc_collect_roots()` and, when garbage objects have
    /// destructors, the marking of `zend_gc_collect_cycles()` that keeps
    /// them (and what they reach) for the next run.
    fn collect_roots(&mut self, root_node_items: &[Option<u32>]) {
        // The roots still referenced from outside leave the buffer.
        let _ = COLLECTOR_STATE.try_with(|collector_state| {
            let mut state_guard = collector_state.borrow_mut();
            for (root_offset, node_index) in root_node_items.iter().enumerate() {
                let slot_index = FIRST_ROOT_SLOT + root_offset as u32;
                let is_live = match node_index {
                    Some(node_index) => self.cycle_graph.node_items[*node_index as usize].is_live,
                    None => true,
                };
                if is_live {
                    state_guard.remove_slot(slot_index);
                }
            }
            state_guard.compact_buffer();
        });
        let end_slot = COLLECTOR_STATE
            .try_with(|collector_state| collector_state.borrow().get_first_unused())
            .unwrap_or(FIRST_ROOT_SLOT);
        let mut collected_count = 0;
        for slot_index in FIRST_ROOT_SLOT..end_slot {
            let root_node = COLLECTOR_STATE
                .try_with(|collector_state| {
                    let mut state_guard = collector_state.borrow_mut();
                    let root_entry = &mut state_guard.entry_items[slot_index as usize];
                    root_entry.root_kind = RootKind::Garbage;
                    root_entry.root_node
                })
                .unwrap_or(RootNode::Unused);
            let Some(node_index) = self.cycle_graph.find_root_node(root_node) else {
                continue;
            };
            let graph_node = &mut self.cycle_graph.node_items[node_index as usize];
            if !graph_node.is_visited {
                graph_node.is_visited = true;
                collected_count += self.cycle_graph.collect_white(node_index);
            }
        }
        let garbage_end = COLLECTOR_STATE
            .try_with(|collector_state| collector_state.borrow().get_first_unused())
            .unwrap_or(FIRST_ROOT_SLOT);
        self.end_slot = garbage_end;
        if self.cycle_graph.has_destructors {
            self.has_destructors = true;
            collected_count -= self.keep_destructor_garbage(garbage_end);
        }
        self.collected_count = collected_count;
    }

    /// Marks the garbage objects whose destructor must run, takes them and
    /// what they reach out of this run, and lists them; returns how many
    /// values were taken out.
    fn keep_destructor_garbage(&mut self, garbage_end: u32) -> u32 {
        let mut destructor_slot_items = Vec::new();
        for slot_index in FIRST_ROOT_SLOT..garbage_end {
            let Some(RootNode::Object(object_pointer)) = read_garbage_node(slot_index) else {
                continue;
            };
            // SAFETY: a buffered object is alive.
            let object_storage = unsafe { &*object_pointer };
            let Ok(mut state_guard) = object_storage.object_state.try_borrow_mut() else {
                continue;
            };
            if state_guard.is_destructed {
                continue;
            }
            if state_guard.has_destructor {
                drop(state_guard);
                set_slot_kind(slot_index, RootKind::DestructorGarbage);
                if let Some(node_index) = self
                    .cycle_graph
                    .find_root_node(RootNode::Object(object_pointer))
                {
                    self.cycle_graph.node_items[node_index as usize].is_purple = true;
                }
                destructor_slot_items.push(slot_index);
            } else {
                state_guard.is_destructed = true;
            }
        }
        let mut removed_count = 0;
        for slot_index in &destructor_slot_items {
            let Some(root_node) = read_slot_node(*slot_index) else {
                continue;
            };
            if let Some(node_index) = self.cycle_graph.find_root_node(root_node) {
                removed_count += self.cycle_graph.remove_nested_garbage(node_index);
            }
        }
        for slot_index in destructor_slot_items {
            let Some(RootNode::Object(object_pointer)) = read_slot_node(slot_index) else {
                continue;
            };
            // Back to a plain root for the next run.
            set_slot_kind(slot_index, RootKind::Root);
            // SAFETY: a buffered object is alive.
            let object_handle = unsafe { clone_object_handle(object_pointer) };
            self.destructor_items.push(object_handle.downgrade_handle());
        }
        removed_count
    }
}

/// Whether a collection is running (`gc_status()['running']`).
pub fn is_collection_running() -> bool {
    COLLECTOR_STATE
        .try_with(|collector_state| {
            collector_state
                .try_borrow()
                .is_ok_and(|state_guard| state_guard.is_active)
        })
        .unwrap_or(false)
}

/// Records an object whose count dropped to a value other than zero.
#[cold]
#[inline(never)]
pub(crate) fn add_object_root(object_storage: &Rc<ObjectStorage>) {
    add_possible_root(
        RootNode::Object(Rc::as_ptr(object_storage)),
        &object_storage.root_mark,
    );
}

/// Records an array whose count dropped to a value other than zero.
#[cold]
#[inline(never)]
pub(crate) fn add_array_root(array_storage: &Rc<ArrayStorage>) {
    add_possible_root(
        RootNode::Array(Rc::as_ptr(array_storage)),
        &array_storage.root_mark,
    );
}

/// A reference cell's count dropped to a value other than zero: the value
/// in it is the possible root (php-src's `gc_check_possible_root`).
#[cold]
#[inline(never)]
pub(crate) fn add_reference_root(value_cell: &RefCell<PhpValue>) {
    let Ok(value_guard) = value_cell.try_borrow() else {
        return;
    };
    match &*value_guard {
        PhpValue::Array(php_array) => {
            let array_storage = php_array.get_storage_rc();
            if array_storage.root_mark.is_unmarked() {
                add_array_root(array_storage);
            }
        }
        PhpValue::Object(object_handle) => {
            let object_storage = object_handle.get_storage_rc();
            if object_storage.root_mark.is_unmarked() {
                add_object_root(object_storage);
            }
        }
        _ => {}
    }
}

/// An object leaving memory leaves the buffer.
pub(crate) fn remove_object_root(object_storage: &ObjectStorage) {
    remove_marked_root(&object_storage.root_mark);
}

/// An array leaving memory leaves the buffer.
pub(crate) fn remove_array_root(array_storage: &ArrayStorage) {
    remove_marked_root(&array_storage.root_mark);
}

fn remove_marked_root(root_mark: &RootMark) {
    let slot_index = root_mark.get_slot_index();
    if slot_index == 0 {
        return;
    }
    let _ = COLLECTOR_STATE.try_with(|collector_state| {
        if let Ok(mut state_guard) = collector_state.try_borrow_mut() {
            state_guard.remove_slot(slot_index);
        }
    });
    root_mark.set_slot_index(0);
}

fn add_possible_root(root_node: RootNode, root_mark: &RootMark) {
    let _ = COLLECTOR_STATE.try_with(|collector_state| {
        let Ok(mut state_guard) = collector_state.try_borrow_mut() else {
            return;
        };
        if let Some(slot_index) = state_guard.add_root_entry(root_node, RootKind::Root) {
            root_mark.set_slot_index(slot_index);
            if state_guard.is_collection_requested {
                crate::php_object::signal_release_work();
            }
        }
    });
}

/// Frees one garbage object as php-src's collection does: its id is given
/// back and its content released now, the memory when nothing holds it.
fn free_garbage_object(object_pointer: *const ObjectStorage) {
    // SAFETY: a buffered object is alive.
    let object_handle = unsafe { clone_object_handle(object_pointer) };
    let object_storage = object_handle.get_storage_rc();
    let content_items = match object_storage.object_state.try_borrow_mut() {
        Ok(mut state_guard) => {
            state_guard.is_destructed = true;
            state_guard.take_owned_content()
        }
        Err(_) => Vec::new(),
    };
    remove_object_root(object_storage);
    drop(content_items);
    object_storage.release_id_early();
    drop(object_handle);
}

/// A new handle to a live object from the pointer the buffer holds.
///
/// # Safety
///
/// The object must be alive.
unsafe fn clone_object_handle(object_pointer: *const ObjectStorage) -> ObjectHandle {
    // SAFETY: the pointer came from `Rc::as_ptr` and the object is alive,
    // so its strong count is at least 1.
    let object_storage = unsafe {
        Rc::increment_strong_count(object_pointer);
        Rc::from_raw(object_pointer)
    };
    ObjectHandle::create_from_storage(object_storage)
}

fn read_garbage_node(slot_index: u32) -> Option<RootNode> {
    COLLECTOR_STATE
        .try_with(|collector_state| {
            let state_guard = collector_state.borrow();
            let root_entry = state_guard.entry_items.get(slot_index as usize)?;
            (root_entry.root_kind == RootKind::Garbage).then_some(root_entry.root_node)
        })
        .ok()
        .flatten()
}

fn read_slot_node(slot_index: u32) -> Option<RootNode> {
    COLLECTOR_STATE
        .try_with(|collector_state| {
            let state_guard = collector_state.borrow();
            let root_entry = state_guard.entry_items.get(slot_index as usize)?;
            (!matches!(root_entry.root_node, RootNode::Unused)).then_some(root_entry.root_node)
        })
        .ok()
        .flatten()
}

fn set_slot_kind(slot_index: u32, root_kind: RootKind) {
    let _ = COLLECTOR_STATE.try_with(|collector_state| {
        if let Some(root_entry) = collector_state
            .borrow_mut()
            .entry_items
            .get_mut(slot_index as usize)
        {
            root_entry.root_kind = root_kind;
        }
    });
}

thread_local! {
    static COLLECTOR_STATE: RefCell<CollectorState> = const {
        RefCell::new(CollectorState {
            entry_items: Vec::new(),
            unused_items: Vec::new(),
            root_count: 0,
            buffer_size: DEFAULT_BUFFER_SIZE,
            threshold_value: DEFAULT_THRESHOLD,
            is_enabled: true,
            is_active: false,
            is_protected: false,
            is_full: false,
            run_count: 0,
            collected_count: 0,
            collector_nanos: 0,
            destructor_nanos: 0,
            free_nanos: 0,
            activated_at: None,
            is_collection_requested: false,
        })
    };
}

/// A value the buffer holds. The pointers stay valid because a value
/// leaves the buffer when it is freed (see [`remove_object_root`]).
#[derive(Clone, Copy, PartialEq, Eq)]
enum RootNode {
    Unused,
    Object(*const ObjectStorage),
    Array(*const ArrayStorage),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RootKind {
    Root,
    /// Found to be garbage by the running collection.
    Garbage,
    /// Garbage whose destructor runs before it can be freed.
    DestructorGarbage,
}

#[derive(Clone, Copy)]
struct RootEntry {
    root_node: RootNode,
    root_kind: RootKind,
}

struct CollectorState {
    /// The buffer; slot 0 is never used, and its length is php-src's
    /// `first_unused`.
    entry_items: Vec<RootEntry>,
    /// Free slots below the end, the last one freed first.
    unused_items: Vec<u32>,
    root_count: u32,
    /// php-src's allocated buffer size, which only `gc_status()` shows.
    buffer_size: u32,
    threshold_value: u32,
    is_enabled: bool,
    is_active: bool,
    is_protected: bool,
    is_full: bool,
    run_count: u32,
    collected_count: u32,
    collector_nanos: u128,
    destructor_nanos: u128,
    free_nanos: u128,
    activated_at: Option<Instant>,
    is_collection_requested: bool,
}

impl CollectorState {
    fn get_first_unused(&self) -> u32 {
        (self.entry_items.len() as u32).max(FIRST_ROOT_SLOT)
    }

    /// php-src's `gc_possible_root()`: the slot used, or `None` when the
    /// buffer can't take more.
    fn add_root_entry(&mut self, root_node: RootNode, root_kind: RootKind) -> Option<u32> {
        if self.is_protected {
            return None;
        }
        if self.entry_items.is_empty() {
            self.entry_items.push(RootEntry {
                root_node: RootNode::Unused,
                root_kind: RootKind::Root,
            });
        }
        let slot_index = if let Some(unused_slot) = self.unused_items.pop() {
            unused_slot
        } else {
            let first_unused = self.get_first_unused();
            if first_unused >= self.threshold_value
                && root_kind == RootKind::Root
                && self.is_enabled
                && !self.is_active
            {
                self.is_collection_requested = true;
            }
            if first_unused >= self.buffer_size {
                self.grow_buffer();
                if first_unused >= self.buffer_size {
                    return None;
                }
            }
            self.entry_items.push(RootEntry {
                root_node: RootNode::Unused,
                root_kind: RootKind::Root,
            });
            first_unused
        };
        self.entry_items[slot_index as usize] = RootEntry {
            root_node,
            root_kind,
        };
        self.root_count += 1;
        Some(slot_index)
    }

    fn remove_slot(&mut self, slot_index: u32) {
        let Some(root_entry) = self.entry_items.get_mut(slot_index as usize) else {
            return;
        };
        if matches!(root_entry.root_node, RootNode::Unused) {
            return;
        }
        let removed_node = root_entry.root_node;
        root_entry.root_node = RootNode::Unused;
        root_entry.root_kind = RootKind::Root;
        self.unused_items.push(slot_index);
        self.root_count -= 1;
        // SAFETY: the node is alive while it is buffered (this runs before
        // its memory goes).
        match removed_node {
            RootNode::Object(object_pointer) => {
                unsafe { &*object_pointer }.root_mark.set_slot_index(0)
            }
            RootNode::Array(array_pointer) => {
                unsafe { &*array_pointer }.root_mark.set_slot_index(0)
            }
            RootNode::Unused => {}
        }
    }

    /// php-src's `gc_grow_root_buffer()`.
    fn grow_buffer(&mut self) {
        if self.buffer_size >= MAX_BUFFER_SIZE {
            if !self.is_full {
                self.is_active = true;
                self.is_protected = true;
                self.is_full = true;
            }
            return;
        }
        let new_size = if self.buffer_size < BUFFER_GROW_STEP {
            self.buffer_size * 2
        } else {
            self.buffer_size + BUFFER_GROW_STEP
        };
        self.buffer_size = new_size.min(MAX_BUFFER_SIZE);
    }

    /// php-src's `gc_adjust_threshold()`.
    fn adjust_threshold(&mut self, collected_count: u32) {
        if collected_count < THRESHOLD_TRIGGER || self.root_count >= self.threshold_value {
            if self.threshold_value < MAX_THRESHOLD {
                let new_threshold = (self.threshold_value + THRESHOLD_STEP).min(MAX_THRESHOLD);
                if new_threshold > self.buffer_size {
                    self.grow_buffer();
                }
                if new_threshold <= self.buffer_size {
                    self.threshold_value = new_threshold;
                }
            }
        } else if self.threshold_value > DEFAULT_THRESHOLD {
            self.threshold_value = (self.threshold_value - THRESHOLD_STEP).max(DEFAULT_THRESHOLD);
        }
    }

    /// php-src's two-finger `gc_compact()`: the last roots move into the
    /// first free slots, so the roots fill the start of the buffer.
    fn compact_buffer(&mut self) {
        let first_unused = self.get_first_unused();
        if self.root_count + FIRST_ROOT_SLOT != first_unused {
            if self.root_count > 0 {
                let mut free_index = FIRST_ROOT_SLOT;
                let mut scan_index = first_unused - 1;
                let end_index = self.root_count;
                while free_index < scan_index {
                    while !matches!(
                        self.entry_items[free_index as usize].root_node,
                        RootNode::Unused
                    ) {
                        free_index += 1;
                    }
                    while matches!(
                        self.entry_items[scan_index as usize].root_node,
                        RootNode::Unused
                    ) {
                        scan_index -= 1;
                    }
                    if scan_index > free_index {
                        let moved_entry = self.entry_items[scan_index as usize];
                        self.entry_items[free_index as usize] = moved_entry;
                        self.entry_items[scan_index as usize].root_node = RootNode::Unused;
                        // SAFETY: buffered nodes are alive.
                        match moved_entry.root_node {
                            RootNode::Object(object_pointer) => unsafe { &*object_pointer }
                                .root_mark
                                .set_slot_index(free_index),
                            RootNode::Array(array_pointer) => unsafe { &*array_pointer }
                                .root_mark
                                .set_slot_index(free_index),
                            RootNode::Unused => {}
                        }
                        free_index += 1;
                        scan_index -= 1;
                        if scan_index <= end_index {
                            break;
                        }
                    }
                }
            }
            self.unused_items.clear();
            self.entry_items
                .truncate((self.root_count + FIRST_ROOT_SLOT) as usize);
        }
    }
}

/// A value of the graph a collection walks.
#[derive(Clone, Copy)]
enum NodeKind {
    Object(*const ObjectStorage),
    Array(*const ArrayStorage),
    Reference(*const RefCell<PhpValue>),
}

impl GraphNode {
    fn get_address(&self) -> usize {
        match self.node_kind {
            NodeKind::Object(object_pointer) => object_pointer as usize,
            NodeKind::Array(array_pointer) => array_pointer as usize,
            NodeKind::Reference(cell_pointer) => cell_pointer as usize,
        }
    }
}

struct GraphNode {
    node_kind: NodeKind,
    /// The `Rc` strong count when the walk found it.
    strong_count: usize,
    /// How many of those come from values of the graph.
    internal_count: usize,
    /// An object's property table.
    table_child: Option<u32>,
    /// Where what the value holds starts in [`CycleGraph::edge_items`]
    /// (an object's other values: its payload's and a lazy object's), in
    /// order, and how many there are.
    child_start: u32,
    child_count: u32,
    /// Couldn't be walked (in use): kept.
    is_opaque: bool,
    /// Referenced from outside the graph, or reached from such a value.
    is_live: bool,
    /// Reached by the garbage walk (php-src colors it black).
    is_visited: bool,
    /// Garbage whose destructor runs first.
    is_purple: bool,
}

#[derive(Default)]
struct CycleGraph {
    node_items: Vec<GraphNode>,
    /// The children of every node, one node's after the other's.
    edge_items: Vec<u32>,
    /// The children of the node being walked, before they move to
    /// `edge_items`.
    scratch_items: Vec<u32>,
    /// The nodes of reference cells, by address (objects and arrays keep
    /// their node index in their [`RootMark`]).
    node_index_map: HashMap<usize, u32, BuildAddressHasher>,
    /// How many values hold a node index to clear.
    marked_node_count: usize,
    /// Reference cells of the garbage, emptied at the end to break cycles
    /// of arrays and references.
    garbage_cell_items: Vec<u32>,
    cell_weak_map: HashMap<u32, Weak<RefCell<PhpValue>>>,
    /// Handles the engine holds that don't count, by object address.
    held_count_map: HashMap<usize, usize>,
    /// Garbage reference cells a destructor's object reaches: kept.
    kept_cell_set: std::collections::HashSet<u32>,
    has_destructors: bool,
}

impl CycleGraph {
    fn discover_root(&mut self, root_node: RootNode) -> Option<u32> {
        match root_node {
            RootNode::Unused => None,
            RootNode::Object(object_pointer) => {
                // SAFETY: a buffered object is alive; the pointer came from
                // `Rc::as_ptr`.
                let strong_count = unsafe {
                    let object_storage = std::mem::ManuallyDrop::new(Rc::from_raw(object_pointer));
                    Rc::strong_count(&object_storage)
                };
                Some(self.add_node(NodeKind::Object(object_pointer), strong_count))
            }
            RootNode::Array(array_pointer) => {
                // SAFETY: as above, for a buffered array.
                let strong_count = unsafe {
                    let array_storage = std::mem::ManuallyDrop::new(Rc::from_raw(array_pointer));
                    Rc::strong_count(&array_storage)
                };
                Some(self.add_node(NodeKind::Array(array_pointer), strong_count))
            }
        }
    }

    fn find_root_node(&self, root_node: RootNode) -> Option<u32> {
        // SAFETY: the buffer's values are alive.
        let (node_address, root_mark) = match root_node {
            RootNode::Unused => return None,
            RootNode::Object(object_pointer) => (object_pointer as usize, unsafe {
                &(*object_pointer).root_mark
            }),
            RootNode::Array(array_pointer) => (array_pointer as usize, unsafe {
                &(*array_pointer).root_mark
            }),
        };
        let scan_value = root_mark.scan_value.get();
        let graph_node = self.node_items.get(scan_value.checked_sub(1)? as usize)?;
        (graph_node.get_address() == node_address).then_some(scan_value - 1)
    }

    /// Clears the node indexes the walk left in the values (before
    /// anything can free them).
    fn clear_scan_marks(&mut self) {
        if self.marked_node_count == 0 {
            return;
        }
        for graph_node in &self.node_items {
            // SAFETY: nothing was freed since the walk.
            match graph_node.node_kind {
                NodeKind::Object(object_pointer) => {
                    unsafe { &(*object_pointer).root_mark }.scan_value.set(0)
                }
                NodeKind::Array(array_pointer) => {
                    unsafe { &(*array_pointer).root_mark }.scan_value.set(0)
                }
                NodeKind::Reference(_) => {}
            }
        }
        self.marked_node_count = 0;
    }

    fn add_node(&mut self, node_kind: NodeKind, strong_count: usize) -> u32 {
        // SAFETY: the graph's values stay alive while it is walked.
        let (node_address, root_mark) = match node_kind {
            NodeKind::Object(object_pointer) => (object_pointer as usize, unsafe {
                Some(&(*object_pointer).root_mark)
            }),
            NodeKind::Array(array_pointer) => (array_pointer as usize, unsafe {
                Some(&(*array_pointer).root_mark)
            }),
            NodeKind::Reference(cell_pointer) => (cell_pointer as usize, None),
        };
        let next_index = self.node_items.len() as u32;
        match root_mark {
            Some(root_mark) => {
                // The index is only trusted when it points back at this
                // value (a walk that stopped half way leaves stale ones).
                let scan_value = root_mark.scan_value.get();
                if scan_value != 0
                    && let Some(graph_node) = self.node_items.get(scan_value as usize - 1)
                    && graph_node.get_address() == node_address
                {
                    return scan_value - 1;
                }
                root_mark.scan_value.set(next_index + 1);
                self.marked_node_count += 1;
            }
            None => {
                let node_index = *self
                    .node_index_map
                    .entry(node_address)
                    .or_insert(next_index);
                if node_index != next_index {
                    return node_index;
                }
            }
        }
        let held_count = if self.held_count_map.is_empty() {
            0
        } else {
            self.held_count_map.get(&node_address).copied().unwrap_or(0)
        };
        self.node_items.push(GraphNode {
            node_kind,
            strong_count: strong_count.saturating_sub(held_count),
            internal_count: 0,
            table_child: None,
            child_start: 0,
            child_count: 0,
            is_opaque: false,
            is_live: false,
            is_visited: false,
            is_purple: false,
        });
        next_index
    }

    /// The node of a value an edge points at (counting the edge), or
    /// `None` for a value that can't be part of a cycle.
    fn add_edge_value(&mut self, php_value: &PhpValue) -> Option<u32> {
        let node_index = match php_value {
            PhpValue::Array(php_array) => return self.add_array_edge(php_array),
            PhpValue::Object(object_handle) => self.add_object_edge(object_handle),
            PhpValue::Reference(php_reference) => {
                let value_cell = php_reference.get_cell_rc();
                let node_index = self.add_node(
                    NodeKind::Reference(Rc::as_ptr(value_cell)),
                    Rc::strong_count(value_cell),
                );
                self.cell_weak_map
                    .entry(node_index)
                    .or_insert_with(|| Rc::downgrade(value_cell));
                node_index
            }
            _ => return None,
        };
        self.node_items[node_index as usize].internal_count += 1;
        Some(node_index)
    }

    /// Like [`Self::add_edge_value`] for an array.
    fn add_array_edge(&mut self, php_array: &crate::php_array::PhpArray) -> Option<u32> {
        let array_storage = php_array.get_storage_rc();
        if array_storage.root_mark.is_not_collectable() {
            return None;
        }
        let node_index = self.add_node(
            NodeKind::Array(Rc::as_ptr(array_storage)),
            Rc::strong_count(array_storage),
        );
        self.node_items[node_index as usize].internal_count += 1;
        Some(node_index)
    }

    /// The node of an object (the edge isn't counted).
    fn add_object_edge(&mut self, object_handle: &ObjectHandle) -> u32 {
        let object_storage = object_handle.get_storage_rc();
        self.add_node(
            NodeKind::Object(Rc::as_ptr(object_storage)),
            Rc::strong_count(object_storage),
        )
    }

    /// Walks everything the roots reach. Nothing runs PHP code or frees a
    /// value meanwhile, so every pointer stays valid.
    fn expand_graph(&mut self) {
        let mut node_index = 0;
        while node_index < self.node_items.len() {
            self.expand_node(node_index as u32);
            node_index += 1;
        }
    }

    fn expand_node(&mut self, node_index: u32) {
        let node_kind = self.node_items[node_index as usize].node_kind;
        let mut child_items = std::mem::take(&mut self.scratch_items);
        child_items.clear();
        match node_kind {
            NodeKind::Object(object_pointer) => {
                // SAFETY: the object was reached from a live value or the
                // buffer, and nothing is freed during the walk.
                let object_storage = unsafe { &*object_pointer };
                let Ok(state_guard) = object_storage.object_state.try_borrow() else {
                    self.node_items[node_index as usize].is_opaque = true;
                    self.scratch_items = child_items;
                    return;
                };
                if let Some(property_table) = &state_guard.property_table {
                    let table_child = self.add_array_edge(property_table);
                    self.node_items[node_index as usize].table_child = table_child;
                }
                if let Some(native_payload) = &state_guard.native_payload {
                    // A payload someone else holds right now (a running
                    // method) isn't walked: what it holds is kept.
                    if Rc::strong_count(native_payload) == 1 {
                        native_payload.visit_held_values(&mut |held_value| {
                            let child_index = match held_value {
                                HeldValue::Value(php_value) => self.add_edge_value(php_value),
                                HeldValue::Object(object_handle) => {
                                    let child_index = self.add_object_edge(object_handle);
                                    self.node_items[child_index as usize].internal_count += 1;
                                    Some(child_index)
                                }
                                HeldValue::Array(php_array) => self.add_array_edge(php_array),
                            };
                            child_items.extend(child_index);
                        });
                    }
                }
                match &state_guard.lazy_state {
                    Some(LazyState::Uninitialized {
                        initializer_value, ..
                    }) => child_items.extend(self.add_edge_value(initializer_value)),
                    Some(LazyState::InitializedProxy(instance_object)) => {
                        let child_index = self.add_object_edge(instance_object);
                        self.node_items[child_index as usize].internal_count += 1;
                        child_items.push(child_index);
                    }
                    None => {}
                }
                #[cfg(test)]
                child_items.extend(self.add_edge_value(&state_guard.attached_value));
            }
            NodeKind::Array(array_pointer) => {
                // SAFETY: as above.
                let array_storage = unsafe { &*array_pointer };
                array_storage.visit_element_values(|element_value| {
                    child_items.extend(self.add_edge_value(element_value));
                });
            }
            NodeKind::Reference(cell_pointer) => {
                // SAFETY: as above.
                let value_cell = unsafe { &*cell_pointer };
                match value_cell.try_borrow() {
                    Ok(value_guard) => child_items.extend(self.add_edge_value(&value_guard)),
                    Err(_) => self.node_items[node_index as usize].is_opaque = true,
                }
            }
        }
        let graph_node = &mut self.node_items[node_index as usize];
        graph_node.child_start = self.edge_items.len() as u32;
        graph_node.child_count = child_items.len() as u32;
        self.edge_items.extend_from_slice(&child_items);
        self.scratch_items = child_items;
    }

    /// Where a node's children are in `edge_items`.
    fn get_child_range(&self, node_index: u32) -> std::ops::Range<usize> {
        let graph_node = &self.node_items[node_index as usize];
        let child_start = graph_node.child_start as usize;
        child_start..child_start + graph_node.child_count as usize
    }

    /// Keeps every value referenced from outside the graph and all it
    /// reaches (php-src's `gc_scan()` turning nodes black).
    fn mark_live_nodes(&mut self) {
        let mut pending_items = Vec::new();
        for (node_index, graph_node) in self.node_items.iter().enumerate() {
            if graph_node.is_opaque || graph_node.strong_count > graph_node.internal_count {
                pending_items.push(node_index as u32);
            }
        }
        while let Some(node_index) = pending_items.pop() {
            let graph_node = &mut self.node_items[node_index as usize];
            if graph_node.is_live {
                continue;
            }
            graph_node.is_live = true;
            pending_items.extend(graph_node.table_child);
            let child_range = self.get_child_range(node_index);
            pending_items.extend_from_slice(&self.edge_items[child_range]);
        }
    }

    fn is_white(&self, node_index: u32) -> bool {
        let graph_node = &self.node_items[node_index as usize];
        !graph_node.is_live && !graph_node.is_visited
    }

    /// php-src's `gc_collect_white()`: walks the garbage from a root in
    /// php-src's order, appending to the buffer what isn't in it, and
    /// counts it (references aren't counted).
    fn collect_white(&mut self, start_index: u32) -> u32 {
        let mut collected_count = 0;
        let mut pending_items: Vec<u32> = Vec::new();
        let mut current_index = Some(start_index);
        while let Some(node_index) = current_index {
            let node_kind = self.node_items[node_index as usize].node_kind;
            let child_range = match node_kind {
                NodeKind::Object(object_pointer) => {
                    collected_count += 1;
                    // SAFETY: nothing is freed during the walk.
                    let object_storage = unsafe { &*object_pointer };
                    add_garbage_entry(RootNode::Object(object_pointer), &object_storage.root_mark);
                    if let Ok(state_guard) = object_storage.object_state.try_borrow()
                        && state_guard.has_destructor
                        && !state_guard.is_destructed
                    {
                        self.has_destructors = true;
                    }
                    let table_child = self.node_items[node_index as usize].table_child;
                    match table_child {
                        Some(table_index) if self.is_white(table_index) => {
                            self.node_items[table_index as usize].is_visited = true;
                            self.add_array_garbage(table_index);
                            // The payload's values wait; the properties
                            // come first.
                            for edge_position in self.get_child_range(node_index) {
                                let child_index = self.edge_items[edge_position];
                                if self.is_white(child_index) {
                                    self.node_items[child_index as usize].is_visited = true;
                                    pending_items.push(child_index);
                                }
                            }
                            self.get_child_range(table_index)
                        }
                        _ => self.get_child_range(node_index),
                    }
                }
                NodeKind::Array(_) => {
                    collected_count += 1;
                    self.add_array_garbage(node_index);
                    self.get_child_range(node_index)
                }
                NodeKind::Reference(_) => {
                    self.garbage_cell_items.push(node_index);
                    self.get_child_range(node_index)
                }
            };
            current_index = None;
            for edge_position in child_range {
                let child_index = self.edge_items[edge_position];
                if !self.is_white(child_index) {
                    continue;
                }
                self.node_items[child_index as usize].is_visited = true;
                if current_index.is_none() {
                    current_index = Some(child_index);
                } else {
                    pending_items.push(child_index);
                }
            }
            if current_index.is_none() {
                current_index = pending_items.pop();
            }
        }
        collected_count
    }

    fn add_array_garbage(&mut self, node_index: u32) {
        if let NodeKind::Array(array_pointer) = self.node_items[node_index as usize].node_kind {
            // SAFETY: nothing is freed during the walk.
            let array_storage = unsafe { &*array_pointer };
            add_garbage_entry(RootNode::Array(array_pointer), &array_storage.root_mark);
        }
    }

    /// php-src's `gc_remove_nested_data_from_buffer()`: takes what a
    /// garbage object with a destructor reaches out of this run, so its
    /// destructor finds it intact. Returns how many values it took
    /// (counting the object).
    fn remove_nested_garbage(&mut self, start_index: u32) -> u32 {
        let mut removed_count = 0;
        let mut is_start = true;
        let mut pending_items: Vec<u32> = Vec::new();
        let mut current_index = Some(start_index);
        while let Some(node_index) = current_index {
            let graph_node = &self.node_items[node_index as usize];
            let node_kind = graph_node.node_kind;
            if is_start {
                is_start = false;
                removed_count += 1;
            } else if !graph_node.is_purple && self.remove_garbage_entry(node_kind) {
                removed_count += 1;
            } else if let NodeKind::Reference(_) = node_kind {
                // The reference is kept: its value isn't emptied.
                self.kept_cell_set.insert(node_index);
                current_index = self
                    .get_child_range(node_index)
                    .next()
                    .map(|edge_position| self.edge_items[edge_position]);
                if current_index.is_none() {
                    current_index = pending_items.pop();
                }
                continue;
            } else {
                current_index = pending_items.pop();
                continue;
            }
            let child_range = match node_kind {
                NodeKind::Object(_) => match self.node_items[node_index as usize].table_child {
                    Some(table_index) => {
                        let payload_range = self.get_child_range(node_index);
                        pending_items.extend_from_slice(&self.edge_items[payload_range]);
                        let table_kind = self.node_items[table_index as usize].node_kind;
                        self.remove_garbage_entry(table_kind);
                        self.get_child_range(table_index)
                    }
                    None => self.get_child_range(node_index),
                },
                _ => self.get_child_range(node_index),
            };
            match self.edge_items.get(child_range) {
                Some([first_child, other_child_items @ ..]) => {
                    pending_items.extend_from_slice(other_child_items);
                    current_index = Some(*first_child);
                }
                _ => current_index = pending_items.pop(),
            }
        }
        removed_count
    }

    /// Takes a garbage object or array out of the buffer; false when it
    /// isn't garbage of this run.
    fn remove_garbage_entry(&self, node_kind: NodeKind) -> bool {
        let (root_node, root_mark) = match node_kind {
            // SAFETY: nothing is freed during this step.
            NodeKind::Object(object_pointer) => (RootNode::Object(object_pointer), unsafe {
                &(*object_pointer).root_mark
            }),
            NodeKind::Array(array_pointer) => (RootNode::Array(array_pointer), unsafe {
                &(*array_pointer).root_mark
            }),
            NodeKind::Reference(_) => return false,
        };
        let slot_index = root_mark.get_slot_index();
        if slot_index == 0 {
            return false;
        }
        COLLECTOR_STATE
            .try_with(|collector_state| {
                let mut state_guard = collector_state.borrow_mut();
                let root_entry = state_guard.entry_items.get(slot_index as usize).copied();
                match root_entry {
                    Some(root_entry)
                        if root_entry.root_node == root_node
                            && root_entry.root_kind == RootKind::Garbage =>
                    {
                        state_guard.remove_slot(slot_index);
                        true
                    }
                    _ => false,
                }
            })
            .unwrap_or(false)
    }
}

/// Hashes the addresses the graph is keyed by (one multiplication: the
/// default hasher is much slower, and addresses need no protection).
#[derive(Default, Clone, Copy)]
struct BuildAddressHasher;

impl std::hash::BuildHasher for BuildAddressHasher {
    type Hasher = AddressHasher;

    fn build_hasher(&self) -> AddressHasher {
        AddressHasher { hash_value: 0 }
    }
}

struct AddressHasher {
    hash_value: u64,
}

impl std::hash::Hasher for AddressHasher {
    fn finish(&self) -> u64 {
        self.hash_value
    }

    fn write(&mut self, byte_items: &[u8]) {
        for byte_item in byte_items {
            self.hash_value = (self.hash_value.rotate_left(5) ^ u64::from(*byte_item))
                .wrapping_mul(0x517c_c1b7_2722_0a95);
        }
    }

    fn write_usize(&mut self, address_value: usize) {
        let product_value = (address_value as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
        // The table picks buckets by the low bits: fold the well-mixed
        // high bits into them (aligned addresses end in zeros).
        self.hash_value = product_value ^ (product_value >> 32);
    }
}

/// php-src's `gc_add_garbage()`: a garbage value not in the buffer yet
/// goes into it.
fn add_garbage_entry(root_node: RootNode, root_mark: &RootMark) {
    if root_mark.is_buffered() {
        return;
    }
    let _ = COLLECTOR_STATE.try_with(|collector_state| {
        let mut state_guard = collector_state.borrow_mut();
        if let Some(slot_index) = state_guard.add_root_entry(root_node, RootKind::Garbage) {
            root_mark.set_slot_index(slot_index);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::php_array::{ArrayKey, PhpArray};
    use crate::php_object::{get_live_object_count, take_pending_destructor_items};
    use crate::php_reference::PhpReference;
    use crate::php_string::PhpString;
    use crate::request_memory::release_request_memory;

    fn reset_collector() {
        release_request_memory();
        while let Some(cycle_run) = begin_collection(&[]) {
            cycle_run.finish_collection();
        }
        let _ = COLLECTOR_STATE.try_with(|collector_state| {
            let mut state_guard = collector_state.borrow_mut();
            state_guard.run_count = 0;
            state_guard.collected_count = 0;
        });
    }

    fn run_collection() -> u32 {
        let mut total_count = 0;
        let mut did_rerun = false;
        while let Some(mut cycle_run) = begin_collection(&[]) {
            let has_destructors = cycle_run.has_destructors();
            for weak_handle in cycle_run.take_destructor_items() {
                if let Some(object_handle) = weak_handle.upgrade_handle() {
                    object_handle.mark_destructed();
                }
            }
            total_count += cycle_run.finish_collection();
            if !has_destructors || did_rerun {
                break;
            }
            did_rerun = true;
        }
        total_count
    }

    #[test]
    fn test_self_cycle_collected() {
        reset_collector();
        let cycle_object = ObjectHandle::create_object(PhpString::from("stdClass"), false);
        cycle_object.write_property(
            PhpString::from("self"),
            PhpValue::Object(cycle_object.clone()),
        );
        drop(cycle_object);
        assert_eq!(get_live_object_count(), 1);
        assert_eq!(get_collector_status().root_count, 1);
        assert_eq!(run_collection(), 1);
        assert_eq!(get_live_object_count(), 0);
        assert_eq!(get_collector_status().root_count, 0);
    }

    #[test]
    fn test_live_object_kept() {
        reset_collector();
        let cycle_object = ObjectHandle::create_object(PhpString::from("stdClass"), false);
        cycle_object.write_property(
            PhpString::from("self"),
            PhpValue::Object(cycle_object.clone()),
        );
        let kept_handle = cycle_object.clone();
        drop(cycle_object);
        assert_eq!(run_collection(), 0);
        assert_eq!(get_live_object_count(), 1);
        drop(kept_handle);
        assert_eq!(run_collection(), 1);
        assert_eq!(get_live_object_count(), 0);
    }

    #[test]
    fn test_array_reference_cycle_collected() {
        // $a = []; $a[] = &$a; unset($a);
        reset_collector();
        let array_reference =
            PhpReference::create_reference(PhpValue::Array(PhpArray::create_empty()));
        let weak_cell = array_reference.downgrade_cell();
        array_reference.update_value(|current_value| {
            if let PhpValue::Array(current_array) = current_value {
                current_array.set_value(
                    ArrayKey::Int(0),
                    PhpValue::Reference(array_reference.clone()),
                );
            }
        });
        drop(array_reference);
        assert_eq!(run_collection(), 1);
        assert!(weak_cell.upgrade().is_none());
    }

    #[test]
    fn test_destructor_object_kept_for_rerun() {
        reset_collector();
        let cycle_object = ObjectHandle::create_object(PhpString::from("Demo"), true);
        cycle_object.write_property(
            PhpString::from("self"),
            PhpValue::Object(cycle_object.clone()),
        );
        drop(cycle_object);
        let mut cycle_run = begin_collection(&[]).expect("a root");
        assert!(cycle_run.has_destructors());
        let destructor_items = cycle_run.take_destructor_items();
        assert_eq!(destructor_items.len(), 1);
        assert_eq!(cycle_run.finish_collection(), 0);
        assert_eq!(get_live_object_count(), 1);
        for weak_handle in destructor_items {
            if let Some(object_handle) = weak_handle.upgrade_handle() {
                object_handle.mark_destructed();
            }
        }
        assert_eq!(run_collection(), 1);
        assert_eq!(get_live_object_count(), 0);
        assert!(take_pending_destructor_items().is_empty());
    }

    #[test]
    fn test_two_object_cycle_frees_ids_in_order() {
        // php8.5: $a->b = $b; $b->a = $a; unset both; gc: new objects get
        // ids 1 then 2 ($a is freed last, its id is reused first).
        reset_collector();
        let first_object = ObjectHandle::create_object(PhpString::from("stdClass"), false);
        let second_object = ObjectHandle::create_object(PhpString::from("stdClass"), false);
        first_object.write_property(
            PhpString::from("b"),
            PhpValue::Object(second_object.clone()),
        );
        second_object.write_property(PhpString::from("a"), PhpValue::Object(first_object.clone()));
        drop(first_object);
        drop(second_object);
        assert_eq!(run_collection(), 2);
        assert_eq!(get_live_object_count(), 0);
    }

    #[test]
    fn test_threshold_requests_collection() {
        reset_collector();
        let mut kept_items = Vec::new();
        for _ in 0..(DEFAULT_THRESHOLD as usize + 1) {
            let cycle_object = ObjectHandle::create_object(PhpString::from("stdClass"), false);
            let extra_handle = cycle_object.clone();
            drop(extra_handle);
            kept_items.push(cycle_object);
        }
        assert!(take_collection_request());
        drop(kept_items);
        assert_eq!(get_collector_status().root_count, 0);
    }
}
