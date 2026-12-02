//! The iterators that wrap one inner iterator, ported from php-src's
//! `ext/spl/spl_iterators.c` (its "dual iterators", `spl_dual_it_*`):
//! `IteratorIterator`, `FilterIterator`, `CallbackFilterIterator`,
//! `ParentIterator`, `LimitIterator`, `CachingIterator`,
//! `NoRewindIterator`, `AppendIterator`, `InfiniteIterator`, their
//! recursive variants, and `EmptyIterator`. `RegexIterator` keeps its
//! state here too (see `regex_iterator.rs`).
//!
//! As in PHP, `rewind()` and `next()` fetch the inner iterator's current
//! value and key and keep them, so `current()` and `key()` don't call the
//! inner iterator again, and the inner iterator is called through a
//! cursor that calls `current()` once per position.
//!
//! A call to a method the class doesn't have goes to the inner iterator,
//! as php-src's `spl_dual_it_get_method` does.

use std::cell::RefCell;
use std::rc::Rc;

use nphp_ext_api::{
    ArrayKey, DiagnosticLevel, NativeClass, NativeContext, NativeContextShortcut, NativeError,
    NativeHandler, NativeResult, ObjectHandle, ObjectPayload, PhpArray, PhpString, PhpValue,
};

use crate::inner_cursor::InnerCursor;
use crate::read_this_object;

/// `CachingIterator::CALL_TOSTRING`.
pub(crate) const CALL_TOSTRING_FLAG: i64 = 0x1;
/// `CachingIterator::TOSTRING_USE_KEY`.
const TOSTRING_USE_KEY_FLAG: i64 = 0x2;
/// `CachingIterator::TOSTRING_USE_CURRENT`.
const TOSTRING_USE_CURRENT_FLAG: i64 = 0x4;
/// `CachingIterator::TOSTRING_USE_INNER`.
const TOSTRING_USE_INNER_FLAG: i64 = 0x8;
/// `CachingIterator::CATCH_GET_CHILD` (and
/// `RecursiveIteratorIterator::CATCH_GET_CHILD`).
pub(crate) const CATCH_GET_CHILD_FLAG: i64 = 0x10;
/// `CachingIterator::FULL_CACHE`.
const FULL_CACHE_FLAG: i64 = 0x100;
/// The flags a user sets.
const PUBLIC_FLAG_MASK: i64 = 0xFFFF;
/// The current element is valid (internal, but `getFlags()` shows it).
const VALID_FLAG: i64 = 0x10000;
/// The flags of which `CachingIterator` takes only one.
const TOSTRING_FLAG_MASK: i64 = CALL_TOSTRING_FLAG
    | TOSTRING_USE_KEY_FLAG
    | TOSTRING_USE_CURRENT_FLAG
    | TOSTRING_USE_INNER_FLAG;

pub(crate) const DUAL_CLASS_ITEMS: &[NativeClass] = &[NativeClass {
    class_name: "IteratorIterator",
    create_payload: Some(create_dual_payload),
}];

pub(crate) const DUAL_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("IteratorIterator", "__construct", run_iterator_construct),
    ("IteratorIterator", "getInnerIterator", run_dual_get_inner),
    ("IteratorIterator", "rewind", run_dual_rewind),
    ("IteratorIterator", "valid", run_dual_valid),
    ("IteratorIterator", "key", run_dual_key),
    ("IteratorIterator", "current", run_dual_current),
    ("IteratorIterator", "next", run_dual_next),
    ("FilterIterator", "__construct", run_filter_construct),
    ("FilterIterator", "rewind", run_filter_rewind),
    ("FilterIterator", "next", run_filter_next),
    (
        "RecursiveFilterIterator",
        "__construct",
        run_recursive_filter_construct,
    ),
    (
        "RecursiveFilterIterator",
        "hasChildren",
        run_inner_has_child,
    ),
    (
        "RecursiveFilterIterator",
        "getChildren",
        run_recursive_filter_get_child,
    ),
    (
        "CallbackFilterIterator",
        "__construct",
        run_callback_filter_construct,
    ),
    (
        "CallbackFilterIterator",
        "accept",
        run_callback_filter_accept,
    ),
    (
        "RecursiveCallbackFilterIterator",
        "__construct",
        run_recursive_callback_construct,
    ),
    (
        "RecursiveCallbackFilterIterator",
        "hasChildren",
        run_inner_has_child,
    ),
    (
        "RecursiveCallbackFilterIterator",
        "getChildren",
        run_recursive_callback_get_child,
    ),
    ("ParentIterator", "__construct", run_parent_construct),
    ("ParentIterator", "accept", run_inner_has_child),
    ("LimitIterator", "__construct", run_limit_construct),
    ("LimitIterator", "rewind", run_limit_rewind),
    ("LimitIterator", "valid", run_limit_valid),
    ("LimitIterator", "next", run_limit_next),
    ("LimitIterator", "seek", run_limit_seek),
    ("LimitIterator", "getPosition", run_limit_get_position),
    ("CachingIterator", "__construct", run_caching_construct),
    ("CachingIterator", "rewind", run_caching_rewind),
    ("CachingIterator", "valid", run_caching_valid),
    ("CachingIterator", "next", run_caching_next),
    ("CachingIterator", "hasNext", run_caching_has_next),
    ("CachingIterator", "__toString", run_caching_to_string),
    ("CachingIterator", "getFlags", run_caching_get_flags),
    ("CachingIterator", "setFlags", run_caching_set_flags),
    ("CachingIterator", "offsetGet", run_caching_offset_get),
    ("CachingIterator", "offsetSet", run_caching_offset_set),
    ("CachingIterator", "offsetUnset", run_caching_offset_unset),
    ("CachingIterator", "offsetExists", run_caching_offset_exists),
    ("CachingIterator", "getCache", run_caching_get_cache),
    ("CachingIterator", "count", run_caching_count),
    (
        "RecursiveCachingIterator",
        "__construct",
        run_recursive_caching_construct,
    ),
    (
        "RecursiveCachingIterator",
        "hasChildren",
        run_recursive_caching_has_child,
    ),
    (
        "RecursiveCachingIterator",
        "getChildren",
        run_recursive_caching_get_child,
    ),
    ("NoRewindIterator", "__construct", run_no_rewind_construct),
    ("NoRewindIterator", "rewind", run_no_rewind_rewind),
    ("NoRewindIterator", "valid", run_no_rewind_valid),
    ("NoRewindIterator", "key", run_no_rewind_key),
    ("NoRewindIterator", "current", run_no_rewind_current),
    ("NoRewindIterator", "next", run_no_rewind_next),
    ("AppendIterator", "__construct", run_append_construct),
    ("AppendIterator", "append", run_append_append),
    ("AppendIterator", "rewind", run_append_rewind),
    ("AppendIterator", "valid", run_dual_valid),
    ("AppendIterator", "current", run_append_current),
    ("AppendIterator", "next", run_append_next),
    ("AppendIterator", "getIteratorIndex", run_append_get_index),
    ("AppendIterator", "getArrayIterator", run_append_get_array),
    ("InfiniteIterator", "__construct", run_infinite_construct),
    ("InfiniteIterator", "next", run_infinite_next),
    ("EmptyIterator", "current", run_empty_current),
    ("EmptyIterator", "next", run_empty_nothing),
    ("EmptyIterator", "key", run_empty_key),
    ("EmptyIterator", "valid", run_empty_valid),
    ("EmptyIterator", "rewind", run_empty_nothing),
];

