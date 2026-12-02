//! `SplDoublyLinkedList`, `SplQueue` and `SplStack`, ported from php-src's
//! `ext/spl/spl_dllist.c`.
//!
//! The list is a deque; the object's own iteration (`rewind()`,
//! `next()`, `current()`, ...) keeps a cursor that follows the element it
//! points at as the list changes, as php-src's element pointer does. An
//! element removed while the cursor is on it leaves the cursor "detached":
//! still valid, with no current value, and the end of the list next.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::{Rc, Weak};

use nphp_ext_api::{
    ArrayKey, InternalIteratorPayload, IterationCursor, NativeClass, NativeContext,
    NativeContextShortcut, NativeError, NativeHandler, NativeResult, ObjectHandle, ObjectPayload,
    PhpArray, PhpString, PhpValue,
};

use crate::{convert_property_table_keys, load_property_table, read_this_object};

/// `SplDoublyLinkedList::IT_MODE_LIFO`: iterate from the last element.
const LIFO_FLAG: i64 = 2;
/// `SplDoublyLinkedList::IT_MODE_DELETE`: iterating removes elements.
const DELETE_FLAG: i64 = 1;
/// The iteration flags `setIteratorMode()` can change.
const MODE_MASK: i64 = 3;
/// php-src's `SPL_DLLIST_IT_FIX`: `SplQueue` and `SplStack` can't change
/// their direction.
const FIXED_FLAG: i64 = 4;

pub(crate) const LIST_CLASS_ITEMS: &[NativeClass] = &[
    NativeClass {
        class_name: "SplDoublyLinkedList",
        create_payload: Some(create_list_payload),
    },
    NativeClass {
        class_name: "SplQueue",
        create_payload: Some(create_queue_payload),
    },
    NativeClass {
        class_name: "SplStack",
        create_payload: Some(create_stack_payload),
    },
];

pub(crate) const LIST_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("SplDoublyLinkedList", "add", run_list_add),
    ("SplDoublyLinkedList", "pop", run_list_pop),
    ("SplDoublyLinkedList", "shift", run_list_shift),
    ("SplDoublyLinkedList", "push", run_list_push),
    ("SplDoublyLinkedList", "unshift", run_list_unshift),
    ("SplDoublyLinkedList", "top", run_list_top),
    ("SplDoublyLinkedList", "bottom", run_list_bottom),
    ("SplDoublyLinkedList", "__debugInfo", run_list_debug_info),
    ("SplDoublyLinkedList", "count", run_list_count),
    ("SplDoublyLinkedList", "isEmpty", run_list_is_empty),
    (
        "SplDoublyLinkedList",
        "setIteratorMode",
        run_list_set_iterator_mode,
    ),
    (
        "SplDoublyLinkedList",
        "getIteratorMode",
        run_list_get_iterator_mode,
    ),
    (
        "SplDoublyLinkedList",
        "offsetExists",
        run_list_offset_exists,
    ),
    ("SplDoublyLinkedList", "offsetGet", run_list_offset_get),
    ("SplDoublyLinkedList", "offsetSet", run_list_offset_set),
    ("SplDoublyLinkedList", "offsetUnset", run_list_offset_unset),
    ("SplDoublyLinkedList", "rewind", run_list_rewind),
    ("SplDoublyLinkedList", "current", run_list_current),
    ("SplDoublyLinkedList", "key", run_list_key),
    ("SplDoublyLinkedList", "prev", run_list_prev),
    ("SplDoublyLinkedList", "next", run_list_next),
    ("SplDoublyLinkedList", "valid", run_list_valid),
    ("SplDoublyLinkedList", "serialize", run_list_serialize),
    (
        "SplDoublyLinkedList",
        "__serialize",
        run_list_magic_serialize,
    ),
    (
        "SplDoublyLinkedList",
        "__unserialize",
        run_list_magic_unserialize,
    ),
    ("SplQueue", "enqueue", run_list_push),
    ("SplQueue", "dequeue", run_list_shift),
];

/// Where a cursor is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CursorPoint {
    /// Past either end, or not started: `valid()` is false.
    Outside,
    /// On the element at this deque index.
    At(usize),
    /// On an element that was removed: valid, with no value.
    Detached,
}

/// A cursor over the list: the object's own (`rewind()`, `next()`, ...)
/// or the one of an iteration (`foreach`).
#[derive(Debug, Clone, Copy)]
struct ListCursor {
    cursor_point: CursorPoint,
    /// What `key()` returns (php-src's `traverse_position`).
    cursor_position: i64,
}

