//! `RecursiveIteratorIterator` and `RecursiveTreeIterator`, ported from
//! php-src's `ext/spl/spl_iterators.c`.
//!
//! The iterator keeps a stack of sub-iterators, one per level, each with
//! its step (php-src's `RecursiveIteratorState`), and walks them with the
//! same state machine as php-src's `spl_recursive_it_move_forward_ex`, so
//! a `RecursiveIterator`'s methods and the hooks (`beginChildren()`,
//! `nextElement()`, ...) are called in PHP's order. A hook is called only
//! when a subclass overrides it, as in php-src.
//!
//! A call to a method the class doesn't have goes to the current level's
//! iterator, as php-src's `spl_recursive_it_get_method` does.

use std::cell::RefCell;
use std::rc::Rc;

use nphp_ext_api::{
    InternalIteratorPayload, IterationCursor, NativeClass, NativeContext, NativeContextShortcut,
    NativeError, NativeHandler, NativeResult, ObjectHandle, ObjectPayload, PhpString, PhpValue,
};

use crate::dual_iterator::{
    CATCH_GET_CHILD_FLAG, create_invalid_state_error, read_aggregate_iterator,
};
use crate::inner_cursor::InnerCursor;
use crate::read_this_object;

/// `RecursiveIteratorIterator::LEAVES_ONLY`.
const LEAVES_ONLY_MODE: i64 = 0;
/// `RecursiveIteratorIterator::SELF_FIRST`.
const SELF_FIRST_MODE: i64 = 1;
/// `RecursiveIteratorIterator::CHILD_FIRST`.
const CHILD_FIRST_MODE: i64 = 2;
/// `RecursiveTreeIterator::BYPASS_CURRENT`.
const BYPASS_CURRENT_FLAG: i64 = 4;
/// `RecursiveTreeIterator::BYPASS_KEY`.
const BYPASS_KEY_FLAG: i64 = 8;

pub(crate) const RECURSIVE_CLASS_ITEMS: &[NativeClass] = &[
    NativeClass {
        class_name: "RecursiveIteratorIterator",
        create_payload: Some(create_recursive_payload),
    },
    NativeClass {
        class_name: "RecursiveTreeIterator",
        create_payload: Some(create_tree_payload),
    },
];

pub(crate) const RECURSIVE_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    (
        "RecursiveIteratorIterator",
        "__construct",
        run_recursive_construct,
    ),
    ("RecursiveIteratorIterator", "rewind", run_recursive_rewind),
    ("RecursiveIteratorIterator", "valid", run_recursive_valid),
    ("RecursiveIteratorIterator", "key", run_recursive_key),
    (
        "RecursiveIteratorIterator",
        "current",
        run_recursive_current,
    ),
    ("RecursiveIteratorIterator", "next", run_recursive_next),
    (
        "RecursiveIteratorIterator",
        "getDepth",
        run_recursive_get_depth,
    ),
    (
        "RecursiveIteratorIterator",
        "getSubIterator",
        run_recursive_get_sub_iterator,
    ),
    (
        "RecursiveIteratorIterator",
        "getInnerIterator",
        run_recursive_get_inner,
    ),
    (
        "RecursiveIteratorIterator",
        "beginIteration",
        run_hook_nothing,
    ),
    (
        "RecursiveIteratorIterator",
        "endIteration",
        run_hook_nothing,
    ),
    (
        "RecursiveIteratorIterator",
        "callHasChildren",
        run_recursive_call_has_child,
    ),
    (
        "RecursiveIteratorIterator",
        "callGetChildren",
        run_recursive_call_get_child,
    ),
    (
        "RecursiveIteratorIterator",
        "beginChildren",
        run_hook_nothing,
    ),
    ("RecursiveIteratorIterator", "endChildren", run_hook_nothing),
    ("RecursiveIteratorIterator", "nextElement", run_hook_nothing),
    (
        "RecursiveIteratorIterator",
        "setMaxDepth",
        run_recursive_set_max_depth,
    ),
    (
        "RecursiveIteratorIterator",
        "getMaxDepth",
        run_recursive_get_max_depth,
    ),
    ("RecursiveTreeIterator", "__construct", run_tree_construct),
    ("RecursiveTreeIterator", "key", run_tree_key),
    ("RecursiveTreeIterator", "current", run_tree_current),
    ("RecursiveTreeIterator", "getPrefix", run_tree_get_prefix),
    ("RecursiveTreeIterator", "setPostfix", run_tree_set_postfix),
    (
        "RecursiveTreeIterator",
        "setPrefixPart",
        run_tree_set_prefix_part,
    ),
    ("RecursiveTreeIterator", "getEntry", run_tree_get_entry),
    ("RecursiveTreeIterator", "getPostfix", run_tree_get_postfix),
];

/// What a level does on the next move (php-src's
/// `RecursiveIteratorState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LevelStep {
    /// Move to the next element.
    MoveNext,
    /// Check whether the current element has children.
    TestChild,
    /// Give the element itself.
    GiveSelf,
    /// Go down into the element's children.
    EnterChild,
    /// Check whether the rewound iterator has an element.
    CheckStart,
}

