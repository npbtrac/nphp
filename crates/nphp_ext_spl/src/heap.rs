//! `SplHeap`, `SplMinHeap`, `SplMaxHeap` and `SplPriorityQueue`, ported
//! from php-src's `ext/spl/spl_heap.c`.
//!
//! The heap is php-src's binary heap, with the same sift-up and sift-down
//! loops, so a user `compare()` is called with the same arguments in the
//! same order. An exception from `compare()` leaves the remaining
//! comparisons at 0, as in PHP, and marks the heap corrupted. While a
//! heap is being changed it is locked: `compare()` can't change it.

use std::cell::RefCell;
use std::rc::Rc;

use nphp_ext_api::{
    ArrayKey, InternalIteratorPayload, IterationCursor, NativeClass, NativeContext,
    NativeContextShortcut, NativeError, NativeHandler, NativeResult, ObjectHandle, ObjectPayload,
    PhpArray, PhpString, PhpValue,
};

use crate::{load_property_table, read_this_object};

/// `SplPriorityQueue::EXTR_DATA`.
const EXTRACT_DATA_FLAG: i64 = 1;
/// `SplPriorityQueue::EXTR_PRIORITY`.
const EXTRACT_PRIORITY_FLAG: i64 = 2;
/// `SplPriorityQueue::EXTR_BOTH`.
const EXTRACT_BOTH_FLAG: i64 = 3;

pub(crate) const HEAP_CLASS_ITEMS: &[NativeClass] = &[
    NativeClass {
        class_name: "SplHeap",
        create_payload: Some(create_max_heap_payload),
    },
    NativeClass {
        class_name: "SplMinHeap",
        create_payload: Some(create_min_heap_payload),
    },
    NativeClass {
        class_name: "SplMaxHeap",
        create_payload: Some(create_max_heap_payload),
    },
    NativeClass {
        class_name: "SplPriorityQueue",
        create_payload: Some(create_priority_queue_payload),
    },
];

pub(crate) const HEAP_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("SplHeap", "extract", run_heap_extract),
    ("SplHeap", "insert", run_heap_insert),
    ("SplHeap", "top", run_heap_top),
    ("SplHeap", "count", run_heap_count),
    ("SplHeap", "isEmpty", run_heap_is_empty),
    ("SplHeap", "rewind", run_heap_rewind),
    ("SplHeap", "current", run_heap_current),
    ("SplHeap", "key", run_heap_key),
    ("SplHeap", "next", run_heap_next),
    ("SplHeap", "valid", run_heap_valid),
    ("SplHeap", "recoverFromCorruption", run_heap_recover),
    ("SplHeap", "isCorrupted", run_heap_is_corrupted),
    ("SplHeap", "__debugInfo", run_heap_debug_info),
    ("SplHeap", "__serialize", run_heap_magic_serialize),
    ("SplHeap", "__unserialize", run_heap_magic_unserialize),
    ("SplMinHeap", "compare", run_min_heap_compare),
    ("SplMaxHeap", "compare", run_max_heap_compare),
    ("SplPriorityQueue", "compare", run_priority_queue_compare),
    ("SplPriorityQueue", "insert", run_priority_queue_insert),
    (
        "SplPriorityQueue",
        "setExtractFlags",
        run_priority_queue_set_flags,
    ),
    (
        "SplPriorityQueue",
        "getExtractFlags",
        run_priority_queue_get_flags,
    ),
    ("SplPriorityQueue", "top", run_heap_top),
    ("SplPriorityQueue", "extract", run_heap_extract),
    ("SplPriorityQueue", "count", run_heap_count),
    ("SplPriorityQueue", "isEmpty", run_heap_is_empty),
    ("SplPriorityQueue", "rewind", run_heap_rewind),
    ("SplPriorityQueue", "current", run_heap_current),
    ("SplPriorityQueue", "key", run_heap_key),
    ("SplPriorityQueue", "next", run_heap_next),
    ("SplPriorityQueue", "valid", run_heap_valid),
    (
        "SplPriorityQueue",
        "recoverFromCorruption",
        run_heap_recover,
    ),
    ("SplPriorityQueue", "isCorrupted", run_heap_is_corrupted),
    ("SplPriorityQueue", "__debugInfo", run_heap_debug_info),
    ("SplPriorityQueue", "__serialize", run_heap_magic_serialize),
    (
        "SplPriorityQueue",
        "__unserialize",
        run_heap_magic_unserialize,
    ),
];