struct ListState {
    element_items: VecDeque<PhpValue>,
    list_flags: i64,
    own_cursor: Rc<RefCell<ListCursor>>,
    /// Every live cursor, the object's own too, moved along as elements
    /// are added and removed (php-src's cursors point at elements).
    cursor_items: Vec<Weak<RefCell<ListCursor>>>,
}

impl ListState {
    fn create_state(element_items: VecDeque<PhpValue>, list_flags: i64) -> Self {
        let own_cursor = Rc::new(RefCell::new(ListCursor {
            cursor_point: CursorPoint::Outside,
            cursor_position: 0,
        }));
        ListState {
            element_items,
            list_flags,
            cursor_items: vec![Rc::downgrade(&own_cursor)],
            own_cursor,
        }
    }

    /// A new cursor, moved along with the list from now on.
    fn register_cursor(&mut self) -> Rc<RefCell<ListCursor>> {
        let new_cursor = Rc::new(RefCell::new(ListCursor {
            cursor_point: CursorPoint::Outside,
            cursor_position: 0,
        }));
        self.cursor_items
            .retain(|cursor_item| cursor_item.strong_count() > 0);
        self.cursor_items.push(Rc::downgrade(&new_cursor));
        new_cursor
    }

    fn collect_live_cursors(&self) -> Vec<Rc<RefCell<ListCursor>>> {
        self.cursor_items.iter().filter_map(Weak::upgrade).collect()
    }

    /// The deque index of offset `list_offset` (from the tail in LIFO
    /// mode, as php-src's `spl_ptr_llist_offset()` counts).
    fn find_offset_index(&self, list_offset: usize) -> usize {
        if self.list_flags & LIFO_FLAG != 0 {
            self.element_items.len() - 1 - list_offset
        } else {
            list_offset
        }
    }

    fn insert_element(&mut self, element_index: usize, element_value: PhpValue) {
        self.element_items.insert(element_index, element_value);
        for live_cursor in self.collect_live_cursors() {
            let mut cursor_guard = live_cursor.borrow_mut();
            if let CursorPoint::At(cursor_index) = cursor_guard.cursor_point
                && cursor_index >= element_index
            {
                cursor_guard.cursor_point = CursorPoint::At(cursor_index + 1);
            }
        }
    }

    /// Removes an element. A cursor on it is detached, except the object's
    /// own cursor gets `own_point` (`offsetUnset()` clears it).
    fn remove_element(&mut self, element_index: usize, own_point: CursorPoint) -> PhpValue {
        let removed_value = self
            .element_items
            .remove(element_index)
            .expect("the index is in range");
        for live_cursor in self.collect_live_cursors() {
            let is_own_cursor = Rc::ptr_eq(&live_cursor, &self.own_cursor);
            let mut cursor_guard = live_cursor.borrow_mut();
            if let CursorPoint::At(cursor_index) = cursor_guard.cursor_point {
                if cursor_index == element_index {
                    cursor_guard.cursor_point = if is_own_cursor {
                        own_point
                    } else {
                        CursorPoint::Detached
                    };
                } else if cursor_index > element_index {
                    cursor_guard.cursor_point = CursorPoint::At(cursor_index - 1);
                }
            }
        }
        removed_value
    }

    fn rewind_cursor(&self, list_cursor: &RefCell<ListCursor>, cursor_flags: i64) {
        let element_count = self.element_items.len();
        let mut cursor_guard = list_cursor.borrow_mut();
        if cursor_flags & LIFO_FLAG != 0 {
            cursor_guard.cursor_position = element_count as i64 - 1;
            cursor_guard.cursor_point = element_count
                .checked_sub(1)
                .map_or(CursorPoint::Outside, CursorPoint::At);
        } else {
            cursor_guard.cursor_position = 0;
            cursor_guard.cursor_point = if element_count > 0 {
                CursorPoint::At(0)
            } else {
                CursorPoint::Outside
            };
        }
    }