/// One level's iterator.
struct LevelIterator {
    iterator_object: ObjectHandle,
    inner_cursor: Rc<InnerCursor>,
    level_step: LevelStep,
}

/// Which hooks a subclass overrides.
#[derive(Default, Clone, Copy)]
struct HookOverride {
    has_begin_iteration: bool,
    has_end_iteration: bool,
    has_call_has_child: bool,
    has_call_get_child: bool,
    has_begin_child: bool,
    has_end_child: bool,
    has_next_element: bool,
}

struct RecursiveState {
    /// The levels, from the top; `None` until the constructor ran.
    level_items: Option<Vec<LevelIterator>>,
    iteration_mode: i64,
    recursive_flags: i64,
    max_depth: i64,
    is_in_iteration: bool,
    hook_override: HookOverride,
    /// `RecursiveTreeIterator`'s prefix parts and postfix.
    prefix_part_items: [PhpString; 6],
    postfix_text: PhpString,
}

/// The Rust data of a `RecursiveIteratorIterator` object.
struct RecursivePayload {
    recursive_state: RefCell<RecursiveState>,
}

impl ObjectPayload for RecursivePayload {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        let mut recursive_state = self.recursive_state.borrow_mut();
        let mut owned_items = Vec::new();
        for level_iterator in recursive_state.level_items.take().unwrap_or_default() {
            level_iterator.inner_cursor.invalidate_cursor_value();
            owned_items.push(PhpValue::Object(level_iterator.iterator_object));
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
        let recursive_state = self.recursive_state.borrow();
        let level_iterator = recursive_state.level_items.as_ref()?.last()?;
        Some(level_iterator.iterator_object.clone())
    }

    /// `foreach` goes through php-src's own iterator
    /// (`spl_recursive_it_get_iterator`), which refuses an object whose
    /// constructor didn't run.
    fn create_iteration_payload(
        &self,
        object_handle: &ObjectHandle,
    ) -> Option<Rc<dyn ObjectPayload>> {
        Some(InternalIteratorPayload::create_payload(Box::new(
            RecursiveCursor {
                iterator_object: object_handle.clone(),
            },
        )))
    }
}

/// Iterates a `RecursiveIteratorIterator` through its own methods, which
/// are php-src's iterator functions unless a subclass overrides them.
struct RecursiveCursor {
    iterator_object: ObjectHandle,
}

impl IterationCursor for RecursiveCursor {
    fn rewind_cursor(&mut self, native_context: &mut dyn NativeContext) -> Result<(), NativeError> {
        let is_user_iteration =
            ["rewind", "valid", "key", "current", "next"]
                .iter()
                .any(|method_name| {
                    !native_context.is_internal_method(&self.iterator_object, method_name)
                });
        let is_constructed = self
            .iterator_object
            .get_native_payload()
            .filter(|native_payload| native_payload.as_any().is::<RecursivePayload>())
            .is_some_and(|native_payload| downcast_recursive(&native_payload).is_constructed());
        if !is_user_iteration && !is_constructed {
            return Err(NativeError::create_throw(
                "Error",
                "Object is not initialized",
            ));
        }
        native_context.call_method(&self.iterator_object, "rewind", Vec::new())?;
        Ok(())
    }

    fn is_cursor_valid(
        &mut self,
        native_context: &mut dyn NativeContext,
    ) -> Result<bool, NativeError> {
        let valid_value = native_context.call_method(&self.iterator_object, "valid", Vec::new())?;
        Ok(native_context.convert_to_bool(&valid_value))
    }

    fn read_cursor_value(&mut self, native_context: &mut dyn NativeContext) -> NativeResult {
        native_context.call_method(&self.iterator_object, "current", Vec::new())
    }

    fn read_cursor_key(&mut self, native_context: &mut dyn NativeContext) -> NativeResult {
        native_context.call_method(&self.iterator_object, "key", Vec::new())
    }

    fn move_cursor_forward(
        &mut self,
        native_context: &mut dyn NativeContext,
    ) -> Result<(), NativeError> {
        native_context.call_method(&self.iterator_object, "next", Vec::new())?;
        Ok(())
    }
}

fn make_recursive_payload(prefix_part_items: [PhpString; 6]) -> Rc<dyn ObjectPayload> {
    Rc::new(RecursivePayload {
        recursive_state: RefCell::new(RecursiveState {
            level_items: None,
            iteration_mode: LEAVES_ONLY_MODE,
            recursive_flags: 0,
            max_depth: -1,
            is_in_iteration: false,
            hook_override: HookOverride::default(),
            prefix_part_items,
            postfix_text: PhpString::create_empty(),
        }),
    })
}

fn create_recursive_payload() -> Rc<dyn ObjectPayload> {
    make_recursive_payload(Default::default())
}