/// Which order the heap keeps without a user `compare()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeapKind {
    /// The smallest value on top.
    MinHeap,
    /// The largest value on top (`SplHeap`'s own order too).
    MaxHeap,
    /// The highest priority on top.
    PriorityQueue,
}

/// One element: a value, and for a priority queue its priority.
#[derive(Clone)]
struct HeapElement {
    element_value: PhpValue,
    element_priority: PhpValue,
}

struct HeapState {
    element_items: Vec<HeapElement>,
    heap_kind: HeapKind,
    /// The priority queue's extract flags (0 for a heap).
    extract_flags: i64,
    is_corrupted: bool,
    /// A change is running (its `compare()` calls can't change the heap).
    is_write_locked: bool,
}

/// The Rust data of a heap or priority queue object.
struct HeapPayload {
    heap_state: RefCell<HeapState>,
}

impl ObjectPayload for HeapPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        let mut heap_state = self.heap_state.borrow_mut();
        let mut owned_items = Vec::new();
        for heap_element in heap_state.element_items.drain(..) {
            owned_items.push(heap_element.element_value);
            owned_items.push(heap_element.element_priority);
        }
        owned_items
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn clone_payload(&self) -> Option<Rc<dyn ObjectPayload>> {
        let heap_state = self.heap_state.borrow();
        Some(Rc::new(HeapPayload {
            heap_state: RefCell::new(HeapState {
                element_items: heap_state.element_items.clone(),
                heap_kind: heap_state.heap_kind,
                extract_flags: heap_state.extract_flags,
                is_corrupted: heap_state.is_corrupted,
                is_write_locked: false,
            }),
        }))
    }

    fn create_iteration_payload(
        &self,
        object_handle: &ObjectHandle,
    ) -> Option<Rc<dyn ObjectPayload>> {
        Some(InternalIteratorPayload::create_payload(Box::new(
            HeapIterationCursor {
                heap_object: object_handle.clone(),
            },
        )))
    }
}

fn make_heap_payload(heap_kind: HeapKind, extract_flags: i64) -> Rc<dyn ObjectPayload> {
    Rc::new(HeapPayload {
        heap_state: RefCell::new(HeapState {
            element_items: Vec::new(),
            heap_kind,
            extract_flags,
            is_corrupted: false,
            is_write_locked: false,
        }),
    })
}

fn create_min_heap_payload() -> Rc<dyn ObjectPayload> {
    make_heap_payload(HeapKind::MinHeap, 0)
}

fn create_max_heap_payload() -> Rc<dyn ObjectPayload> {
    make_heap_payload(HeapKind::MaxHeap, 0)
}

fn create_priority_queue_payload() -> Rc<dyn ObjectPayload> {
    make_heap_payload(HeapKind::PriorityQueue, EXTRACT_DATA_FLAG)
}

fn read_heap_payload(object_handle: &ObjectHandle) -> Result<Rc<dyn ObjectPayload>, NativeError> {
    object_handle
        .get_native_payload()
        .filter(|native_payload| native_payload.as_any().is::<HeapPayload>())
        .ok_or_else(|| {
            NativeError::create_throw(
                "Error",
                format!(
                    "{} object is not initialized",
                    object_handle.get_display_class_name()
                ),
            )
        })
}