/// Which class's behavior a dual iterator has (php-src's `dual_it_type`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DualKind {
    /// The constructor hasn't run.
    Unknown,
    /// `FilterIterator`, `RecursiveFilterIterator`, `ParentIterator`.
    Default,
    Limit,
    Caching,
    RecursiveCaching,
    Iterator,
    NoRewind,
    Infinite,
    Append,
    Regex,
    RecursiveRegex,
    CallbackFilter,
    RecursiveCallbackFilter,
}

/// `RegexIterator`'s settings.
#[derive(Clone)]
pub(crate) struct RegexSetting {
    pub(crate) regex_pattern: PhpString,
    pub(crate) regex_mode: i64,
    pub(crate) regex_flags: i64,
    pub(crate) preg_flags: i64,
}

pub(crate) struct DualState {
    pub(crate) dual_kind: DualKind,
    /// The inner iterator object (`inner.zobject`).
    pub(crate) inner_object: Option<ObjectHandle>,
    /// The iteration over it (`inner.iterator`).
    pub(crate) inner_cursor: Option<Rc<InnerCursor>>,
    /// The fetched value and key (`current.data`, `current.key`).
    pub(crate) current_value: Option<PhpValue>,
    pub(crate) current_key: Option<PhpValue>,
    /// How many times `next()` moved the inner iterator since the rewind.
    pub(crate) current_position: i64,
    /// `RegexIterator`'s settings.
    pub(crate) regex_setting: Option<RegexSetting>,
    limit_offset: i64,
    limit_count: i64,
    caching_flags: i64,
    /// The current element as a string, for `__toString()`.
    caching_string: Option<PhpString>,
    /// `RecursiveCachingIterator`'s children of the current element.
    caching_child: Option<ObjectHandle>,
    caching_cache: PhpArray,
    /// `AppendIterator`'s iterators, and the iteration over them.
    append_array_iterator: Option<ObjectHandle>,
    append_cursor: Option<Rc<InnerCursor>>,
    callback_value: Option<PhpValue>,
}

/// The Rust data of a dual iterator object.
pub(crate) struct DualPayload {
    pub(crate) dual_state: RefCell<DualState>,
}

impl ObjectPayload for DualPayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        let mut dual_state = self.dual_state.borrow_mut();
        let mut owned_items = Vec::new();
        owned_items.extend(dual_state.inner_object.take().map(PhpValue::Object));
        owned_items.extend(dual_state.current_value.take());
        owned_items.extend(dual_state.current_key.take());
        owned_items.extend(dual_state.caching_child.take().map(PhpValue::Object));
        owned_items.push(PhpValue::Array(std::mem::replace(
            &mut dual_state.caching_cache,
            PhpArray::create_empty(),
        )));
        owned_items.extend(
            dual_state
                .append_array_iterator
                .take()
                .map(PhpValue::Object),
        );
        owned_items.extend(dual_state.callback_value.take());
        if let Some(inner_cursor) = dual_state.inner_cursor.take() {
            inner_cursor.invalidate_cursor_value();
            owned_items.push(PhpValue::Object(inner_cursor.get_iterator_object().clone()));
        }
        if let Some(append_cursor) = dual_state.append_cursor.take() {
            owned_items.push(PhpValue::Object(
                append_cursor.get_iterator_object().clone(),
            ));
        }
        owned_items
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn is_uncloneable(&self) -> bool {
        true
    }

    fn find_forwarded_object(&self) -> Option<ObjectHandle> {
        self.dual_state.borrow().inner_object.clone()
    }
}

fn create_dual_payload() -> Rc<dyn ObjectPayload> {
    Rc::new(DualPayload {
        dual_state: RefCell::new(DualState {
            dual_kind: DualKind::Unknown,
            inner_object: None,
            inner_cursor: None,
            current_value: None,
            current_key: None,
            current_position: 0,
            limit_offset: 0,
            limit_count: -1,
            caching_flags: 0,
            caching_string: None,
            caching_child: None,
            caching_cache: PhpArray::create_empty(),
            append_array_iterator: None,
            append_cursor: None,
            regex_setting: None,
            callback_value: None,
        }),
    })
}

/// `$this` and its dual iterator data, whether or not the constructor
/// ran.
pub(crate) fn read_this_dual(
    native_context: &mut dyn NativeContext,
) -> Result<(ObjectHandle, Rc<dyn ObjectPayload>), NativeError> {
    let this_object = read_this_object(native_context)?;
    let native_payload = this_object
        .get_native_payload()
        .filter(|native_payload| native_payload.as_any().is::<DualPayload>())
        .ok_or_else(create_invalid_state_error)?;
    Ok((this_object, native_payload))
}

/// `$this` and its dual iterator data, which its constructor made
/// (php-src's `SPL_FETCH_AND_CHECK_DUAL_IT`).
pub(crate) fn read_checked_dual(
    native_context: &mut dyn NativeContext,
) -> Result<(ObjectHandle, Rc<dyn ObjectPayload>), NativeError> {
    let (this_object, native_payload) = read_this_dual(native_context)?;
    if downcast_dual(&native_payload).read_kind() == DualKind::Unknown {
        return Err(create_invalid_state_error());
    }
    Ok((this_object, native_payload))
}

pub(crate) fn downcast_dual(native_payload: &Rc<dyn ObjectPayload>) -> &DualPayload {
    native_payload
        .as_any()
        .downcast_ref::<DualPayload>()
        .expect("read_this_dual keeps only dual payloads")
}

pub(crate) fn create_invalid_state_error() -> NativeError {
    NativeError::create_throw(
        "Error",
        "The object is in an invalid state as the parent constructor was not called",
    )
}

impl DualPayload {
    pub(crate) fn read_kind(&self) -> DualKind {
        self.dual_state.borrow().dual_kind
    }

    pub(crate) fn read_inner_object(&self) -> Option<ObjectHandle> {
        self.dual_state.borrow().inner_object.clone()
    }

    /// Forgets the fetched element (php-src's `spl_dual_it_free`).
    pub(crate) fn free_current(&self) {
        let mut dual_state = self.dual_state.borrow_mut();
        if let Some(inner_cursor) = &dual_state.inner_cursor {
            inner_cursor.invalidate_cursor_value();
        }
        let old_value = dual_state.current_value.take();
        let old_key = dual_state.current_key.take();
        let mut old_child = None;
        if matches!(
            dual_state.dual_kind,
            DualKind::Caching | DualKind::RecursiveCaching
        ) {
            dual_state.caching_string = None;
            old_child = dual_state.caching_child.take();
        }
        drop(dual_state);
        drop((old_value, old_key, old_child));
    }