fn create_tree_payload() -> Rc<dyn ObjectPayload> {
    make_recursive_payload([
        PhpString::create_empty(),
        PhpString::from("| "),
        PhpString::from("  "),
        PhpString::from("|-"),
        PhpString::from("\\-"),
        PhpString::create_empty(),
    ])
}

/// `$this` and its data.
fn read_this_recursive(
    native_context: &mut dyn NativeContext,
) -> Result<(ObjectHandle, Rc<dyn ObjectPayload>), NativeError> {
    let this_object = read_this_object(native_context)?;
    let native_payload = this_object
        .get_native_payload()
        .filter(|native_payload| native_payload.as_any().is::<RecursivePayload>())
        .ok_or_else(create_invalid_state_error)?;
    Ok((this_object, native_payload))
}

fn downcast_recursive(native_payload: &Rc<dyn ObjectPayload>) -> &RecursivePayload {
    native_payload
        .as_any()
        .downcast_ref::<RecursivePayload>()
        .expect("read_this_recursive keeps only recursive payloads")
}

/// A hook a subclass overrides, called on `$this`; errors as php-src
/// keeps them pending.
fn call_this_hook(
    native_context: &mut dyn NativeContext,
    this_object: &ObjectHandle,
    hook_name: &str,
) -> NativeResult {
    native_context.call_method(this_object, hook_name, Vec::new())
}

impl RecursivePayload {
    fn is_constructed(&self) -> bool {
        self.recursive_state.borrow().level_items.is_some()
    }

    /// The current level (php-src's `object->level`).
    fn read_level(&self) -> usize {
        self.recursive_state
            .borrow()
            .level_items
            .as_ref()
            .map_or(0, |level_items| level_items.len().saturating_sub(1))
    }

    /// The current level's object, cursor and step.
    fn read_top_level(&self) -> Option<(ObjectHandle, Rc<InnerCursor>, LevelStep)> {
        let recursive_state = self.recursive_state.borrow();
        let level_iterator = recursive_state.level_items.as_ref()?.last()?;
        Some((
            level_iterator.iterator_object.clone(),
            level_iterator.inner_cursor.clone(),
            level_iterator.level_step,
        ))
    }

    fn read_level_iterator(&self, level_index: usize) -> Option<(ObjectHandle, Rc<InnerCursor>)> {
        let recursive_state = self.recursive_state.borrow();
        let level_iterator = recursive_state.level_items.as_ref()?.get(level_index)?;
        Some((
            level_iterator.iterator_object.clone(),
            level_iterator.inner_cursor.clone(),
        ))
    }

    fn write_top_step(&self, level_step: LevelStep) {
        if let Some(level_iterator) = self
            .recursive_state
            .borrow_mut()
            .level_items
            .as_mut()
            .and_then(|level_items| level_items.last_mut())
        {
            level_iterator.level_step = level_step;
        }
    }

    fn read_hook_override(&self) -> HookOverride {
        self.recursive_state.borrow().hook_override
    }

    /// The top level's cursor, or the error of an unconstructed object.
    fn read_top_cursor(&self) -> Result<Rc<InnerCursor>, NativeError> {
        self.read_top_level()
            .map(|(_, inner_cursor, _)| inner_cursor)
            .ok_or_else(create_invalid_state_error)
    }

    /// Whether an error from PHP code may be swallowed
    /// (`CATCH_GET_CHILD`, php-src's `spl_can_catch_exception`).
    fn can_catch_error(
        &self,
        native_context: &mut dyn NativeContext,
        native_error: &NativeError,
    ) -> bool {
        self.recursive_state.borrow().recursive_flags & CATCH_GET_CHILD_FLAG != 0
            && native_context.is_catchable_error(native_error)
    }

    /// `spl_recursive_it_valid_ex`: whether any level, from the current
    /// one up, is valid; at the end, `endIteration()`.
    fn check_valid(
        &self,
        native_context: &mut dyn NativeContext,
        this_object: &ObjectHandle,
    ) -> Result<bool, NativeError> {
        if !self.is_constructed() {
            return Ok(false);
        }
        let mut level_index = self.read_level() as isize;
        while level_index >= 0 {
            if let Some((_, inner_cursor)) = self.read_level_iterator(level_index as usize) {
                match inner_cursor.is_cursor_valid(native_context) {
                    Ok(true) => return Ok(true),
                    Ok(false) => {}
                    Err(native_error) => {
                        self.recursive_state.borrow_mut().is_in_iteration = false;
                        return Err(native_error);
                    }
                }
            }
            level_index -= 1;
        }
        let end_result = if self.read_hook_override().has_end_iteration
            && self.recursive_state.borrow().is_in_iteration
        {
            call_this_hook(native_context, this_object, "endIteration").map(|_| ())
        } else {
            Ok(())
        };
        self.recursive_state.borrow_mut().is_in_iteration = false;
        end_result.map(|_| false)
    }