/// Runs `heap_action` on an object's heap state.
fn with_heap_state<ResultType>(
    heap_object: &ObjectHandle,
    heap_action: impl FnOnce(&mut HeapState) -> ResultType,
) -> Result<ResultType, NativeError> {
    let native_payload = read_heap_payload(heap_object)?;
    let heap_payload = native_payload
        .as_any()
        .downcast_ref::<HeapPayload>()
        .expect("read_heap_payload keeps only heap payloads");
    let mut heap_state = heap_payload.heap_state.borrow_mut();
    Ok(heap_action(&mut heap_state))
}

fn create_runtime_error(error_message: &str) -> NativeError {
    NativeError::create_throw("RuntimeException", error_message)
}

/// php-src's `spl_heap_consistency_validations()`.
fn check_heap_usable(heap_object: &ObjectHandle, is_write: bool) -> Result<(), NativeError> {
    with_heap_state(heap_object, |heap_state| {
        if heap_state.is_corrupted {
            return Err(create_runtime_error(
                "Heap is corrupted, heap properties are no longer ensured.",
            ));
        }
        if is_write && heap_state.is_write_locked {
            return Err(create_runtime_error(
                "Heap cannot be changed when it is already being modified.",
            ));
        }
        Ok(())
    })?
}

/// Compares two elements for the heap's order, as php-src's heap
/// comparators do: a user `compare()` (any class other than the three
/// built-in ones calls the `compare()` method), else PHP's `<=>` (the
/// min-heap's reversed). After an exception every comparison is 0; the
/// first exception is kept in `pending_error`.
struct HeapComparer<'compare> {
    heap_object: &'compare ObjectHandle,
    heap_kind: HeapKind,
    uses_method: bool,
    pending_error: Option<NativeError>,
}

impl HeapComparer<'_> {
    fn compare_elements(
        &mut self,
        native_context: &mut dyn NativeContext,
        left_element: &HeapElement,
        right_element: &HeapElement,
    ) -> i64 {
        if self.pending_error.is_some() {
            return 0;
        }
        let (left_value, right_value) = if self.heap_kind == HeapKind::PriorityQueue {
            (
                &left_element.element_priority,
                &right_element.element_priority,
            )
        } else {
            (&left_element.element_value, &right_element.element_value)
        };
        if self.uses_method {
            return match native_context.call_method(
                self.heap_object,
                "compare",
                vec![left_value.clone(), right_value.clone()],
            ) {
                Ok(compare_result) => native_context.convert_to_int(&compare_result).signum(),
                Err(native_error) => {
                    self.pending_error = Some(native_error);
                    0
                }
            };
        }
        match self.heap_kind {
            HeapKind::MinHeap => i64::from(native_context.compare_values(right_value, left_value)),
            HeapKind::MaxHeap | HeapKind::PriorityQueue => {
                i64::from(native_context.compare_values(left_value, right_value))
            }
        }
    }
}

/// Runs a change on the heap with the heap locked, so the `compare()`
/// calls it makes can't change it; an exception from `compare()` marks it
/// corrupted. As in php-src, the elements stay in the heap while
/// `compare()` runs.
fn change_heap<ResultType>(
    native_context: &mut dyn NativeContext,
    heap_object: &ObjectHandle,
    heap_change: impl FnOnce(
        &mut dyn NativeContext,
        &mut HeapComparer<'_>,
    ) -> Result<ResultType, NativeError>,
) -> Result<ResultType, NativeError> {
    let heap_kind = with_heap_state(heap_object, |heap_state| {
        heap_state.is_write_locked = true;
        heap_state.heap_kind
    })?;
    let class_name = heap_object.get_display_class_name();
    let mut heap_comparer = HeapComparer {
        heap_object,
        heap_kind,
        uses_method: !matches!(
            class_name.as_str(),
            "SplMinHeap" | "SplMaxHeap" | "SplPriorityQueue"
        ),
        pending_error: None,
    };
    let change_result = heap_change(native_context, &mut heap_comparer);
    let pending_error = heap_comparer.pending_error.take();
    with_heap_state(heap_object, |heap_state| {
        heap_state.is_write_locked = false;
        if pending_error.is_some() {
            heap_state.is_corrupted = true;
        }
    })?;
    match pending_error {
        Some(native_error) => Err(native_error),
        None => change_result,
    }
}