    /// php-src's `spl_dllist_it_helper_move_forward()`: `next()` with the
    /// cursor's flags, `prev()` with the direction flipped.
    fn move_cursor(&mut self, list_cursor: &RefCell<ListCursor>, move_flags: i64) {
        let is_backward = move_flags & LIFO_FLAG != 0;
        {
            let mut cursor_guard = list_cursor.borrow_mut();
            let next_point = match cursor_guard.cursor_point {
                CursorPoint::Outside => return,
                CursorPoint::At(cursor_index) if is_backward => cursor_index
                    .checked_sub(1)
                    .map_or(CursorPoint::Outside, CursorPoint::At),
                CursorPoint::At(cursor_index) if cursor_index + 1 < self.element_items.len() => {
                    CursorPoint::At(cursor_index + 1)
                }
                _ => CursorPoint::Outside,
            };
            cursor_guard.cursor_point = next_point;
            if is_backward {
                cursor_guard.cursor_position -= 1;
            } else if move_flags & DELETE_FLAG == 0 {
                cursor_guard.cursor_position += 1;
            }
        }
        if move_flags & DELETE_FLAG != 0 && !self.element_items.is_empty() {
            let removed_index = if is_backward {
                self.element_items.len() - 1
            } else {
                0
            };
            self.remove_element(removed_index, CursorPoint::Detached);
        }
    }

    fn read_cursor_value(&self, list_cursor: &RefCell<ListCursor>) -> PhpValue {
        match list_cursor.borrow().cursor_point {
            CursorPoint::At(cursor_index) => self.element_items[cursor_index].resolve_reference(),
            CursorPoint::Outside | CursorPoint::Detached => PhpValue::Null,
        }
    }
}

/// The cursor of one iteration of a list (`foreach`,
/// `iterator_to_array()`, ...), with the flags the list had when it
/// started, as php-src's `spl_dllist_get_iterator()` makes it.
struct ListIterationCursor {
    list_object: ObjectHandle,
    list_cursor: Rc<RefCell<ListCursor>>,
    cursor_flags: i64,
}

impl ListIterationCursor {
    fn with_list_state<ResultType>(
        &self,
        list_action: impl FnOnce(&mut ListState) -> ResultType,
    ) -> Result<ResultType, NativeError> {
        let native_payload = read_list_payload(&self.list_object)?;
        let list_payload = native_payload
            .as_any()
            .downcast_ref::<ListPayload>()
            .expect("read_list_payload keeps only list payloads");
        let mut list_state = list_payload.list_state.borrow_mut();
        Ok(list_action(&mut list_state))
    }
}

impl IterationCursor for ListIterationCursor {
    fn rewind_cursor(&mut self, _: &mut dyn NativeContext) -> Result<(), NativeError> {
        self.with_list_state(|list_state| {
            list_state.rewind_cursor(&self.list_cursor, self.cursor_flags);
        })
    }

    fn is_cursor_valid(&mut self, _: &mut dyn NativeContext) -> Result<bool, NativeError> {
        Ok(self.list_cursor.borrow().cursor_point != CursorPoint::Outside)
    }

    fn read_cursor_value(&mut self, _: &mut dyn NativeContext) -> NativeResult {
        self.with_list_state(|list_state| list_state.read_cursor_value(&self.list_cursor))
    }

    fn read_cursor_key(&mut self, _: &mut dyn NativeContext) -> NativeResult {
        Ok(PhpValue::Int(self.list_cursor.borrow().cursor_position))
    }

    fn move_cursor_forward(&mut self, _: &mut dyn NativeContext) -> Result<(), NativeError> {
        self.with_list_state(|list_state| {
            list_state.move_cursor(&self.list_cursor, self.cursor_flags);
        })
    }
}

/// The Rust data of a `SplDoublyLinkedList` (or subclass) object.
struct ListPayload {
    list_state: RefCell<ListState>,
}

impl ObjectPayload for ListPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        self.list_state
            .borrow_mut()
            .element_items
            .drain(..)
            .collect()
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn clone_payload(&self) -> Option<Rc<dyn ObjectPayload>> {
        let list_state = self.list_state.borrow();
        let cloned_state =
            ListState::create_state(list_state.element_items.clone(), list_state.list_flags);
        if !cloned_state.element_items.is_empty() {
            cloned_state.own_cursor.borrow_mut().cursor_point = CursorPoint::At(0);
        }
        Some(Rc::new(ListPayload {
            list_state: RefCell::new(cloned_state),
        }))
    }

    fn create_iteration_payload(
        &self,
        object_handle: &ObjectHandle,
    ) -> Option<Rc<dyn ObjectPayload>> {
        let mut list_state = self.list_state.borrow_mut();
        let list_cursor = list_state.register_cursor();
        Some(InternalIteratorPayload::create_payload(Box::new(
            ListIterationCursor {
                list_object: object_handle.clone(),
                list_cursor,
                cursor_flags: list_state.list_flags,
            },
        )))
    }
}