    /// Leaves the current level, if it is still `level_cursor`'s.
    fn pop_level(&self, level_cursor: &Rc<InnerCursor>) {
        let mut recursive_state = self.recursive_state.borrow_mut();
        let Some(level_items) = recursive_state.level_items.as_mut() else {
            return;
        };
        if level_items.len() > 1
            && level_items.last().is_some_and(|level_iterator| {
                Rc::ptr_eq(&level_iterator.inner_cursor, level_cursor)
            })
        {
            let old_level = level_items.pop();
            drop(recursive_state);
            drop(old_level);
        }
    }

    /// `spl_recursive_it_move_forward_ex`: steps the levels until an
    /// element to give or the end.
    fn move_forward(
        &self,
        native_context: &mut dyn NativeContext,
        this_object: &ObjectHandle,
    ) -> Result<(), NativeError> {
        if !self.is_constructed() {
            return Err(create_invalid_state_error());
        }
        let (iteration_mode, max_depth) = {
            let recursive_state = self.recursive_state.borrow();
            (recursive_state.iteration_mode, recursive_state.max_depth)
        };
        let hook_override = self.read_hook_override();
        loop {
            let Some((level_object, level_cursor, level_step)) = self.read_top_level() else {
                return Ok(());
            };
            let level_index = self.read_level();
            // `Some(error)` when the level's iterator ended with an error
            // that is reported after leaving the level.
            let mut end_error = None;
            match level_step {
                LevelStep::MoveNext | LevelStep::CheckStart => {
                    if level_step == LevelStep::MoveNext
                        && let Err(native_error) = level_cursor.move_cursor_forward(native_context)
                        && !self.can_catch_error(native_context, &native_error)
                    {
                        return Err(native_error);
                    }
                    let valid_result = level_cursor.is_cursor_valid(native_context);
                    // `valid()` may have iterated this object itself.
                    let is_reentered = self.read_level() != level_index
                        || self.read_top_level().is_none_or(|(_, top_cursor, _)| {
                            !Rc::ptr_eq(&top_cursor, &level_cursor)
                        });
                    if is_reentered {
                        return valid_result.map(|_| ());
                    }
                    match valid_result {
                        Ok(true) => {
                            self.write_top_step(LevelStep::TestChild);
                            continue;
                        }
                        Ok(false) => {}
                        Err(native_error) => end_error = Some(native_error),
                    }
                }
                LevelStep::TestChild => {
                    let has_result = if hook_override.has_call_has_child {
                        call_this_hook(native_context, this_object, "callHasChildren")
                    } else {
                        native_context.call_method(&level_object, "hasChildren", Vec::new())
                    };
                    let has_child = match has_result {
                        Ok(has_value) => native_context.convert_to_bool(&has_value),
                        Err(native_error) => {
                            if !self.can_catch_error(native_context, &native_error) {
                                self.write_top_step(LevelStep::MoveNext);
                                return Err(native_error);
                            }
                            false
                        }
                    };
                    if has_child {
                        if max_depth == -1 || max_depth > level_index as i64 {
                            match iteration_mode {
                                LEAVES_ONLY_MODE | CHILD_FIRST_MODE => {
                                    self.write_top_step(LevelStep::EnterChild);
                                    continue;
                                }
                                SELF_FIRST_MODE => {
                                    self.write_top_step(LevelStep::GiveSelf);
                                    continue;
                                }
                                _ => {}
                            }
                        } else if iteration_mode == LEAVES_ONLY_MODE {
                            // Not a leaf, and not to be entered.
                            self.write_top_step(LevelStep::MoveNext);
                            continue;
                        }
                    }
                    let next_result = if hook_override.has_next_element {
                        call_this_hook(native_context, this_object, "nextElement").map(|_| ())
                    } else {
                        Ok(())
                    };
                    self.write_top_step(LevelStep::MoveNext);
                    if let Err(native_error) = next_result
                        && !self.can_catch_error(native_context, &native_error)
                    {
                        return Err(native_error);
                    }
                    return Ok(());
                }
                LevelStep::GiveSelf => {
                    let next_result = if hook_override.has_next_element
                        && (iteration_mode == SELF_FIRST_MODE || iteration_mode == CHILD_FIRST_MODE)
                    {
                        call_this_hook(native_context, this_object, "nextElement").map(|_| ())
                    } else {
                        Ok(())
                    };
                    self.write_top_step(if iteration_mode == SELF_FIRST_MODE {
                        LevelStep::EnterChild
                    } else {
                        LevelStep::MoveNext
                    });
                    return next_result;
                }
                LevelStep::EnterChild => {
                    let child_result = if hook_override.has_call_get_child {
                        call_this_hook(native_context, this_object, "callGetChildren")
                    } else {
                        native_context.call_method(&level_object, "getChildren", Vec::new())
                    };
                    let child_value = match child_result {
                        Ok(child_value) => child_value.resolve_reference(),
                        Err(native_error) => {
                            if !self.can_catch_error(native_context, &native_error) {
                                return Err(native_error);
                            }
                            self.write_top_step(LevelStep::MoveNext);
                            continue;
                        }
                    };
                    let child_object = match child_value {
                        PhpValue::Object(child_object)
                            if native_context
                                .is_instance_of(&child_object, "RecursiveIterator") =>
                        {
                            child_object
                        }
                        _ => {
                            return Err(NativeError::create_throw(
                                "UnexpectedValueException",
                                "Objects returned by RecursiveIterator::getChildren() must implement RecursiveIterator",
                            ));
                        }
                    };
                    self.write_top_step(if iteration_mode == CHILD_FIRST_MODE {
                        LevelStep::GiveSelf
                    } else {
                        LevelStep::MoveNext
                    });
                    let child_cursor =
                        InnerCursor::create_cursor(native_context, child_object.clone())?;
                    if let Some(level_items) =
                        self.recursive_state.borrow_mut().level_items.as_mut()
                    {
                        level_items.push(LevelIterator {
                            iterator_object: child_object,
                            inner_cursor: child_cursor.clone(),
                            level_step: LevelStep::CheckStart,
                        });
                    }
                    child_cursor.rewind_cursor(native_context)?;
                    if hook_override.has_begin_child
                        && let Err(native_error) =
                            call_this_hook(native_context, this_object, "beginChildren")
                        && !self.can_catch_error(native_context, &native_error)
                    {
                        return Err(native_error);
                    }
                    continue;
                }
            }
            // No more elements on this level.
            if level_index == 0 {
                return match end_error {
                    Some(native_error) => Err(native_error),
                    None => Ok(()),
                };
            }
            if let Some(native_error) = end_error {
                // php-src's `endChildren()` would be skipped with the
                // error pending, and its check clears a catchable one.
                if !(hook_override.has_end_child
                    && self.can_catch_error(native_context, &native_error))
                {
                    if !hook_override.has_end_child {
                        self.pop_level(&level_cursor);
                    }
                    return Err(native_error);
                }
            } else if hook_override.has_end_child
                && let Err(native_error) =
                    call_this_hook(native_context, this_object, "endChildren")
                && !self.can_catch_error(native_context, &native_error)
            {
                return Err(native_error);
            }
            self.pop_level(&level_cursor);
        }
    }