/// The element at an index (a null element past the end).
fn read_element(
    heap_object: &ObjectHandle,
    element_index: usize,
) -> Result<HeapElement, NativeError> {
    with_heap_state(heap_object, |heap_state| {
        heap_state
            .element_items
            .get(element_index)
            .cloned()
            .unwrap_or(HeapElement {
                element_value: PhpValue::Null,
                element_priority: PhpValue::Null,
            })
    })
}

/// php-src's `spl_ptr_heap_insert()`: sifts the new element up. The
/// comparisons only read parents, so the moves are made after them.
fn insert_element(
    native_context: &mut dyn NativeContext,
    heap_comparer: &mut HeapComparer<'_>,
    new_element: HeapElement,
) -> Result<(), NativeError> {
    let heap_object = heap_comparer.heap_object;
    let mut element_index =
        with_heap_state(heap_object, |heap_state| heap_state.element_items.len())?;
    let mut moved_index_items = Vec::new();
    while element_index > 0 {
        let parent_index = (element_index - 1) / 2;
        let parent_element = read_element(heap_object, parent_index)?;
        if heap_comparer.compare_elements(native_context, &parent_element, &new_element) >= 0 {
            break;
        }
        moved_index_items.push(parent_index);
        element_index = parent_index;
    }
    with_heap_state(heap_object, |heap_state| {
        heap_state.element_items.push(new_element.clone());
        let mut hole_index = heap_state.element_items.len() - 1;
        for parent_index in moved_index_items {
            heap_state.element_items[hole_index] = heap_state.element_items[parent_index].clone();
            hole_index = parent_index;
        }
        heap_state.element_items[hole_index] = new_element;
    })
}

/// php-src's `spl_ptr_heap_delete_top()`: takes the top element and sifts
/// the last one down from the top; `None` for an empty heap. The count
/// drops before the comparisons, as in php-src; the comparisons only read
/// children, so the moves are made after them.
fn delete_top_element(
    native_context: &mut dyn NativeContext,
    heap_comparer: &mut HeapComparer<'_>,
) -> Result<Option<HeapElement>, NativeError> {
    let heap_object = heap_comparer.heap_object;
    let Some((top_element, bottom_element, bottom_index)) =
        with_heap_state(heap_object, |heap_state| {
            let bottom_element = heap_state.element_items.pop()?;
            let top_element = heap_state
                .element_items
                .first()
                .cloned()
                .unwrap_or_else(|| bottom_element.clone());
            Some((top_element, bottom_element, heap_state.element_items.len()))
        })?
    else {
        return Ok(None);
    };
    // The old last element: php-src still reads it at its old index.
    let read_child = |child_index: usize| {
        if child_index == bottom_index {
            Ok(bottom_element.clone())
        } else {
            read_element(heap_object, child_index)
        }
    };
    let limit_index = bottom_index / 2;
    let mut parent_index = 0;
    let mut move_items = Vec::new();
    while parent_index < limit_index {
        let mut child_index = parent_index * 2 + 1;
        if child_index != bottom_index {
            let right_element = read_child(child_index + 1)?;
            let left_element = read_child(child_index)?;
            if heap_comparer.compare_elements(native_context, &right_element, &left_element) > 0 {
                child_index += 1;
            }
        }
        let child_element = read_child(child_index)?;
        if heap_comparer.compare_elements(native_context, &bottom_element, &child_element) < 0 {
            move_items.push((parent_index, child_element));
            parent_index = child_index;
        } else {
            break;
        }
    }
    with_heap_state(heap_object, |heap_state| {
        for (target_index, moved_element) in move_items {
            heap_state.element_items[target_index] = moved_element;
        }
        if parent_index != bottom_index {
            heap_state.element_items[parent_index] = bottom_element;
        }
    })?;
    Ok(Some(top_element))
}