fn make_list_payload(list_flags: i64) -> Rc<dyn ObjectPayload> {
    Rc::new(ListPayload {
        list_state: RefCell::new(ListState::create_state(VecDeque::new(), list_flags)),
    })
}

fn create_list_payload() -> Rc<dyn ObjectPayload> {
    make_list_payload(0)
}

fn create_queue_payload() -> Rc<dyn ObjectPayload> {
    make_list_payload(FIXED_FLAG)
}

fn create_stack_payload() -> Rc<dyn ObjectPayload> {
    make_list_payload(FIXED_FLAG | LIFO_FLAG)
}

/// Runs `list_action` on `$this`'s list.
fn with_this_list<ResultType>(
    native_context: &mut dyn NativeContext,
    list_action: impl FnOnce(&mut ListState) -> ResultType,
) -> Result<ResultType, NativeError> {
    let this_object = read_this_object(native_context)?;
    let native_payload = read_list_payload(&this_object)?;
    let list_payload = native_payload
        .as_any()
        .downcast_ref::<ListPayload>()
        .expect("read_list_payload keeps only list payloads");
    let mut list_state = list_payload.list_state.borrow_mut();
    Ok(list_action(&mut list_state))
}

fn read_list_payload(object_handle: &ObjectHandle) -> Result<Rc<dyn ObjectPayload>, NativeError> {
    object_handle
        .get_native_payload()
        .filter(|native_payload| native_payload.as_any().is::<ListPayload>())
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

fn create_runtime_error(error_message: &str) -> NativeError {
    NativeError::create_throw("RuntimeException", error_message)
}

/// `$index` read as an offset that must be in `0..limit`.
fn read_offset_argument(
    native_context: &mut dyn NativeContext,
    limit_count: usize,
) -> Result<usize, NativeError> {
    let list_offset = native_context.coerce_int_argument(0, "index")?;
    if list_offset < 0 || list_offset as u64 >= limit_count as u64 {
        return Err(native_context.create_argument_error(
            "OutOfRangeException",
            1,
            "index",
            "is out of range",
        ));
    }
    Ok(list_offset as usize)
}

fn read_element_count(native_context: &mut dyn NativeContext) -> Result<usize, NativeError> {
    with_this_list(native_context, |list_state| list_state.element_items.len())
}

/// `push($value)` (and `SplQueue::enqueue()`).
fn run_list_push(native_context: &mut dyn NativeContext) -> NativeResult {
    let element_value = native_context.read_argument(0);
    with_this_list(native_context, |list_state| {
        list_state.element_items.push_back(element_value);
    })?;
    Ok(PhpValue::Null)
}

/// `unshift($value)`.
fn run_list_unshift(native_context: &mut dyn NativeContext) -> NativeResult {
    let element_value = native_context.read_argument(0);
    with_this_list(native_context, |list_state| {
        list_state.insert_element(0, element_value);
    })?;
    Ok(PhpValue::Null)
}

/// `pop()`: the last element.
fn run_list_pop(native_context: &mut dyn NativeContext) -> NativeResult {
    with_this_list(native_context, |list_state| {
        let last_index = list_state.element_items.len().checked_sub(1)?;
        Some(list_state.remove_element(last_index, CursorPoint::Detached))
    })?
    .ok_or_else(|| create_runtime_error("Can't pop from an empty datastructure"))
}

/// `shift()` (and `SplQueue::dequeue()`): the first element.
fn run_list_shift(native_context: &mut dyn NativeContext) -> NativeResult {
    with_this_list(native_context, |list_state| {
        if list_state.element_items.is_empty() {
            return None;
        }
        Some(list_state.remove_element(0, CursorPoint::Detached))
    })?
    .ok_or_else(|| create_runtime_error("Can't shift from an empty datastructure"))
}

/// `top()`: the last element, kept.
fn run_list_top(native_context: &mut dyn NativeContext) -> NativeResult {
    with_this_list(native_context, |list_state| {
        list_state.element_items.back().cloned()
    })?
    .ok_or_else(|| create_runtime_error("Can't peek at an empty datastructure"))
}

/// `bottom()`: the first element, kept.
fn run_list_bottom(native_context: &mut dyn NativeContext) -> NativeResult {
    with_this_list(native_context, |list_state| {
        list_state.element_items.front().cloned()
    })?
    .ok_or_else(|| create_runtime_error("Can't peek at an empty datastructure"))
}

/// `add($index, $value)`: inserts before the element at `$index`, or at
/// the end when `$index` is the count.
fn run_list_add(native_context: &mut dyn NativeContext) -> NativeResult {
    let element_count = read_element_count(native_context)?;
    let list_offset = read_offset_argument(native_context, element_count + 1)?;
    let element_value = native_context.read_argument(1);
    with_this_list(native_context, |list_state| {
        if list_offset == list_state.element_items.len() {
            list_state.element_items.push_back(element_value);
        } else {
            let element_index = list_state.find_offset_index(list_offset);
            list_state.insert_element(element_index, element_value);
        }
    })?;
    Ok(PhpValue::Null)
}

fn run_list_count(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(read_element_count(native_context)? as i64))
}