    /// `spl_recursive_it_rewind_ex`: back to the top level, rewound.
    fn rewind_levels(
        &self,
        native_context: &mut dyn NativeContext,
        this_object: &ObjectHandle,
    ) -> Result<(), NativeError> {
        if !self.is_constructed() {
            return Err(create_invalid_state_error());
        }
        let hook_override = self.read_hook_override();
        let mut pending_error = None;
        while self.read_level() > 0 {
            let old_level = self
                .recursive_state
                .borrow_mut()
                .level_items
                .as_mut()
                .and_then(|level_items| level_items.pop());
            drop(old_level);
            if pending_error.is_none()
                && hook_override.has_end_child
                && let Err(native_error) =
                    call_this_hook(native_context, this_object, "endChildren")
            {
                pending_error = Some(native_error);
            }
        }
        if let Some(level_iterator) = self
            .recursive_state
            .borrow_mut()
            .level_items
            .as_mut()
            .and_then(|level_items| level_items.first_mut())
        {
            level_iterator.level_step = LevelStep::CheckStart;
        }
        if pending_error.is_none()
            && let Some((_, top_cursor, _)) = self.read_top_level()
            && let Err(native_error) = top_cursor.rewind_cursor(native_context)
        {
            pending_error = Some(native_error);
        }
        if pending_error.is_none()
            && hook_override.has_begin_iteration
            && !self.recursive_state.borrow().is_in_iteration
            && let Err(native_error) = call_this_hook(native_context, this_object, "beginIteration")
        {
            pending_error = Some(native_error);
        }
        self.recursive_state.borrow_mut().is_in_iteration = true;
        if let Some(native_error) = pending_error {
            return Err(native_error);
        }
        self.move_forward(native_context, this_object)
    }
}

/// Which hooks the object's class overrides: php-src calls a hook only
/// when it isn't the base class's.
fn find_hook_override(
    native_context: &mut dyn NativeContext,
    this_object: &ObjectHandle,
) -> HookOverride {
    let mut is_overridden =
        |hook_name: &str| !native_context.is_internal_method(this_object, hook_name);
    HookOverride {
        has_begin_iteration: is_overridden("beginIteration"),
        has_end_iteration: is_overridden("endIteration"),
        has_call_has_child: is_overridden("callHasChildren"),
        has_call_get_child: is_overridden("callGetChildren"),
        has_begin_child: is_overridden("beginChildren"),
        has_end_child: is_overridden("endChildren"),
        has_next_element: is_overridden("nextElement"),
    }
}