/// What an extract or peek gives: the value, or for a priority queue what
/// its extract flags select.
fn make_extract_value(
    heap_kind: HeapKind,
    extract_flags: i64,
    heap_element: HeapElement,
) -> PhpValue {
    if heap_kind != HeapKind::PriorityQueue {
        return heap_element.element_value.resolve_reference();
    }
    if extract_flags & EXTRACT_BOTH_FLAG == EXTRACT_BOTH_FLAG {
        return PhpValue::Array(make_both_array(&heap_element));
    }
    if extract_flags & EXTRACT_PRIORITY_FLAG != 0 {
        return heap_element.element_priority.resolve_reference();
    }
    heap_element.element_value.resolve_reference()
}

/// `['data' => ..., 'priority' => ...]`.
fn make_both_array(heap_element: &HeapElement) -> PhpArray {
    let mut both_array = PhpArray::create_empty();
    both_array.set_value(
        ArrayKey::String(PhpString::from("data")),
        heap_element.element_value.resolve_reference(),
    );
    both_array.set_value(
        ArrayKey::String(PhpString::from("priority")),
        heap_element.element_priority.resolve_reference(),
    );
    both_array
}

/// `insert($value)`.
fn run_heap_insert(native_context: &mut dyn NativeContext) -> NativeResult {
    let heap_object = read_this_object(native_context)?;
    let new_element = HeapElement {
        element_value: native_context.read_argument(0),
        element_priority: PhpValue::Null,
    };
    check_heap_usable(&heap_object, true)?;
    change_heap(
        native_context,
        &heap_object,
        |native_context, heap_comparer| insert_element(native_context, heap_comparer, new_element),
    )?;
    Ok(PhpValue::Bool(true))
}

/// `SplPriorityQueue::insert($value, $priority)`.
fn run_priority_queue_insert(native_context: &mut dyn NativeContext) -> NativeResult {
    let heap_object = read_this_object(native_context)?;
    let new_element = HeapElement {
        element_value: native_context.read_argument(0),
        element_priority: native_context.read_argument(1),
    };
    check_heap_usable(&heap_object, true)?;
    change_heap(
        native_context,
        &heap_object,
        |native_context, heap_comparer| insert_element(native_context, heap_comparer, new_element),
    )?;
    Ok(PhpValue::Bool(true))
}

/// `extract()`: takes the top element.
fn run_heap_extract(native_context: &mut dyn NativeContext) -> NativeResult {
    let heap_object = read_this_object(native_context)?;
    check_heap_usable(&heap_object, true)?;
    let top_element = change_heap(native_context, &heap_object, delete_top_element)?
        .ok_or_else(|| create_runtime_error("Can't extract from an empty heap"))?;
    let (heap_kind, extract_flags) = with_heap_state(&heap_object, |heap_state| {
        (heap_state.heap_kind, heap_state.extract_flags)
    })?;
    Ok(make_extract_value(heap_kind, extract_flags, top_element))
}

/// `top()`: the top element, kept.
fn run_heap_top(native_context: &mut dyn NativeContext) -> NativeResult {
    let heap_object = read_this_object(native_context)?;
    check_heap_usable(&heap_object, false)?;
    with_heap_state(&heap_object, |heap_state| {
        heap_state
            .element_items
            .first()
            .cloned()
            .map(|top_element| {
                make_extract_value(heap_state.heap_kind, heap_state.extract_flags, top_element)
            })
    })?
    .ok_or_else(|| create_runtime_error("Can't peek at an empty heap"))
}

fn read_element_count(native_context: &mut dyn NativeContext) -> Result<usize, NativeError> {
    let heap_object = read_this_object(native_context)?;
    with_heap_state(&heap_object, |heap_state| heap_state.element_items.len())
}

fn run_heap_count(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(read_element_count(native_context)? as i64))
}