fn run_list_is_empty(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(read_element_count(native_context)? == 0))
}

/// `setIteratorMode($mode)`: the new flags.
fn run_list_set_iterator_mode(native_context: &mut dyn NativeContext) -> NativeResult {
    let mode_flags = native_context.read_int_argument(0);
    with_this_list(native_context, |list_state| {
        if list_state.list_flags & FIXED_FLAG != 0
            && list_state.list_flags & LIFO_FLAG != mode_flags & LIFO_FLAG
        {
            return Err(create_runtime_error(
                "Iterators' LIFO/FIFO modes for SplStack/SplQueue objects are frozen",
            ));
        }
        list_state.list_flags = (mode_flags & MODE_MASK) | (list_state.list_flags & FIXED_FLAG);
        Ok(PhpValue::Int(list_state.list_flags))
    })?
}

fn run_list_get_iterator_mode(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(with_this_list(
        native_context,
        |list_state| list_state.list_flags,
    )?))
}

fn run_list_offset_exists(native_context: &mut dyn NativeContext) -> NativeResult {
    let list_offset = native_context.coerce_int_argument(0, "index")?;
    let element_count = read_element_count(native_context)?;
    Ok(PhpValue::Bool(
        list_offset >= 0 && (list_offset as u64) < element_count as u64,
    ))
}

fn run_list_offset_get(native_context: &mut dyn NativeContext) -> NativeResult {
    let element_count = read_element_count(native_context)?;
    let list_offset = read_offset_argument(native_context, element_count)?;
    with_this_list(native_context, |list_state| {
        let element_index = list_state.find_offset_index(list_offset);
        list_state.element_items[element_index].resolve_reference()
    })
}

/// `offsetSet($index, $value)`: `$list[] = $value` (a null index)
/// appends.
fn run_list_offset_set(native_context: &mut dyn NativeContext) -> NativeResult {
    let element_value = native_context.read_argument(1);
    if matches!(
        native_context.read_argument(0).resolve_reference(),
        PhpValue::Null
    ) {
        with_this_list(native_context, |list_state| {
            list_state.element_items.push_back(element_value);
        })?;
        return Ok(PhpValue::Null);
    }
    let element_count = read_element_count(native_context)?;
    let list_offset = read_offset_argument(native_context, element_count)?;
    let replaced_value = with_this_list(native_context, |list_state| {
        let element_index = list_state.find_offset_index(list_offset);
        std::mem::replace(&mut list_state.element_items[element_index], element_value)
    })?;
    drop(replaced_value);
    Ok(PhpValue::Null)
}

fn run_list_offset_unset(native_context: &mut dyn NativeContext) -> NativeResult {
    let element_count = read_element_count(native_context)?;
    let list_offset = read_offset_argument(native_context, element_count)?;
    let removed_value = with_this_list(native_context, |list_state| {
        let element_index = list_state.find_offset_index(list_offset);
        list_state.remove_element(element_index, CursorPoint::Outside)
    })?;
    drop(removed_value);
    Ok(PhpValue::Null)
}

fn run_list_rewind(native_context: &mut dyn NativeContext) -> NativeResult {
    with_this_list(native_context, |list_state| {
        list_state.rewind_cursor(&list_state.own_cursor, list_state.list_flags);
    })?;
    Ok(PhpValue::Null)
}

fn run_list_valid(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(with_this_list(
        native_context,
        |list_state| list_state.own_cursor.borrow().cursor_point != CursorPoint::Outside,
    )?))
}

fn run_list_current(native_context: &mut dyn NativeContext) -> NativeResult {
    with_this_list(native_context, |list_state| {
        list_state.read_cursor_value(&list_state.own_cursor)
    })
}

fn run_list_key(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(with_this_list(
        native_context,
        |list_state| list_state.own_cursor.borrow().cursor_position,
    )?))
}