    /// `spl_dual_it_rewind`.
    pub(crate) fn rewind_inner(
        &self,
        native_context: &mut dyn NativeContext,
    ) -> Result<(), NativeError> {
        self.free_current();
        self.dual_state.borrow_mut().current_position = 0;
        if let Some(inner_cursor) = self.read_inner_cursor() {
            inner_cursor.rewind_cursor(native_context)?;
        }
        Ok(())
    }

    /// `spl_dual_it_valid`.
    pub(crate) fn is_inner_valid(
        &self,
        native_context: &mut dyn NativeContext,
    ) -> Result<bool, NativeError> {
        match self.read_inner_cursor() {
            Some(inner_cursor) => inner_cursor.is_cursor_valid(native_context),
            None => Ok(false),
        }
    }

    /// Reads the inner iterator's current value and key (php-src's
    /// `spl_dual_it_fetch`); with `check_more`, only when it is valid.
    /// Whether there was an element.
    pub(crate) fn fetch_current(
        &self,
        native_context: &mut dyn NativeContext,
        check_more: bool,
    ) -> Result<bool, NativeError> {
        self.free_current();
        if check_more && !self.is_inner_valid(native_context)? {
            return Ok(false);
        }
        let Some(inner_cursor) = self.read_inner_cursor() else {
            return Ok(false);
        };
        let current_value = inner_cursor.read_cursor_value(native_context)?;
        self.dual_state.borrow_mut().current_value = Some(current_value);
        let current_key = inner_cursor.read_cursor_key(native_context)?;
        self.dual_state.borrow_mut().current_key = Some(current_key);
        Ok(true)
    }

    /// Moves the inner iterator forward (php-src's `spl_dual_it_next`).
    pub(crate) fn move_inner_forward(
        &self,
        native_context: &mut dyn NativeContext,
        should_free: bool,
    ) -> Result<(), NativeError> {
        if should_free {
            self.free_current();
        }
        let Some(inner_cursor) = self.read_inner_cursor() else {
            if should_free {
                return Ok(());
            }
            return Err(NativeError::create_throw(
                "Error",
                "The inner constructor wasn't initialized with an iterator instance",
            ));
        };
        let move_result = inner_cursor.move_cursor_forward(native_context);
        self.dual_state.borrow_mut().current_position += 1;
        move_result
    }

    /// Fetches the first element `accept()` accepts (php-src's
    /// `spl_filter_it_fetch`).
    pub(crate) fn fetch_accepted(
        &self,
        native_context: &mut dyn NativeContext,
        this_object: &ObjectHandle,
    ) -> Result<(), NativeError> {
        while self.fetch_current(native_context, true)? {
            let accept_value = native_context.call_method(this_object, "accept", Vec::new())?;
            if native_context.convert_to_bool(&accept_value) {
                return Ok(());
            }
            if let Some(inner_cursor) = self.read_inner_cursor() {
                inner_cursor.move_cursor_forward(native_context)?;
            }
        }
        self.free_current();
        Ok(())
    }

    /// Starts iterating `inner_object` (the end of php-src's
    /// `spl_dual_it_construct`).
    pub(crate) fn begin_inner(
        &self,
        native_context: &mut dyn NativeContext,
        dual_kind: DualKind,
        inner_object: ObjectHandle,
    ) -> Result<(), NativeError> {
        self.begin_inner_with_cursor(
            native_context,
            dual_kind,
            inner_object.clone(),
            inner_object,
        )
    }

    fn read_inner_cursor(&self) -> Option<Rc<InnerCursor>> {
        self.dual_state.borrow().inner_cursor.clone()
    }

    fn read_current_value(&self) -> PhpValue {
        self.dual_state
            .borrow()
            .current_value
            .clone()
            .unwrap_or(PhpValue::Null)
    }

    fn read_current_key(&self) -> PhpValue {
        self.dual_state
            .borrow()
            .current_key
            .clone()
            .unwrap_or(PhpValue::Null)
    }

    fn begin_inner_with_cursor(
        &self,
        native_context: &mut dyn NativeContext,
        dual_kind: DualKind,
        inner_object: ObjectHandle,
        iterator_object: ObjectHandle,
    ) -> Result<(), NativeError> {
        let inner_cursor = InnerCursor::create_cursor(native_context, iterator_object)?;
        let mut dual_state = self.dual_state.borrow_mut();
        dual_state.dual_kind = dual_kind;
        dual_state.inner_object = Some(inner_object);
        dual_state.inner_cursor = Some(inner_cursor);
        Ok(())
    }
}

/// The exception for a second constructor call.
pub(crate) fn check_first_construct(
    dual_payload: &DualPayload,
    base_class_name: &str,
) -> Result<(), NativeError> {
    if dual_payload.read_kind() != DualKind::Unknown {
        return Err(NativeError::create_throw(
            "BadMethodCallException",
            format!("{base_class_name}::getIterator() must be called exactly once per instance"),
        ));
    }
    Ok(())
}

pub(crate) fn read_object_parameter(
    native_context: &dyn NativeContext,
    parameter_index: usize,
) -> ObjectHandle {
    match native_context.read_argument(parameter_index) {
        PhpValue::Object(object_handle) => object_handle,
        _ => unreachable!("the parameter is declared with a class type"),
    }
}

/// The constructors that take only the inner iterator.
fn construct_plain(
    native_context: &mut dyn NativeContext,
    base_class_name: &str,
    dual_kind: DualKind,
) -> NativeResult {
    let (_, native_payload) = read_this_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    check_first_construct(dual_payload, base_class_name)?;
    let inner_object = read_object_parameter(native_context, 0);
    dual_payload.begin_inner(native_context, dual_kind, inner_object)?;
    Ok(PhpValue::Null)
}

/// `$aggregate->getIterator()`, which must give a `Traversable`
/// (php-src's `spl_get_iterator_from_aggregate`).
pub(crate) fn read_aggregate_iterator(
    native_context: &mut dyn NativeContext,
    aggregate_object: &ObjectHandle,
) -> Result<ObjectHandle, NativeError> {
    let iterator_value = native_context.call_method(aggregate_object, "getIterator", Vec::new())?;
    match iterator_value.resolve_reference() {
        PhpValue::Object(iterator_object)
            if native_context.is_instance_of(&iterator_object, "Traversable") =>
        {
            Ok(iterator_object)
        }
        _ => Err(NativeError::create_throw(
            "LogicException",
            format!(
                "{}::getIterator() must return an object that implements Traversable",
                aggregate_object.get_display_class_name()
            ),
        )),
    }
}

/// `IteratorIterator::__construct(Traversable $iterator, ?string $class
/// = null)`.
fn run_iterator_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    check_first_construct(dual_payload, "IteratorIterator")?;
    let mut inner_object = read_object_parameter(native_context, 0);
    if !native_context.is_instance_of(&inner_object, "Iterator") {
        if let Some(class_name) = native_context.read_optional_string_argument(1) {
            let class_text = class_name.convert_to_lossy_text();
            let is_base_class = native_context
                .find_class_name(&class_text, true)
                .is_some_and(|declared_name| {
                    let declared_text = declared_name.convert_to_lossy_text();
                    native_context.is_instance_of(&inner_object, &declared_text)
                        && (native_context.is_instance_of(&inner_object, "Traversable"))
                });
            if !is_base_class {
                return Err(NativeError::create_throw(
                    "LogicException",
                    "Class to downcast to not found or not base class or does not implement Traversable",
                ));
            }
        }
        if native_context.is_instance_of(&inner_object, "IteratorAggregate") {
            inner_object = read_aggregate_iterator(native_context, &inner_object)?;
        }
    }
    // An `IteratorAggregate` that gives another one is iterated through
    // its iterator, as php-src's `get_iterator` does.
    let iterator_object = if native_context.is_instance_of(&inner_object, "Iterator") {
        inner_object.clone()
    } else {
        native_context.resolve_iterator(&inner_object)?
    };
    dual_payload.begin_inner_with_cursor(
        native_context,
        DualKind::Iterator,
        inner_object,
        iterator_object,
    )?;
    Ok(PhpValue::Null)
}