fn run_heap_is_empty(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(read_element_count(native_context)? == 0))
}

/// `rewind()`: nothing; iteration always reads the top element.
fn run_heap_rewind(_: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Null)
}

fn run_heap_valid(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(read_element_count(native_context)? != 0))
}

/// `key()`: the count minus one.
fn run_heap_key(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(
        read_element_count(native_context)? as i64 - 1,
    ))
}

/// `current()`: the top element, or null.
fn run_heap_current(native_context: &mut dyn NativeContext) -> NativeResult {
    let heap_object = read_this_object(native_context)?;
    with_heap_state(&heap_object, |heap_state| {
        match heap_state.element_items.first().cloned() {
            Some(top_element) => {
                make_extract_value(heap_state.heap_kind, heap_state.extract_flags, top_element)
            }
            None => PhpValue::Null,
        }
    })
}

/// `next()`: drops the top element.
fn run_heap_next(native_context: &mut dyn NativeContext) -> NativeResult {
    let heap_object = read_this_object(native_context)?;
    check_heap_usable(&heap_object, true)?;
    change_heap(native_context, &heap_object, delete_top_element)?;
    Ok(PhpValue::Null)
}

fn run_heap_recover(native_context: &mut dyn NativeContext) -> NativeResult {
    let heap_object = read_this_object(native_context)?;
    with_heap_state(&heap_object, |heap_state| {
        heap_state.is_corrupted = false;
    })?;
    Ok(PhpValue::Bool(true))
}

fn run_heap_is_corrupted(native_context: &mut dyn NativeContext) -> NativeResult {
    let heap_object = read_this_object(native_context)?;
    Ok(PhpValue::Bool(with_heap_state(
        &heap_object,
        |heap_state| heap_state.is_corrupted,
    )?))
}

/// `SplMinHeap::compare($value1, $value2)`: `$value2 <=> $value1`.
fn run_min_heap_compare(native_context: &mut dyn NativeContext) -> NativeResult {
    let left_value = native_context.read_argument(0);
    let right_value = native_context.read_argument(1);
    Ok(PhpValue::Int(i64::from(
        native_context.compare_values(&right_value, &left_value),
    )))
}

/// `SplMaxHeap::compare($value1, $value2)`: `$value1 <=> $value2`.
fn run_max_heap_compare(native_context: &mut dyn NativeContext) -> NativeResult {
    let left_value = native_context.read_argument(0);
    let right_value = native_context.read_argument(1);
    Ok(PhpValue::Int(i64::from(
        native_context.compare_values(&left_value, &right_value),
    )))
}

/// `SplPriorityQueue::compare($priority1, $priority2)`.
fn run_priority_queue_compare(native_context: &mut dyn NativeContext) -> NativeResult {
    run_max_heap_compare(native_context)
}

/// `setExtractFlags($flags)`: the flags kept.
fn run_priority_queue_set_flags(native_context: &mut dyn NativeContext) -> NativeResult {
    let extract_flags = native_context.read_int_argument(0) & EXTRACT_BOTH_FLAG;
    if extract_flags == 0 {
        return Err(create_runtime_error(
            "Must specify at least one extract flag",
        ));
    }
    let heap_object = read_this_object(native_context)?;
    with_heap_state(&heap_object, |heap_state| {
        heap_state.extract_flags = extract_flags;
    })?;
    Ok(PhpValue::Int(extract_flags))
}

fn run_priority_queue_get_flags(native_context: &mut dyn NativeContext) -> NativeResult {
    let heap_object = read_this_object(native_context)?;
    Ok(PhpValue::Int(with_heap_state(
        &heap_object,
        |heap_state| heap_state.extract_flags,
    )?))
}

/// The class whose private debug properties a heap shows: `SplHeap` or
/// `SplPriorityQueue`.
fn get_scope_class(heap_kind: HeapKind) -> &'static str {
    if heap_kind == HeapKind::PriorityQueue {
        "SplPriorityQueue"
    } else {
        "SplHeap"
    }
}