fn run_list_next(native_context: &mut dyn NativeContext) -> NativeResult {
    with_this_list(native_context, |list_state| {
        let own_cursor = list_state.own_cursor.clone();
        list_state.move_cursor(&own_cursor, list_state.list_flags);
    })?;
    Ok(PhpValue::Null)
}

fn run_list_prev(native_context: &mut dyn NativeContext) -> NativeResult {
    with_this_list(native_context, |list_state| {
        let own_cursor = list_state.own_cursor.clone();
        list_state.move_cursor(&own_cursor, list_state.list_flags ^ LIFO_FLAG);
    })?;
    Ok(PhpValue::Null)
}

/// `__debugInfo()`: the properties, then the private `flags` and `dllist`.
fn run_list_debug_info(native_context: &mut dyn NativeContext) -> NativeResult {
    let this_object = read_this_object(native_context)?;
    let mut debug_array = this_object.get_property_table();
    let (list_flags, element_array) = with_this_list(native_context, |list_state| {
        (list_state.list_flags, collect_element_array(list_state))
    })?;
    debug_array.set_value(make_private_key("flags"), PhpValue::Int(list_flags));
    debug_array.set_value(make_private_key("dllist"), PhpValue::Array(element_array));
    Ok(PhpValue::Array(debug_array))
}

/// `serialize()` (the `Serializable` form): `i:<flags>;` then
/// `:<element>` for each element.
fn run_list_serialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let (list_flags, element_items) = with_this_list(native_context, |list_state| {
        (
            list_state.list_flags,
            list_state.element_items.iter().cloned().collect::<Vec<_>>(),
        )
    })?;
    let mut serialized_bytes = format!("i:{list_flags};").into_bytes();
    let serialize_function = PhpValue::from("serialize");
    for element_value in element_items {
        serialized_bytes.push(b':');
        let serialized_value = native_context
            .call_value(&serialize_function, vec![element_value.resolve_reference()])?;
        if let PhpValue::String(serialized_text) = serialized_value {
            serialized_bytes.extend_from_slice(serialized_text.get_byte_slice());
        }
    }
    Ok(PhpValue::String(PhpString::from(
        serialized_bytes.as_slice(),
    )))
}

/// `__serialize()`: `[flags, elements, properties]`.
fn run_list_magic_serialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let this_object = read_this_object(native_context)?;
    let (list_flags, element_array) = with_this_list(native_context, |list_state| {
        (list_state.list_flags, collect_element_array(list_state))
    })?;
    let mut serialized_array = PhpArray::create_empty();
    let _ = serialized_array.push_value(PhpValue::Int(list_flags));
    let _ = serialized_array.push_value(PhpValue::Array(element_array));
    let _ = serialized_array.push_value(PhpValue::Array(convert_property_table_keys(
        &this_object.get_property_table(),
    )));
    Ok(PhpValue::Array(serialized_array))
}

/// `__unserialize($data)`.
fn run_list_magic_unserialize(native_context: &mut dyn NativeContext) -> NativeResult {
    let this_object = read_this_object(native_context)?;
    let serialized_array = native_context.read_array_argument(0);
    let read_entry = |entry_index: i64| {
        serialized_array
            .get_value(&ArrayKey::Int(entry_index))
            .map(PhpValue::resolve_reference)
    };
    let (
        Some(PhpValue::Int(list_flags)),
        Some(PhpValue::Array(element_array)),
        Some(PhpValue::Array(member_array)),
    ) = (read_entry(0), read_entry(1), read_entry(2))
    else {
        return Err(NativeError::create_throw(
            "UnexpectedValueException",
            "Incomplete or ill-typed serialization data",
        ));
    };
    with_this_list(native_context, |list_state| {
        list_state.list_flags = list_flags;
        for (_, element_value) in element_array.iterate_entry_items() {
            list_state
                .element_items
                .push_back(element_value.resolve_reference());
        }
    })?;
    load_property_table(&this_object, &member_array);
    Ok(PhpValue::Null)
}

fn collect_element_array(list_state: &ListState) -> PhpArray {
    let mut element_array = PhpArray::create_empty();
    for element_value in &list_state.element_items {
        let _ = element_array.push_value(element_value.clone());
    }
    element_array
}

/// The mangled key of `SplDoublyLinkedList`'s private debug properties.
fn make_private_key(property_name: &str) -> ArrayKey {
    ArrayKey::String(PhpString::from(
        format!("\0SplDoublyLinkedList\0{property_name}").as_str(),
    ))
}