/// `IteratorIterator::getInnerIterator()`.
fn run_dual_get_inner(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    Ok(downcast_dual(&native_payload)
        .read_inner_object()
        .map_or(PhpValue::Null, PhpValue::Object))
}

/// `IteratorIterator::rewind()`.
fn run_dual_rewind(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    dual_payload.rewind_inner(native_context)?;
    dual_payload.fetch_current(native_context, true)?;
    Ok(PhpValue::Null)
}

/// `IteratorIterator::valid()`: whether an element was fetched.
fn run_dual_valid(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    Ok(PhpValue::Bool(
        downcast_dual(&native_payload)
            .dual_state
            .borrow()
            .current_value
            .is_some(),
    ))
}

/// `IteratorIterator::key()`: the fetched key.
fn run_dual_key(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    Ok(downcast_dual(&native_payload).read_current_key())
}

/// `IteratorIterator::current()`: the fetched value.
fn run_dual_current(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    Ok(downcast_dual(&native_payload).read_current_value())
}

/// `IteratorIterator::next()`.
fn run_dual_next(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    dual_payload.move_inner_forward(native_context, true)?;
    dual_payload.fetch_current(native_context, true)?;
    Ok(PhpValue::Null)
}

fn run_filter_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    construct_plain(native_context, "FilterIterator", DualKind::Default)
}

/// `FilterIterator::rewind()`: rewinds, then skips what `accept()`
/// refuses.
fn run_filter_rewind(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_checked_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    dual_payload.rewind_inner(native_context)?;
    dual_payload.fetch_accepted(native_context, &this_object)?;
    Ok(PhpValue::Null)
}

/// `FilterIterator::next()`.
fn run_filter_next(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_checked_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    dual_payload.move_inner_forward(native_context, true)?;
    dual_payload.fetch_accepted(native_context, &this_object)?;
    Ok(PhpValue::Null)
}

fn run_recursive_filter_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    construct_plain(native_context, "RecursiveFilterIterator", DualKind::Default)
}

fn run_parent_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    construct_plain(native_context, "ParentIterator", DualKind::Default)
}

/// `RecursiveFilterIterator::hasChildren()` (and `ParentIterator::accept()`):
/// the inner iterator's `hasChildren()`.
pub(crate) fn run_inner_has_child(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    let Some(inner_object) = downcast_dual(&native_payload).read_inner_object() else {
        return Ok(PhpValue::Null);
    };
    native_context.call_method(&inner_object, "hasChildren", Vec::new())
}

/// The inner iterator's `getChildren()`.
pub(crate) fn read_inner_child(
    native_context: &mut dyn NativeContext,
    dual_payload: &DualPayload,
) -> NativeResult {
    let Some(inner_object) = dual_payload.read_inner_object() else {
        return Ok(PhpValue::Null);
    };
    native_context.call_method(&inner_object, "getChildren", Vec::new())
}

/// `RecursiveFilterIterator::getChildren()`: the inner iterator's
/// children in a new object of this class.
fn run_recursive_filter_get_child(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_checked_dual(native_context)?;
    let child_value = read_inner_child(native_context, downcast_dual(&native_payload))?;
    let class_name = this_object.get_class_name().convert_to_lossy_text();
    Ok(PhpValue::Object(
        native_context.create_object(&class_name, vec![child_value])?,
    ))
}

/// `CallbackFilterIterator::__construct(Iterator $iterator, callable
/// $callback)`.
fn run_callback_filter_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    construct_callback(
        native_context,
        "CallbackFilterIterator",
        DualKind::CallbackFilter,
    )
}

fn run_recursive_callback_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    construct_callback(
        native_context,
        "RecursiveCallbackFilterIterator",
        DualKind::RecursiveCallbackFilter,
    )
}

fn construct_callback(
    native_context: &mut dyn NativeContext,
    base_class_name: &str,
    dual_kind: DualKind,
) -> NativeResult {
    let (_, native_payload) = read_this_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    check_first_construct(dual_payload, base_class_name)?;
    let inner_object = read_object_parameter(native_context, 0);
    let callback_value = native_context.read_argument(1);
    dual_payload.dual_state.borrow_mut().callback_value = Some(callback_value);
    dual_payload.begin_inner(native_context, dual_kind, inner_object)?;
    Ok(PhpValue::Null)
}

/// `CallbackFilterIterator::accept()`: the callback's result for the
/// current value, key and inner iterator.
fn run_callback_filter_accept(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    let dual_state = downcast_dual(&native_payload).dual_state.borrow();
    let (Some(current_value), Some(current_key)) = (
        dual_state.current_value.clone(),
        dual_state.current_key.clone(),
    ) else {
        return Ok(PhpValue::Bool(false));
    };
    let callback_value = dual_state.callback_value.clone().unwrap_or(PhpValue::Null);
    let inner_value = dual_state
        .inner_object
        .clone()
        .map_or(PhpValue::Null, PhpValue::Object);
    drop(dual_state);
    Ok(native_context
        .call_value(
            &callback_value,
            vec![current_value, current_key, inner_value],
        )?
        .resolve_reference())
}

/// `RecursiveCallbackFilterIterator::getChildren()`: the children with
/// the same callback.
fn run_recursive_callback_get_child(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_checked_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    let child_value = read_inner_child(native_context, dual_payload)?;
    let callback_value = dual_payload
        .dual_state
        .borrow()
        .callback_value
        .clone()
        .unwrap_or(PhpValue::Null);
    let class_name = this_object.get_class_name().convert_to_lossy_text();
    Ok(PhpValue::Object(native_context.create_object(
        &class_name,
        vec![child_value, callback_value],
    )?))
}

/// `LimitIterator::__construct(Iterator $iterator, int $offset = 0, int
/// $limit = -1)`.
fn run_limit_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    check_first_construct(dual_payload, "LimitIterator")?;
    let inner_object = read_object_parameter(native_context, 0);
    let limit_offset = native_context.read_int_argument(1);
    let limit_count = native_context.read_int_argument(2);
    if limit_offset < 0 {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "offset",
            "must be greater than or equal to 0",
        ));
    }
    if limit_count < -1 {
        return Err(native_context.create_argument_error(
            "ValueError",
            3,
            "limit",
            "must be greater than or equal to -1",
        ));
    }
    {
        let mut dual_state = dual_payload.dual_state.borrow_mut();
        dual_state.limit_offset = limit_offset;
        dual_state.limit_count = limit_count;
    }
    dual_payload.begin_inner(native_context, DualKind::Limit, inner_object)?;
    Ok(PhpValue::Null)
}