/// The elements in heap order, as `__debugInfo()` and `__serialize()`
/// list them (a priority queue's as `['data' => ..., 'priority' => ...]`).
fn collect_element_array(heap_state: &HeapState) -> PhpArray {
    let mut element_array = PhpArray::create_empty();
    for heap_element in &heap_state.element_items {
        let shown_value = if heap_state.heap_kind == HeapKind::PriorityQueue {
            PhpValue::Array(make_both_array(heap_element))
        } else {
            heap_element.element_value.clone()
        };
        let _ = element_array.push_value(shown_value);
    }
    element_array
}

/// `__debugInfo()`: the properties, then the private `flags`,
/// `isCorrupted` and `heap`.
fn run_heap_debug_info(native_context: &mut dyn NativeContext) -> NativeResult {
    let heap_object = read_this_object(native_context)?;
    let mut debug_array = heap_object.get_property_table();
    let (scope_class, extract_flags, is_corrupted, element_array) =
        with_heap_state(&heap_object, |heap_state| {
            (
                get_scope_class(heap_state.heap_kind),
                heap_state.extract_flags,
                heap_state.is_corrupted,
                collect_element_array(heap_state),
            )
        })?;
    let make_private_key = |property_name: &str| {
        ArrayKey::String(PhpString::from(
            format!("\0{scope_class}\0{property_name}").as_str(),
        ))
    };
    debug_array.set_value(make_private_key("flags"), PhpValue::Int(extract_flags));
    debug_array.set_value(
        make_private_key("isCorrupted"),
        PhpValue::Bool(is_corrupted),
    );
    debug_array.set_value(make_private_key("heap"), PhpValue::Array(element_array));
    Ok(PhpValue::Array(debug_array))
}

/// `__serialize()`: `[properties, ['flags' => ..., 'heap_elements' => [...]]]`.
fn run_heap_magic_serialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let heap_object = read_this_object(native_context)?;
    check_heap_usable(&heap_object, false)?;
    let (is_write_locked, extract_flags, element_array) =
        with_heap_state(&heap_object, |heap_state| {
            (
                heap_state.is_write_locked,
                heap_state.extract_flags,
                collect_element_array(heap_state),
            )
        })?;
    if is_write_locked {
        return Err(create_runtime_error(
            "Cannot serialize heap while it is being modified.",
        ));
    }
    let mut state_array = PhpArray::create_empty();
    state_array.set_value(
        ArrayKey::String(PhpString::from("flags")),
        PhpValue::Int(extract_flags),
    );
    state_array.set_value(
        ArrayKey::String(PhpString::from("heap_elements")),
        PhpValue::Array(element_array),
    );
    let mut serialized_array = PhpArray::create_empty();
    let _ = serialized_array.push_value(PhpValue::Array(heap_object.get_property_table()));
    let _ = serialized_array.push_value(PhpValue::Array(state_array));
    Ok(PhpValue::Array(serialized_array))
}