/// The `Iterator` behind the constructor's argument: an
/// `IteratorAggregate`'s `getIterator()`.
fn resolve_aggregate_argument(
    native_context: &mut dyn NativeContext,
    iterator_object: ObjectHandle,
) -> Result<ObjectHandle, NativeError> {
    if native_context.is_instance_of(&iterator_object, "IteratorAggregate") {
        return read_aggregate_iterator(native_context, &iterator_object);
    }
    Ok(iterator_object)
}

/// The rest of php-src's `spl_recursive_it_it_construct`, once the
/// iterator is known.
fn begin_recursive(
    native_context: &mut dyn NativeContext,
    this_object: &ObjectHandle,
    recursive_payload: &RecursivePayload,
    iterator_object: ObjectHandle,
    iteration_mode: i64,
    recursive_flags: i64,
) -> Result<(), NativeError> {
    if !native_context.is_instance_of(&iterator_object, "RecursiveIterator") {
        return Err(NativeError::create_throw(
            "InvalidArgumentException",
            "An instance of RecursiveIterator or IteratorAggregate creating it is required",
        ));
    }
    let hook_override = find_hook_override(native_context, this_object);
    let old_level_items = {
        let mut recursive_state = recursive_payload.recursive_state.borrow_mut();
        let old_level_items = recursive_state.level_items.take();
        recursive_state.iteration_mode = iteration_mode;
        recursive_state.recursive_flags = recursive_flags;
        recursive_state.max_depth = -1;
        recursive_state.is_in_iteration = false;
        recursive_state.hook_override = hook_override;
        old_level_items
    };
    drop(old_level_items);
    let inner_cursor = InnerCursor::create_cursor(native_context, iterator_object.clone())?;
    recursive_payload.recursive_state.borrow_mut().level_items = Some(vec![LevelIterator {
        iterator_object,
        inner_cursor,
        level_step: LevelStep::CheckStart,
    }]);
    Ok(())
}

fn read_object_parameter(native_context: &dyn NativeContext) -> ObjectHandle {
    match native_context.read_argument(0) {
        PhpValue::Object(object_handle) => object_handle,
        _ => unreachable!("the parameter is declared with a class type"),
    }
}

/// `RecursiveIteratorIterator::__construct(Traversable $iterator, int
/// $mode = LEAVES_ONLY, int $flags = 0)`.
fn run_recursive_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_this_recursive(native_context)?;
    let iteration_mode = native_context.read_int_argument(1);
    let recursive_flags = native_context.read_int_argument(2);
    let argument_object = read_object_parameter(native_context);
    let iterator_object = resolve_aggregate_argument(native_context, argument_object)?;
    begin_recursive(
        native_context,
        &this_object,
        downcast_recursive(&native_payload),
        iterator_object,
        iteration_mode,
        recursive_flags,
    )?;
    Ok(PhpValue::Null)
}

/// `RecursiveTreeIterator::__construct(RecursiveIterator|IteratorAggregate
/// $iterator, int $flags = BYPASS_KEY, int $cachingIteratorFlags =
/// CachingIterator::CATCH_GET_CHILD, int $mode = SELF_FIRST)`: iterates a
/// `RecursiveCachingIterator` over the iterator, for `hasNext()`.
fn run_tree_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_this_recursive(native_context)?;
    let recursive_flags = native_context.read_int_argument(1);
    let caching_flags = native_context.read_int_argument(2);
    let iteration_mode = native_context.read_int_argument(3);
    let argument_object = read_object_parameter(native_context);
    let iterator_object = resolve_aggregate_argument(native_context, argument_object)?;
    let caching_iterator = native_context.create_object(
        "RecursiveCachingIterator",
        vec![
            PhpValue::Object(iterator_object),
            PhpValue::Int(caching_flags),
        ],
    )?;
    begin_recursive(
        native_context,
        &this_object,
        downcast_recursive(&native_payload),
        caching_iterator,
        iteration_mode,
        recursive_flags,
    )?;
    Ok(PhpValue::Null)
}

/// `RecursiveIteratorIterator::rewind()`.
fn run_recursive_rewind(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_this_recursive(native_context)?;
    downcast_recursive(&native_payload).rewind_levels(native_context, &this_object)?;
    Ok(PhpValue::Null)
}

/// `RecursiveIteratorIterator::valid()`.
fn run_recursive_valid(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_this_recursive(native_context)?;
    Ok(PhpValue::Bool(
        downcast_recursive(&native_payload).check_valid(native_context, &this_object)?,
    ))
}

/// `RecursiveIteratorIterator::key()`: the current level's key.
fn run_recursive_key(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_recursive(native_context)?;
    let top_cursor = downcast_recursive(&native_payload).read_top_cursor()?;
    top_cursor.read_cursor_key(native_context)
}

/// `RecursiveIteratorIterator::current()`: the current level's value.
fn run_recursive_current(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_recursive(native_context)?;
    let top_cursor = downcast_recursive(&native_payload).read_top_cursor()?;
    top_cursor.read_cursor_value(native_context)
}

/// `RecursiveIteratorIterator::next()`.
fn run_recursive_next(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_this_recursive(native_context)?;
    downcast_recursive(&native_payload).move_forward(native_context, &this_object)?;
    Ok(PhpValue::Null)
}