impl DualPayload {
    /// Whether the position is still inside the limit.
    fn is_within_limit(&self) -> bool {
        let dual_state = self.dual_state.borrow();
        dual_state.limit_count == -1
            || dual_state.current_position - dual_state.limit_offset < dual_state.limit_count
    }

    /// `spl_limit_it_valid`.
    fn is_limit_valid(&self, native_context: &mut dyn NativeContext) -> Result<bool, NativeError> {
        if !self.is_within_limit() {
            return Ok(false);
        }
        self.is_inner_valid(native_context)
    }

    /// `spl_limit_it_seek`.
    fn seek_limit(
        &self,
        native_context: &mut dyn NativeContext,
        seek_position: i64,
    ) -> Result<(), NativeError> {
        self.free_current();
        let (limit_offset, limit_count, current_position) = {
            let dual_state = self.dual_state.borrow();
            (
                dual_state.limit_offset,
                dual_state.limit_count,
                dual_state.current_position,
            )
        };
        if seek_position < limit_offset {
            return Err(NativeError::create_throw(
                "OutOfBoundsException",
                format!("Cannot seek to {seek_position} which is below the offset {limit_offset}"),
            ));
        }
        if limit_count != -1 && seek_position - limit_offset >= limit_count {
            return Err(NativeError::create_throw(
                "OutOfBoundsException",
                format!(
                    "Cannot seek to {seek_position} which is behind offset {limit_offset} plus count {limit_count}"
                ),
            ));
        }
        let inner_object = self.read_inner_object();
        if let Some(inner_object) = inner_object.filter(|inner_object| {
            seek_position != current_position
                && native_context.is_instance_of(inner_object, "SeekableIterator")
        }) {
            self.free_current();
            native_context.call_method(
                &inner_object,
                "seek",
                vec![PhpValue::Int(seek_position)],
            )?;
            self.dual_state.borrow_mut().current_position = seek_position;
            if self.is_limit_valid(native_context)? {
                self.fetch_current(native_context, false)?;
            }
            return Ok(());
        }
        // A forward seek calls next(); a backward one rewinds first.
        if seek_position < current_position {
            self.rewind_inner(native_context)?;
        }
        while seek_position > self.dual_state.borrow().current_position
            && self.is_inner_valid(native_context)?
        {
            self.move_inner_forward(native_context, true)?;
        }
        if self.is_inner_valid(native_context)? {
            self.fetch_current(native_context, true)?;
        }
        Ok(())
    }
}

/// `LimitIterator::rewind()`: rewinds and seeks to the offset.
fn run_limit_rewind(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    dual_payload.rewind_inner(native_context)?;
    let limit_offset = dual_payload.dual_state.borrow().limit_offset;
    dual_payload.seek_limit(native_context, limit_offset)?;
    Ok(PhpValue::Null)
}

/// `LimitIterator::valid()`.
fn run_limit_valid(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    Ok(PhpValue::Bool(
        dual_payload.is_within_limit() && dual_payload.dual_state.borrow().current_value.is_some(),
    ))
}

/// `LimitIterator::next()`.
fn run_limit_next(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    dual_payload.move_inner_forward(native_context, true)?;
    if dual_payload.is_within_limit() {
        dual_payload.fetch_current(native_context, true)?;
    }
    Ok(PhpValue::Null)
}

/// `LimitIterator::seek(int $offset)`: the new position.
fn run_limit_seek(native_context: &mut dyn NativeContext) -> NativeResult {
    let seek_position = native_context.read_int_argument(0);
    let (_, native_payload) = read_checked_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    dual_payload.seek_limit(native_context, seek_position)?;
    Ok(PhpValue::Int(
        dual_payload.dual_state.borrow().current_position,
    ))
}

/// `LimitIterator::getPosition()`.
fn run_limit_get_position(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    Ok(PhpValue::Int(
        downcast_dual(&native_payload)
            .dual_state
            .borrow()
            .current_position,
    ))
}

/// Whether at most one of the string flags is set (php-src's
/// `spl_cit_check_flags`).
fn check_caching_flags(caching_flags: i64) -> bool {
    (caching_flags & TOSTRING_FLAG_MASK).count_ones() <= 1
}

const CACHING_FLAG_ERROR: &str = "must contain only one of CachingIterator::CALL_TOSTRING, \
     CachingIterator::TOSTRING_USE_KEY, CachingIterator::TOSTRING_USE_CURRENT, \
     or CachingIterator::TOSTRING_USE_INNER";

fn run_caching_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    construct_caching(native_context, "CachingIterator", DualKind::Caching)
}

fn run_recursive_caching_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    construct_caching(
        native_context,
        "RecursiveCachingIterator",
        DualKind::RecursiveCaching,
    )
}

/// `CachingIterator::__construct(Iterator $iterator, int $flags =
/// CachingIterator::CALL_TOSTRING)`.
fn construct_caching(
    native_context: &mut dyn NativeContext,
    base_class_name: &str,
    dual_kind: DualKind,
) -> NativeResult {
    let (_, native_payload) = read_this_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    check_first_construct(dual_payload, base_class_name)?;
    let inner_object = read_object_parameter(native_context, 0);
    let caching_flags = native_context.read_int_argument(1);
    if !check_caching_flags(caching_flags) {
        return Err(native_context.create_argument_error(
            "ValueError",
            2,
            "flags",
            CACHING_FLAG_ERROR,
        ));
    }
    {
        let mut dual_state = dual_payload.dual_state.borrow_mut();
        dual_state.caching_flags |= caching_flags & PUBLIC_FLAG_MASK;
        dual_state.caching_cache = PhpArray::create_empty();
    }
    dual_payload.begin_inner(native_context, dual_kind, inner_object)?;
    Ok(PhpValue::Null)
}

impl DualPayload {
    fn read_caching_flags(&self) -> i64 {
        self.dual_state.borrow().caching_flags
    }

    /// Fetches the inner iterator's element and moves it forward, so
    /// `hasNext()` can look ahead (php-src's `spl_caching_it_next`).
    fn move_caching_forward(
        &self,
        native_context: &mut dyn NativeContext,
    ) -> Result<(), NativeError> {
        match self.fetch_current(native_context, true) {
            Ok(true) => {}
            Ok(false) => {
                self.dual_state.borrow_mut().caching_flags &= !VALID_FLAG;
                return Ok(());
            }
            Err(native_error) => {
                self.dual_state.borrow_mut().caching_flags &= !VALID_FLAG;
                return Err(native_error);
            }
        }
        self.dual_state.borrow_mut().caching_flags |= VALID_FLAG;
        let caching_flags = self.read_caching_flags();
        if caching_flags & FULL_CACHE_FLAG != 0 {
            let current_key = self.read_current_key();
            let current_value = self.read_current_value();
            let cache_key = native_context.convert_to_array_key(&current_key)?;
            self.dual_state
                .borrow_mut()
                .caching_cache
                .set_value(cache_key, current_value);
        }
        if self.read_kind() == DualKind::RecursiveCaching {
            self.fetch_caching_child(native_context, caching_flags)?;
        }
        if caching_flags & (TOSTRING_USE_INNER_FLAG | CALL_TOSTRING_FLAG) != 0 {
            let string_source = if caching_flags & TOSTRING_USE_INNER_FLAG != 0 {
                self.read_inner_object()
                    .map_or(PhpValue::Null, PhpValue::Object)
            } else {
                self.read_current_value()
            };
            match native_context.convert_to_string(&string_source) {
                Ok(string_value) => {
                    self.dual_state.borrow_mut().caching_string = Some(string_value);
                }
                Err(native_error) => {
                    self.dual_state.borrow_mut().current_position += 1;
                    return Err(native_error);
                }
            }
        }
        self.move_inner_forward(native_context, false)
    }