/// `__unserialize($data)`: the properties, then each element inserted
/// again (calling `compare()`).
fn run_heap_magic_unserialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let heap_object = read_this_object(native_context)?;
    let heap_kind = with_heap_state(&heap_object, |heap_state| heap_state.heap_kind)?;
    if heap_kind != HeapKind::PriorityQueue {
        check_heap_usable(&heap_object, true)?;
    }
    let invalid_error = || {
        NativeError::create_throw(
            "Exception",
            format!(
                "Invalid serialization data for {} object",
                heap_object.get_display_class_name()
            ),
        )
    };
    let serialized_array = native_context.read_array_argument(0);
    if serialized_array.get_length() != 2 {
        return Err(invalid_error());
    }
    let Some(PhpValue::Array(member_array)) = serialized_array
        .get_value(&ArrayKey::Int(0))
        .map(PhpValue::resolve_reference)
    else {
        return Err(invalid_error());
    };
    load_property_table(&heap_object, &member_array);
    let Some(PhpValue::Array(state_array)) = serialized_array
        .get_value(&ArrayKey::Int(1))
        .map(PhpValue::resolve_reference)
    else {
        return Err(invalid_error());
    };
    let read_state_entry = |entry_name: &str| {
        state_array
            .get_value(&ArrayKey::String(PhpString::from(entry_name)))
            .map(PhpValue::resolve_reference)
    };
    let Some(PhpValue::Int(mut extract_flags)) = read_state_entry("flags") else {
        return Err(invalid_error());
    };
    if heap_kind == HeapKind::PriorityQueue {
        extract_flags &= EXTRACT_BOTH_FLAG;
        if extract_flags == 0 {
            return Err(invalid_error());
        }
    } else if extract_flags != 0 {
        return Err(invalid_error());
    }
    with_heap_state(&heap_object, |heap_state| {
        heap_state.extract_flags = extract_flags;
    })?;
    let Some(PhpValue::Array(element_array)) = read_state_entry("heap_elements") else {
        return Err(invalid_error());
    };
    for (_, entry_value) in element_array.iterate_entry_items() {
        let new_element = if heap_kind == HeapKind::PriorityQueue {
            let PhpValue::Array(entry_array) = entry_value.resolve_reference() else {
                return Err(invalid_error());
            };
            let read_entry_part = |part_name: &str| {
                entry_array
                    .get_value(&ArrayKey::String(PhpString::from(part_name)))
                    .map(PhpValue::resolve_reference)
            };
            let (Some(element_value), Some(element_priority)) =
                (read_entry_part("data"), read_entry_part("priority"))
            else {
                return Err(invalid_error());
            };
            if entry_array.get_length() != 2 {
                return Err(invalid_error());
            }
            HeapElement {
                element_value,
                element_priority,
            }
        } else {
            HeapElement {
                element_value: entry_value.resolve_reference(),
                element_priority: PhpValue::Null,
            }
        };
        change_heap(
            native_context,
            &heap_object,
            |native_context, heap_comparer| {
                insert_element(native_context, heap_comparer, new_element)
            },
        )?;
    }
    check_heap_usable(&heap_object, false)?;
    Ok(PhpValue::Null)
}

/// `foreach` over a heap, as php-src's heap iterator does it: the top
/// element each time, `next()` extracting it; a corrupted heap throws.
struct HeapIterationCursor {
    heap_object: ObjectHandle,
}

impl IterationCursor for HeapIterationCursor {
    fn rewind_cursor(&mut self, _: &mut dyn NativeContext) -> Result<(), NativeError> {
        Ok(())
    }

    fn is_cursor_valid(&mut self, _: &mut dyn NativeContext) -> Result<bool, NativeError> {
        with_heap_state(&self.heap_object, |heap_state| {
            !heap_state.element_items.is_empty()
        })
    }

    fn read_cursor_value(&mut self, _: &mut dyn NativeContext) -> NativeResult {
        check_heap_usable(&self.heap_object, false)?;
        with_heap_state(&self.heap_object, |heap_state| {
            match heap_state.element_items.first().cloned() {
                Some(top_element) => {
                    make_extract_value(heap_state.heap_kind, heap_state.extract_flags, top_element)
                }
                None => PhpValue::Null,
            }
        })
    }

    fn read_cursor_key(&mut self, _: &mut dyn NativeContext) -> NativeResult {
        with_heap_state(&self.heap_object, |heap_state| {
            PhpValue::Int(heap_state.element_items.len() as i64 - 1)
        })
    }

    fn move_cursor_forward(
        &mut self,
        native_context: &mut dyn NativeContext,
    ) -> Result<(), NativeError> {
        check_heap_usable(&self.heap_object, true)?;
        let heap_object = self.heap_object.clone();
        change_heap(native_context, &heap_object, delete_top_element)?;
        Ok(())
    }
}