/// `RecursiveIteratorIterator::getDepth()`.
fn run_recursive_get_depth(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_recursive(native_context)?;
    Ok(PhpValue::Int(
        downcast_recursive(&native_payload).read_level() as i64,
    ))
}

/// `RecursiveIteratorIterator::getSubIterator(?int $level = null)`.
fn run_recursive_get_sub_iterator(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_recursive(native_context)?;
    let recursive_payload = downcast_recursive(&native_payload);
    let current_level = recursive_payload.read_level() as i64;
    let level_index = match native_context.read_optional_int_argument(0) {
        None => current_level,
        Some(level_index) if level_index < 0 || level_index > current_level => {
            return Ok(PhpValue::Null);
        }
        Some(level_index) => level_index,
    };
    recursive_payload
        .read_level_iterator(level_index as usize)
        .map(|(iterator_object, _)| PhpValue::Object(iterator_object))
        .ok_or_else(create_invalid_state_error)
}

/// `RecursiveIteratorIterator::getInnerIterator()`: the current level's
/// iterator.
fn run_recursive_get_inner(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_recursive(native_context)?;
    downcast_recursive(&native_payload)
        .read_top_level()
        .map(|(iterator_object, _, _)| PhpValue::Object(iterator_object))
        .ok_or_else(create_invalid_state_error)
}

/// The hooks' own bodies, which do nothing.
fn run_hook_nothing(_native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Null)
}

/// `RecursiveIteratorIterator::callHasChildren()`: the current level's
/// `hasChildren()`.
fn run_recursive_call_has_child(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_recursive(native_context)?;
    let Some((level_object, _, _)) = downcast_recursive(&native_payload).read_top_level() else {
        return Ok(PhpValue::Bool(false));
    };
    native_context.call_method(&level_object, "hasChildren", Vec::new())
}

/// `RecursiveIteratorIterator::callGetChildren()`: the current level's
/// `getChildren()`.
fn run_recursive_call_get_child(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_recursive(native_context)?;
    let (level_object, _, _) = downcast_recursive(&native_payload)
        .read_top_level()
        .ok_or_else(create_invalid_state_error)?;
    native_context.call_method(&level_object, "getChildren", Vec::new())
}

/// `RecursiveIteratorIterator::setMaxDepth(int $maxDepth = -1)`.
fn run_recursive_set_max_depth(native_context: &mut dyn NativeContext) -> NativeResult {
    let max_depth = native_context.read_int_argument(0);
    if max_depth < -1 {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "maxDepth",
            "must be greater than or equal to -1",
        ));
    }
    let (_, native_payload) = read_this_recursive(native_context)?;
    downcast_recursive(&native_payload)
        .recursive_state
        .borrow_mut()
        .max_depth = max_depth.min(i64::from(i32::MAX));
    Ok(PhpValue::Null)
}

/// `RecursiveIteratorIterator::getMaxDepth()`: false for any depth.
fn run_recursive_get_max_depth(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_recursive(native_context)?;
    let max_depth = downcast_recursive(&native_payload)
        .recursive_state
        .borrow()
        .max_depth;
    Ok(if max_depth == -1 {
        PhpValue::Bool(false)
    } else {
        PhpValue::Int(max_depth)
    })
}

/// `$this` as a constructed `RecursiveTreeIterator`.
fn read_constructed_tree(
    native_context: &mut dyn NativeContext,
) -> Result<Rc<dyn ObjectPayload>, NativeError> {
    let (_, native_payload) = read_this_recursive(native_context)?;
    if !downcast_recursive(&native_payload).is_constructed() {
        return Err(create_invalid_state_error());
    }
    Ok(native_payload)
}

impl RecursivePayload {
    /// The tree drawing in front of the current element (php-src's
    /// `spl_recursive_tree_iterator_get_prefix`): each level's iterator's
    /// `hasNext()` picks a part.
    fn build_tree_prefix(
        &self,
        native_context: &mut dyn NativeContext,
    ) -> Result<PhpString, NativeError> {
        let prefix_part_items = self.recursive_state.borrow().prefix_part_items.clone();
        let mut prefix_text = prefix_part_items[0].clone();
        let current_level = self.read_level();
        for level_index in 0..=current_level {
            let Some((level_object, _)) = self.read_level_iterator(level_index) else {
                break;
            };
            let has_next = native_context.call_method(&level_object, "hasNext", Vec::new())?;
            let is_last_level = level_index == current_level;
            let part_index = match (is_last_level, matches!(has_next, PhpValue::Bool(true))) {
                (false, true) => 1,
                (false, false) => 2,
                (true, true) => 3,
                (true, false) => 4,
            };
            prefix_text.append_byte_slice(prefix_part_items[part_index].get_byte_slice());
        }
        prefix_text.append_byte_slice(prefix_part_items[5].get_byte_slice());
        Ok(prefix_text)
    }