    /// `RecursiveCachingIterator`'s children of the current element, in a
    /// `RecursiveCachingIterator` of their own.
    fn fetch_caching_child(
        &self,
        native_context: &mut dyn NativeContext,
        caching_flags: i64,
    ) -> Result<(), NativeError> {
        let Some(inner_object) = self.read_inner_object() else {
            return Ok(());
        };
        let can_catch = |native_context: &dyn NativeContext, native_error: &NativeError| {
            caching_flags & CATCH_GET_CHILD_FLAG != 0
                && native_context.is_catchable_error(native_error)
        };
        let has_child = match native_context.call_method(&inner_object, "hasChildren", Vec::new()) {
            Ok(has_value) => native_context.convert_to_bool(&has_value),
            Err(native_error) if can_catch(native_context, &native_error) => return Ok(()),
            Err(native_error) => return Err(native_error),
        };
        if !has_child {
            return Ok(());
        }
        let child_value = match native_context.call_method(&inner_object, "getChildren", Vec::new())
        {
            Ok(child_value) => child_value,
            Err(native_error) if can_catch(native_context, &native_error) => return Ok(()),
            Err(native_error) => return Err(native_error),
        };
        match native_context.create_object(
            "RecursiveCachingIterator",
            vec![child_value, PhpValue::Int(caching_flags & PUBLIC_FLAG_MASK)],
        ) {
            Ok(child_object) => {
                self.dual_state.borrow_mut().caching_child = Some(child_object);
                Ok(())
            }
            Err(native_error) if can_catch(native_context, &native_error) => Ok(()),
            Err(native_error) => Err(native_error),
        }
    }

    /// `spl_caching_it_rewind`.
    fn rewind_caching(&self, native_context: &mut dyn NativeContext) -> Result<(), NativeError> {
        let rewind_result = self.rewind_inner(native_context);
        let old_cache = std::mem::replace(
            &mut self.dual_state.borrow_mut().caching_cache,
            PhpArray::create_empty(),
        );
        drop(old_cache);
        if let Err(native_error) = rewind_result {
            self.dual_state.borrow_mut().caching_flags &= !VALID_FLAG;
            return Err(native_error);
        }
        self.move_caching_forward(native_context)
    }
}

/// `CachingIterator::rewind()`.
fn run_caching_rewind(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    downcast_dual(&native_payload).rewind_caching(native_context)?;
    Ok(PhpValue::Null)
}

/// `CachingIterator::valid()`.
fn run_caching_valid(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    Ok(PhpValue::Bool(
        downcast_dual(&native_payload).read_caching_flags() & VALID_FLAG != 0,
    ))
}

/// `CachingIterator::next()`.
fn run_caching_next(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    downcast_dual(&native_payload).move_caching_forward(native_context)?;
    Ok(PhpValue::Null)
}

/// `CachingIterator::hasNext()`: whether the inner iterator, already a
/// step ahead, is valid.
fn run_caching_has_next(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    Ok(PhpValue::Bool(
        downcast_dual(&native_payload).is_inner_valid(native_context)?,
    ))
}

/// `CachingIterator::__toString()`.
fn run_caching_to_string(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_checked_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    let caching_flags = dual_payload.read_caching_flags();
    if caching_flags & TOSTRING_FLAG_MASK == 0 {
        return Err(NativeError::create_throw(
            "BadMethodCallException",
            format!(
                "{} does not fetch string value (see CachingIterator::__construct)",
                this_object.get_display_class_name()
            ),
        ));
    }
    if caching_flags & TOSTRING_USE_KEY_FLAG != 0 {
        let current_key = dual_payload.read_current_key();
        return Ok(PhpValue::String(
            native_context.convert_to_string(&current_key)?,
        ));
    }
    if caching_flags & TOSTRING_USE_CURRENT_FLAG != 0 {
        let current_value = dual_payload.read_current_value();
        return Ok(PhpValue::String(
            native_context.convert_to_string(&current_value)?,
        ));
    }
    Ok(PhpValue::String(
        dual_payload
            .dual_state
            .borrow()
            .caching_string
            .clone()
            .unwrap_or_else(PhpString::create_empty),
    ))
}

/// `CachingIterator::getFlags()`, with the internal valid flag.
fn run_caching_get_flags(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    Ok(PhpValue::Int(
        downcast_dual(&native_payload).read_caching_flags(),
    ))
}

/// `CachingIterator::setFlags(int $flags)`.
fn run_caching_set_flags(native_context: &mut dyn NativeContext) -> NativeResult {
    let new_flags = native_context.read_int_argument(0);
    let (_, native_payload) = read_checked_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    if !check_caching_flags(new_flags) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "flags",
            CACHING_FLAG_ERROR,
        ));
    }
    let old_flags = dual_payload.read_caching_flags();
    if old_flags & CALL_TOSTRING_FLAG != 0 && new_flags & CALL_TOSTRING_FLAG == 0 {
        return Err(NativeError::create_throw(
            "InvalidArgumentException",
            "Unsetting flag CALL_TO_STRING is not possible",
        ));
    }
    if old_flags & TOSTRING_USE_INNER_FLAG != 0 && new_flags & TOSTRING_USE_INNER_FLAG == 0 {
        return Err(NativeError::create_throw(
            "InvalidArgumentException",
            "Unsetting flag TOSTRING_USE_INNER is not possible",
        ));
    }
    let mut dual_state = dual_payload.dual_state.borrow_mut();
    let old_cache = if new_flags & FULL_CACHE_FLAG != 0 && old_flags & FULL_CACHE_FLAG == 0 {
        // The cache starts empty when it is turned on again.
        Some(std::mem::replace(
            &mut dual_state.caching_cache,
            PhpArray::create_empty(),
        ))
    } else {
        None
    };
    dual_state.caching_flags = (old_flags & !PUBLIC_FLAG_MASK) | (new_flags & PUBLIC_FLAG_MASK);
    drop(dual_state);
    drop(old_cache);
    Ok(PhpValue::Null)
}

/// The full cache, or the exception when it isn't used.
fn check_full_cache(
    this_object: &ObjectHandle,
    dual_payload: &DualPayload,
) -> Result<(), NativeError> {
    if dual_payload.read_caching_flags() & FULL_CACHE_FLAG == 0 {
        return Err(NativeError::create_throw(
            "BadMethodCallException",
            format!(
                "{} does not use a full cache (see CachingIterator::__construct)",
                this_object.get_display_class_name()
            ),
        ));
    }
    Ok(())
}

/// An untyped parameter read as a `string`, as php-src's
/// `zend_parse_parameters()` reads `S`.
fn coerce_string_argument(
    native_context: &mut dyn NativeContext,
    parameter_index: usize,
    parameter_name: &str,
) -> Result<PhpString, NativeError> {
    let argument_value = native_context
        .read_argument(parameter_index)
        .resolve_reference();
    let is_strict = native_context.is_caller_strict();
    match &argument_value {
        PhpValue::String(string_value) => return Ok(string_value.clone()),
        PhpValue::Null if !is_strict => {
            let function_name = native_context.get_function_name();
            native_context.report_diagnostic(
                DiagnosticLevel::Deprecated,
                format!(
                    "{function_name}(): Passing null to parameter #{} (${parameter_name}) of type string is deprecated",
                    parameter_index + 1
                ),
            );
            return Ok(PhpString::create_empty());
        }
        PhpValue::Int(_) | PhpValue::Float(_) | PhpValue::Bool(_) if !is_strict => {
            return native_context.convert_to_string(&argument_value);
        }
        PhpValue::Object(object_handle)
            if !is_strict && native_context.has_method(object_handle, "__toString") =>
        {
            return native_context.convert_to_string(&argument_value);
        }
        _ => {}
    }
    let type_name = match &argument_value {
        PhpValue::Object(object_handle) => object_handle.get_display_class_name(),
        other_value => other_value.get_type_name().to_string(),
    };
    Err(native_context.create_argument_error(
        "TypeError",
        parameter_index + 1,
        parameter_name,
        &format!("must be of type string, {type_name} given"),
    ))
}

/// `CachingIterator::offsetGet($key)`: the cached value.
fn run_caching_offset_get(native_context: &mut dyn NativeContext) -> NativeResult {
    let cache_key = coerce_string_argument(native_context, 0, "key")?;
    let (this_object, native_payload) = read_checked_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    check_full_cache(&this_object, dual_payload)?;
    let cached_value = dual_payload
        .dual_state
        .borrow()
        .caching_cache
        .get_value(&ArrayKey::create_from_string(cache_key.clone()))
        .map(PhpValue::resolve_reference);
    match cached_value {
        Some(cached_value) => Ok(cached_value),
        None => {
            native_context.report_diagnostic(
                DiagnosticLevel::Warning,
                format!(
                    "Undefined array key \"{}\"",
                    cache_key.convert_to_lossy_text()
                ),
            );
            Ok(PhpValue::Null)
        }
    }
}

/// `CachingIterator::offsetSet($key, mixed $value)`.
fn run_caching_offset_set(native_context: &mut dyn NativeContext) -> NativeResult {
    let cache_key = coerce_string_argument(native_context, 0, "key")?;
    let new_value = native_context.read_argument(1).resolve_reference();
    let (this_object, native_payload) = read_checked_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    check_full_cache(&this_object, dual_payload)?;
    dual_payload
        .dual_state
        .borrow_mut()
        .caching_cache
        .set_value(ArrayKey::create_from_string(cache_key), new_value);
    Ok(PhpValue::Null)
}

/// `CachingIterator::offsetUnset($key)`.
fn run_caching_offset_unset(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_checked_dual(native_context)?;
    let cache_key = coerce_string_argument(native_context, 0, "key")?;
    let dual_payload = downcast_dual(&native_payload);
    check_full_cache(&this_object, dual_payload)?;
    let old_value = dual_payload
        .dual_state
        .borrow_mut()
        .caching_cache
        .remove_value(&ArrayKey::create_from_string(cache_key));
    drop(old_value);
    Ok(PhpValue::Null)
}

/// `CachingIterator::offsetExists($key)`.
fn run_caching_offset_exists(native_context: &mut dyn NativeContext) -> NativeResult {
    let cache_key = coerce_string_argument(native_context, 0, "key")?;
    let (this_object, native_payload) = read_checked_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    check_full_cache(&this_object, dual_payload)?;
    Ok(PhpValue::Bool(
        dual_payload
            .dual_state
            .borrow()
            .caching_cache
            .contains_key(&ArrayKey::create_from_string(cache_key)),
    ))
}

/// `CachingIterator::getCache()`.
fn run_caching_get_cache(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_checked_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    check_full_cache(&this_object, dual_payload)?;
    Ok(PhpValue::Array(
        dual_payload.dual_state.borrow().caching_cache.clone(),
    ))
}

/// `CachingIterator::count()`: how many elements are cached.
fn run_caching_count(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_checked_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    check_full_cache(&this_object, dual_payload)?;
    Ok(PhpValue::Int(
        dual_payload.dual_state.borrow().caching_cache.get_length() as i64,
    ))
}

/// `RecursiveCachingIterator::hasChildren()`.
fn run_recursive_caching_has_child(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    Ok(PhpValue::Bool(
        downcast_dual(&native_payload)
            .dual_state
            .borrow()
            .caching_child
            .is_some(),
    ))
}

/// `RecursiveCachingIterator::getChildren()`.
fn run_recursive_caching_get_child(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    Ok(downcast_dual(&native_payload)
        .dual_state
        .borrow()
        .caching_child
        .clone()
        .map_or(PhpValue::Null, PhpValue::Object))
}

fn run_no_rewind_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    construct_plain(native_context, "NoRewindIterator", DualKind::NoRewind)
}

/// `NoRewindIterator::rewind()`: does nothing.
fn run_no_rewind_rewind(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Null)
}

/// The inner cursor of a constructed dual iterator.
fn read_checked_cursor(
    native_context: &mut dyn NativeContext,
) -> Result<Option<Rc<InnerCursor>>, NativeError> {
    let (_, native_payload) = read_checked_dual(native_context)?;
    Ok(downcast_dual(&native_payload).read_inner_cursor())
}

/// `NoRewindIterator::valid()`: the inner iterator's.
fn run_no_rewind_valid(native_context: &mut dyn NativeContext) -> NativeResult {
    let Some(inner_cursor) = read_checked_cursor(native_context)? else {
        return Ok(PhpValue::Bool(false));
    };
    Ok(PhpValue::Bool(
        inner_cursor.is_cursor_valid(native_context)?,
    ))
}

/// `NoRewindIterator::key()`.
fn run_no_rewind_key(native_context: &mut dyn NativeContext) -> NativeResult {
    let Some(inner_cursor) = read_checked_cursor(native_context)? else {
        return Ok(PhpValue::Null);
    };
    inner_cursor.read_cursor_key(native_context)
}

/// `NoRewindIterator::current()`.
fn run_no_rewind_current(native_context: &mut dyn NativeContext) -> NativeResult {
    let Some(inner_cursor) = read_checked_cursor(native_context)? else {
        return Ok(PhpValue::Null);
    };
    inner_cursor.read_cursor_value(native_context)
}

/// `NoRewindIterator::next()`.
fn run_no_rewind_next(native_context: &mut dyn NativeContext) -> NativeResult {
    if let Some(inner_cursor) = read_checked_cursor(native_context)? {
        inner_cursor.move_cursor_forward(native_context)?;
    }
    Ok(PhpValue::Null)
}