    /// The current value as a string (`Array` for an array, without a
    /// warning).
    fn build_tree_entry(
        &self,
        native_context: &mut dyn NativeContext,
    ) -> Result<PhpString, NativeError> {
        let top_cursor = self.read_top_cursor()?;
        match top_cursor.read_cursor_value(native_context)? {
            PhpValue::Array(_) => Ok(PhpString::from("Array")),
            current_value => native_context.convert_to_string(&current_value),
        }
    }

    fn read_postfix(&self) -> PhpString {
        self.recursive_state.borrow().postfix_text.clone()
    }

    fn read_recursive_flags(&self) -> i64 {
        self.recursive_state.borrow().recursive_flags
    }
}

/// `prefix . text . postfix`.
fn join_tree_text(
    prefix_text: PhpString,
    middle_text: &PhpString,
    postfix_text: &PhpString,
) -> PhpValue {
    let mut joined_text = prefix_text;
    joined_text.append_byte_slice(middle_text.get_byte_slice());
    joined_text.append_byte_slice(postfix_text.get_byte_slice());
    PhpValue::String(joined_text)
}

/// `RecursiveTreeIterator::current()`: the entry with its prefix and
/// postfix, or the value itself with `BYPASS_CURRENT`.
fn run_tree_current(native_context: &mut dyn NativeContext) -> NativeResult {
    let native_payload = read_constructed_tree(native_context)?;
    let recursive_payload = downcast_recursive(&native_payload);
    if recursive_payload.read_recursive_flags() & BYPASS_CURRENT_FLAG != 0 {
        let top_cursor = recursive_payload.read_top_cursor()?;
        return top_cursor.read_cursor_value(native_context);
    }
    let entry_text = recursive_payload.build_tree_entry(native_context)?;
    let prefix_text = recursive_payload.build_tree_prefix(native_context)?;
    Ok(join_tree_text(
        prefix_text,
        &entry_text,
        &recursive_payload.read_postfix(),
    ))
}

/// `RecursiveTreeIterator::key()`: the key with its prefix and postfix,
/// or the key itself with `BYPASS_KEY`.
fn run_tree_key(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_this_recursive(native_context)?;
    let recursive_payload = downcast_recursive(&native_payload);
    let top_cursor = recursive_payload.read_top_cursor()?;
    let key_value = top_cursor.read_cursor_key(native_context)?;
    if recursive_payload.read_recursive_flags() & BYPASS_KEY_FLAG != 0 {
        return Ok(key_value);
    }
    let key_text = native_context.convert_to_string(&key_value)?;
    let prefix_text = recursive_payload.build_tree_prefix(native_context)?;
    Ok(join_tree_text(
        prefix_text,
        &key_text,
        &recursive_payload.read_postfix(),
    ))
}

/// `RecursiveTreeIterator::getPrefix()`.
fn run_tree_get_prefix(native_context: &mut dyn NativeContext) -> NativeResult {
    let native_payload = read_constructed_tree(native_context)?;
    Ok(PhpValue::String(
        downcast_recursive(&native_payload).build_tree_prefix(native_context)?,
    ))
}

/// `RecursiveTreeIterator::getEntry()`.
fn run_tree_get_entry(native_context: &mut dyn NativeContext) -> NativeResult {
    let native_payload = read_constructed_tree(native_context)?;
    Ok(PhpValue::String(
        downcast_recursive(&native_payload).build_tree_entry(native_context)?,
    ))
}

/// `RecursiveTreeIterator::getPostfix()`.
fn run_tree_get_postfix(native_context: &mut dyn NativeContext) -> NativeResult {
    let native_payload = read_constructed_tree(native_context)?;
    Ok(PhpValue::String(
        downcast_recursive(&native_payload).read_postfix(),
    ))
}

/// `RecursiveTreeIterator::setPostfix(string $postfix)`.
fn run_tree_set_postfix(native_context: &mut dyn NativeContext) -> NativeResult {
    let postfix_text = native_context.read_string_argument(0);
    let (_, native_payload) = read_this_recursive(native_context)?;
    downcast_recursive(&native_payload)
        .recursive_state
        .borrow_mut()
        .postfix_text = postfix_text;
    Ok(PhpValue::Null)
}

/// `RecursiveTreeIterator::setPrefixPart(int $part, string $value)`.
fn run_tree_set_prefix_part(native_context: &mut dyn NativeContext) -> NativeResult {
    let part_index = native_context.read_int_argument(0);
    let part_text = native_context.read_string_argument(1);
    if !(0..=5).contains(&part_index) {
        return Err(native_context.create_argument_error(
            "ValueError",
            1,
            "part",
            "must be a RecursiveTreeIterator::PREFIX_* constant",
        ));
    }
    let (_, native_payload) = read_this_recursive(native_context)?;
    downcast_recursive(&native_payload)
        .recursive_state
        .borrow_mut()
        .prefix_part_items[part_index as usize] = part_text;
    Ok(PhpValue::Null)
}