fn run_infinite_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    construct_plain(native_context, "InfiniteIterator", DualKind::Infinite)
}

/// `InfiniteIterator::next()`: rewinds the inner iterator at its end.
fn run_infinite_next(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    dual_payload.move_inner_forward(native_context, true)?;
    if dual_payload.is_inner_valid(native_context)? {
        dual_payload.fetch_current(native_context, false)?;
    } else {
        dual_payload.rewind_inner(native_context)?;
        if dual_payload.is_inner_valid(native_context)? {
            dual_payload.fetch_current(native_context, false)?;
        }
    }
    Ok(PhpValue::Null)
}

/// `AppendIterator::__construct()`: an empty `ArrayIterator` of
/// iterators.
fn run_append_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    check_first_construct(dual_payload, "AppendIterator")?;
    dual_payload.dual_state.borrow_mut().dual_kind = DualKind::Append;
    let array_iterator = native_context.create_object("ArrayIterator", Vec::new())?;
    let append_cursor = InnerCursor::create_cursor_with_cache(array_iterator.clone(), false);
    let mut dual_state = dual_payload.dual_state.borrow_mut();
    dual_state.append_array_iterator = Some(array_iterator);
    dual_state.append_cursor = Some(append_cursor);
    Ok(PhpValue::Null)
}

impl DualPayload {
    fn read_append_cursor(&self) -> Option<Rc<InnerCursor>> {
        self.dual_state.borrow().append_cursor.clone()
    }

    /// Moves to the iterator the `ArrayIterator` is on, rewound
    /// (php-src's `spl_append_it_next_iterator`); whether there is one.
    fn begin_next_iterator(
        &self,
        native_context: &mut dyn NativeContext,
    ) -> Result<bool, NativeError> {
        self.free_current();
        let (old_object, old_cursor) = {
            let mut dual_state = self.dual_state.borrow_mut();
            (
                dual_state.inner_object.take(),
                dual_state.inner_cursor.take(),
            )
        };
        drop((old_object, old_cursor));
        let Some(append_cursor) = self.read_append_cursor() else {
            return Ok(false);
        };
        if !append_cursor.is_cursor_valid(native_context)? {
            return Ok(false);
        }
        let PhpValue::Object(next_iterator) = append_cursor.read_cursor_value(native_context)?
        else {
            return Ok(false);
        };
        let inner_cursor = InnerCursor::create_cursor(native_context, next_iterator.clone())?;
        {
            let mut dual_state = self.dual_state.borrow_mut();
            dual_state.inner_object = Some(next_iterator);
            dual_state.inner_cursor = Some(inner_cursor);
        }
        self.rewind_inner(native_context)?;
        Ok(true)
    }

    /// Fetches the next element, moving on to the next iterators while
    /// the current one is done (php-src's `spl_append_it_fetch`).
    fn fetch_appended(&self, native_context: &mut dyn NativeContext) -> Result<(), NativeError> {
        while !self.is_inner_valid(native_context)? {
            if let Some(append_cursor) = self.read_append_cursor() {
                append_cursor.move_cursor_forward(native_context)?;
            }
            if !self.begin_next_iterator(native_context)? {
                return Ok(());
            }
        }
        self.fetch_current(native_context, false)?;
        Ok(())
    }
}

/// The `AppendIterator`'s `ArrayIterator`.
fn read_append_array(dual_payload: &DualPayload) -> Result<ObjectHandle, NativeError> {
    dual_payload
        .dual_state
        .borrow()
        .append_array_iterator
        .clone()
        .ok_or_else(|| {
            NativeError::create_throw(
                "BadMethodCallException",
                "Classes derived from AppendIterator must call AppendIterator::__construct()",
            )
        })
}

/// `AppendIterator::append(Iterator $iterator)`.
fn run_append_append(native_context: &mut dyn NativeContext) -> NativeResult {
    let appended_iterator = read_object_parameter(native_context, 0);
    let (_, native_payload) = read_checked_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    let array_iterator = read_append_array(dual_payload)?;
    let Some(append_cursor) = dual_payload.read_append_cursor() else {
        return Ok(PhpValue::Null);
    };
    let appended_value = PhpValue::Object(appended_iterator.clone());
    if append_cursor.is_cursor_valid(native_context)?
        && !dual_payload.is_inner_valid(native_context)?
    {
        native_context.call_method(&array_iterator, "append", vec![appended_value])?;
        append_cursor.move_cursor_forward(native_context)?;
    } else {
        native_context.call_method(&array_iterator, "append", vec![appended_value])?;
    }
    if dual_payload.read_inner_cursor().is_none() || !dual_payload.is_inner_valid(native_context)? {
        if !append_cursor.is_cursor_valid(native_context)? {
            append_cursor.rewind_cursor(native_context)?;
        }
        // php-src loops until the appended iterator is the inner one,
        // which the steps above make it.
        dual_payload.begin_next_iterator(native_context)?;
        dual_payload.fetch_appended(native_context)?;
    }
    Ok(PhpValue::Null)
}

/// `AppendIterator::current()`: fetches again, then the value.
fn run_append_current(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    dual_payload.fetch_current(native_context, true)?;
    Ok(dual_payload.read_current_value())
}

/// `AppendIterator::rewind()`: rewinds to the first iterator, rewound.
fn run_append_rewind(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    if let Some(append_cursor) = dual_payload.read_append_cursor() {
        append_cursor.rewind_cursor(native_context)?;
    }
    if dual_payload.begin_next_iterator(native_context)? {
        dual_payload.fetch_appended(native_context)?;
    }
    Ok(PhpValue::Null)
}

/// `AppendIterator::next()`.
fn run_append_next(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    if dual_payload.is_inner_valid(native_context)? {
        dual_payload.move_inner_forward(native_context, true)?;
    }
    dual_payload.fetch_appended(native_context)?;
    Ok(PhpValue::Null)
}

/// `AppendIterator::getIteratorIndex()`: the `ArrayIterator`'s key.
fn run_append_get_index(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    let array_iterator = read_append_array(downcast_dual(&native_payload))?;
    native_context.call_method(&array_iterator, "key", Vec::new())
}

/// `AppendIterator::getArrayIterator()`.
fn run_append_get_array(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    Ok(downcast_dual(&native_payload)
        .dual_state
        .borrow()
        .append_array_iterator
        .clone()
        .map_or(PhpValue::Null, PhpValue::Object))
}

/// `EmptyIterator::current()`.
fn run_empty_current(_native_context: &mut dyn NativeContext) -> NativeResult {
    Err(NativeError::create_throw(
        "BadMethodCallException",
        "Accessing the value of an EmptyIterator",
    ))
}

/// `EmptyIterator::key()`.
fn run_empty_key(_native_context: &mut dyn NativeContext) -> NativeResult {
    Err(NativeError::create_throw(
        "BadMethodCallException",
        "Accessing the key of an EmptyIterator",
    ))
}

/// `EmptyIterator::valid()`.
fn run_empty_valid(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Bool(false))
}

/// `EmptyIterator::rewind()` and `next()`: do nothing.
fn run_empty_nothing(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Null)
}
