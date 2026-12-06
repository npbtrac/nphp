//! Fibers.
//!
//! A fiber runs its function as a nested call, like a generator. Since
//! the VM's frames are plain values on its own stack, suspending needs no
//! stack switching: `Fiber::suspend()` stops the run, and the frames above
//! the fiber's base (the fiber's function and everything it called) move
//! into the `Fiber` object. Resuming puts them back on the stack.
//!
//! The one limit: a fiber can't be suspended from inside a call the VM
//! makes in the middle of an instruction (a magic method, a callback a
//! built-in calls), since that call's caller lives on the Rust stack.
//!
//! A fiber started or resumed from inside another one runs as a call
//! nested in that one's run, so nested fibers use native stack. When
//! little is left, the fiber runs on a new stack segment (php-src gives
//! each fiber its own C stack), and nesting deeper than
//! [`MAX_FIBER_NESTING_DEPTH`] throws PHP's call stack size `Error`, so no
//! script can overflow the stack.
//!
//! Like php-src, a started fiber holds a VM stack page of
//! [`FIBER_VM_STACK_SIZE`] bytes until it ends, which counts in
//! `memory_get_usage()` (and so against `memory_limit`); its native stack
//! doesn't (php-src maps fiber stacks outside its memory manager).

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use nphp_compiler::bytecode::Instruction;
use nphp_runtime::php_object::ObjectPayload;
use nphp_runtime::{ObjectHandle, PhpString, PhpValue};

use super::exception_operation::TraceEntry;
use super::{CallFrame, CallStart, PendingCall, RaisedError, RunStop, ScriptRunner, TraceArgument};
use crate::builtin_registry::BuiltinFunction;
use crate::value_operation::ThrownError;

/// php-src's `ZEND_FIBER_VM_STACK_SIZE` (1024 zvals): the VM stack page
/// a fiber allocates when it starts and frees when it ends.
const FIBER_VM_STACK_SIZE: usize = 1024 * 16;

/// php-src's `ZEND_FIBER_DEFAULT_C_STACK_SIZE` on 64-bit systems.
const DEFAULT_FIBER_STACK_SIZE: usize = 4096 * 512;

/// With less native stack than this left, a fiber runs on a new segment.
const FIBER_STACK_RED_ZONE: usize = 1024 * 1024;

/// The size of a new native stack segment for fibers (reserved, and
/// committed only as it is used).
const FIBER_STACK_SEGMENT_SIZE: usize = 16 * 1024 * 1024;

/// The most fibers that may run nested in each other. php-src has no such
/// limit, but its 16 KiB per fiber reach the default `memory_limit` long
/// before this.
const MAX_FIBER_NESTING_DEPTH: usize = 10_000;

/// Where a fiber is in its life.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FiberPhase {
    Created,
    Running,
    Suspended,
    Returned,
    Threw,
}

struct FiberState {
    phase: FiberPhase,
    callable_value: PhpValue,
    /// While suspended: its frames, the base one first (boxed, as on
    /// the engine's call stack).
    #[allow(clippy::vec_box)]
    suspended_frame_items: Vec<Box<CallFrame>>,
    return_value: PhpValue,
    /// While suspended: the arguments of its `Fiber::suspend()` call.
    suspend_argument_items: Vec<PhpValue>,
    /// From its start to its end: the memory php-src's VM stack page
    /// takes (see [`FIBER_VM_STACK_SIZE`]); never read.
    vm_stack_page: Vec<u8>,
}

/// The `Fiber` object's payload.
pub(super) struct FiberData {
    state: RefCell<FiberState>,
}

impl ObjectPayload for FiberData {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        let mut fiber_state = self.state.borrow_mut();
        let mut owned_items = vec![
            std::mem::take(&mut fiber_state.callable_value),
            std::mem::take(&mut fiber_state.return_value),
        ];
        for mut call_frame in fiber_state.suspended_frame_items.drain(..) {
            owned_items.extend(call_frame.variable_slot_items.drain(..).flatten());
            owned_items.append(&mut call_frame.temporary_slot_items);
            if let Some(this_object) = call_frame.this_object.take() {
                owned_items.push(PhpValue::Object(this_object));
            }
        }
        owned_items
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    /// Its function, return value, the arguments of the `Fiber::suspend()`
    /// it waits in, and what its suspended frames hold (php-src's
    /// `zend_fiber_object_gc`), so a suspended fiber that captured the
    /// object holding it is collected. A running fiber's frames are on the
    /// engine's stack and keep what they hold alive.
    fn visit_held_values(
        &self,
        value_visitor: &mut dyn FnMut(nphp_runtime::php_object::HeldValue<'_>),
    ) -> bool {
        use nphp_runtime::php_object::HeldValue;
        let Ok(fiber_state) = self.state.try_borrow() else {
            return false;
        };
        value_visitor(HeldValue::Value(&fiber_state.callable_value));
        value_visitor(HeldValue::Value(&fiber_state.return_value));
        for suspend_argument in &fiber_state.suspend_argument_items {
            value_visitor(HeldValue::Value(suspend_argument));
        }
        for call_frame in &fiber_state.suspended_frame_items {
            call_frame.visit_held_frame_values(value_visitor);
        }
        true
    }
}

/// A fiber running now.
pub(super) struct FiberContext {
    fiber_object: ObjectHandle,
    /// `nested_run_depth` while its frames run directly.
    run_depth: u32,
    /// The index of its base frame in `frame_items`.
    frame_base: usize,
}

fn read_fiber_data(object_handle: &ObjectHandle) -> Option<Rc<dyn ObjectPayload>> {
    object_handle
        .get_native_payload()
        .filter(|native_payload| native_payload.as_any().is::<FiberData>())
}

fn downcast_fiber(native_payload: &Rc<dyn ObjectPayload>) -> &FiberData {
    native_payload
        .as_any()
        .downcast_ref::<FiberData>()
        .expect("checked by read_fiber_data")
}

impl ScriptRunner<'_> {
    /// Whether an object is a fiber.
    pub(super) fn is_fiber_object(object_handle: &ObjectHandle) -> bool {
        read_fiber_data(object_handle).is_some()
    }

    /// `Fiber`'s methods.
    pub(super) fn call_fiber_method(
        &mut self,
        builtin_function: BuiltinFunction,
        pending_call: &PendingCall,
        caller_frame: Option<&mut CallFrame>,
        call_line: u32,
    ) -> Result<PhpValue, RaisedError> {
        let argument_items: Vec<PhpValue> = pending_call
            .positional_items
            .iter()
            .map(PhpValue::resolve_reference)
            .collect();
        let make_fiber_error = |error_message: &str| -> RaisedError {
            ThrownError::create_error("FiberError", error_message.to_string()).into()
        };
        match builtin_function {
            BuiltinFunction::FiberSuspend => {
                let Some(fiber_context) = self.fiber_context_items.last() else {
                    return Err(make_fiber_error("Cannot suspend outside of a fiber"));
                };
                if fiber_context.run_depth != self.nested_run_depth {
                    return Err(RaisedError::from_stop(RunStop::Unsupported(format!(
                        "nphp: not supported yet: Fiber::suspend() inside a call the engine makes (a magic method or a callback) in {} on line {call_line}",
                        self.active_unit_path
                    ))));
                }
                if let Some(fiber_payload) = read_fiber_data(&fiber_context.fiber_object) {
                    downcast_fiber(&fiber_payload)
                        .state
                        .borrow_mut()
                        .suspend_argument_items = argument_items.clone();
                }
                let transfer_value = argument_items.into_iter().next().unwrap_or_default();
                return Err(RaisedError::from_stop(RunStop::FiberSuspended(
                    transfer_value,
                )));
            }
            BuiltinFunction::FiberGetCurrent => {
                return Ok(self
                    .fiber_context_items
                    .last()
                    .map(|fiber_context| PhpValue::Object(fiber_context.fiber_object.clone()))
                    .unwrap_or_default());
            }
            _ => {}
        }
        let fiber_object = pending_call
            .method_context
            .as_ref()
            .and_then(|method_context| method_context.this_object.clone())
            .expect("a fiber method runs on a fiber");
        if builtin_function == BuiltinFunction::FiberConstruct {
            let callable_value = argument_items.into_iter().next().unwrap_or_default();
            if !self.check_callable_value(&callable_value) {
                return Err(ThrownError::create_error(
                    "TypeError",
                    "Fiber::__construct(): Argument #1 ($callback) must be a valid callback",
                )
                .into());
            }
            fiber_object.set_native_payload(Rc::new(FiberData {
                state: RefCell::new(FiberState {
                    phase: FiberPhase::Created,
                    callable_value,
                    suspended_frame_items: Vec::new(),
                    return_value: PhpValue::Null,
                    suspend_argument_items: Vec::new(),
                    vm_stack_page: Vec::new(),
                }),
            }));
            return Ok(PhpValue::Null);
        }
        let Some(fiber_payload) = read_fiber_data(&fiber_object) else {
            return Err(make_fiber_error(
                "Cannot operate on a fiber that has not been constructed",
            ));
        };
        let phase = downcast_fiber(&fiber_payload).state.borrow().phase;
        let method_name = match builtin_function {
            BuiltinFunction::FiberStart => "start",
            BuiltinFunction::FiberResume => "resume",
            BuiltinFunction::FiberThrow => "throw",
            _ => "",
        };
        let mut resume_entry = TraceEntry::create_builtin(
            self.active_unit_path.clone(),
            call_line,
            &format!("Fiber::{method_name}"),
            argument_items
                .iter()
                .map(|argument_value| TraceArgument::create_positional(argument_value.clone()))
                .collect(),
        );
        resume_entry.call_type = Some("->");
        match builtin_function {
            BuiltinFunction::FiberStart => {
                if phase != FiberPhase::Created {
                    return Err(make_fiber_error(
                        "Cannot start a fiber that has already been started",
                    ));
                }
                self.check_fiber_nesting()?;
                downcast_fiber(&fiber_payload)
                    .state
                    .borrow_mut()
                    .vm_stack_page = Vec::with_capacity(FIBER_VM_STACK_SIZE);
                let callable_value = downcast_fiber(&fiber_payload)
                    .state
                    .borrow()
                    .callable_value
                    .clone();
                let Some(caller_frame) = caller_frame else {
                    return Ok(PhpValue::Null);
                };
                let scope_frame = self.create_placeholder_frame(caller_frame);
                let mut fiber_call = self.resolve_callable(&scope_frame, &callable_value)?;
                fiber_call.positional_items = argument_items;
                let caller_path = caller_frame.function_handle.unit_path.clone();
                let is_strict = caller_frame.function_handle.get_function().is_strict;
                let fiber_frame = match self.prepare_call(
                    super::CallerInfo {
                        caller_path,
                        is_caller_strict: is_strict,
                        is_internal_caller: false,
                    },
                    fiber_call,
                    None,
                    call_line,
                    None,
                )? {
                    CallStart::Value(Some(return_value)) => {
                        let mut fiber_state = downcast_fiber(&fiber_payload).state.borrow_mut();
                        fiber_state.phase = FiberPhase::Returned;
                        fiber_state.return_value = return_value;
                        fiber_state.vm_stack_page = Vec::new();
                        return Ok(PhpValue::Null);
                    }
                    CallStart::Value(None) => {
                        return Err(RaisedError::from_stop(RunStop::OutputClosed));
                    }
                    CallStart::Frame(fiber_frame) => *fiber_frame,
                    CallStart::FrameWithError(fiber_frame, raised_error, error_line) => {
                        let mut fiber_state = downcast_fiber(&fiber_payload).state.borrow_mut();
                        fiber_state.phase = FiberPhase::Threw;
                        fiber_state.vm_stack_page = Vec::new();
                        drop(fiber_state);
                        let thrown_object = self.create_error_object(
                            &raised_error.thrown_error,
                            raised_error
                                .builtin_trace_entry
                                .map(|trace_entry| *trace_entry),
                            &fiber_frame,
                            error_line,
                        );
                        return Err(RaisedError::from_object(thrown_object));
                    }
                };
                self.run_fiber(
                    &fiber_object,
                    caller_frame,
                    vec![Box::new(fiber_frame)],
                    None,
                    resume_entry,
                )
            }
            BuiltinFunction::FiberResume | BuiltinFunction::FiberThrow => {
                if phase != FiberPhase::Suspended {
                    return Err(make_fiber_error(
                        "Cannot resume a fiber that is not suspended",
                    ));
                }
                self.check_fiber_nesting()?;
                let Some(caller_frame) = caller_frame else {
                    return Ok(PhpValue::Null);
                };
                let mut frame_items = std::mem::take(
                    &mut downcast_fiber(&fiber_payload)
                        .state
                        .borrow_mut()
                        .suspended_frame_items,
                );
                let thrown_object = if builtin_function == BuiltinFunction::FiberThrow {
                    match argument_items.into_iter().next() {
                        Some(PhpValue::Object(thrown_object)) => Some(thrown_object),
                        _ => {
                            downcast_fiber(&fiber_payload)
                                .state
                                .borrow_mut()
                                .suspended_frame_items = frame_items;
                            return Err(ThrownError::create_error(
                                "TypeError",
                                "Fiber::throw(): Argument #1 ($exception) must be of type Throwable",
                            )
                            .into());
                        }
                    }
                } else {
                    // The value is the result of the `Fiber::suspend()` call.
                    let sent_value = argument_items.into_iter().next().unwrap_or_default();
                    if let Some(top_frame) = frame_items.last_mut() {
                        set_suspend_result(top_frame, sent_value);
                    }
                    None
                };
                self.run_fiber(
                    &fiber_object,
                    caller_frame,
                    frame_items,
                    thrown_object,
                    resume_entry,
                )
            }
            BuiltinFunction::FiberGetReturn => {
                let fiber_state = downcast_fiber(&fiber_payload).state.borrow();
                match fiber_state.phase {
                    FiberPhase::Returned => Ok(fiber_state.return_value.clone()),
                    FiberPhase::Threw => Err(make_fiber_error(
                        "Cannot get fiber return value: The fiber threw an exception",
                    )),
                    FiberPhase::Created => Err(make_fiber_error(
                        "Cannot get fiber return value: The fiber has not been started",
                    )),
                    _ => Err(make_fiber_error(
                        "Cannot get fiber return value: The fiber has not returned",
                    )),
                }
            }
            BuiltinFunction::FiberIsStarted => Ok(PhpValue::Bool(phase != FiberPhase::Created)),
            BuiltinFunction::FiberIsSuspended => Ok(PhpValue::Bool(phase == FiberPhase::Suspended)),
            BuiltinFunction::FiberIsRunning => Ok(PhpValue::Bool(phase == FiberPhase::Running)),
            BuiltinFunction::FiberIsTerminated => Ok(PhpValue::Bool(matches!(
                phase,
                FiberPhase::Returned | FiberPhase::Threw
            ))),
            other_function => unreachable!("not a fiber method: {other_function:?}"),
        }
    }

    /// Runs a fiber's frames until it suspends, returns or throws. Returns
    /// the value passed to `Fiber::suspend()` (null when it ends).
    #[allow(clippy::vec_box)]
    fn run_fiber(
        &mut self,
        fiber_object: &ObjectHandle,
        caller_frame: &mut CallFrame,
        mut frame_items: Vec<Box<CallFrame>>,
        thrown_object: Option<ObjectHandle>,
        resume_entry: TraceEntry,
    ) -> Result<PhpValue, RaisedError> {
        let fiber_payload = read_fiber_data(fiber_object).expect("a fiber");
        downcast_fiber(&fiber_payload).state.borrow_mut().phase = FiberPhase::Running;
        // The caller goes on the stack below the fiber's frames.
        let placeholder_frame = self.create_placeholder_frame(caller_frame);
        let saved_frame = std::mem::replace(caller_frame, placeholder_frame);
        self.frame_items.push(Box::new(saved_frame));
        let frame_base = self.frame_items.len();
        if let Some(base_frame) = frame_items.first_mut() {
            base_frame.is_call_boundary = true;
            base_frame.resume_trace_entry = Some(resume_entry);
            base_frame.call_line = caller_frame.call_line;
        }
        let silence_base = self.engine_state.silence_stack.len();
        for call_frame in &mut frame_items {
            call_frame.silence_base = silence_base;
        }
        self.nested_run_depth += 1;
        self.fiber_context_items.push(FiberContext {
            fiber_object: fiber_object.clone(),
            run_depth: self.nested_run_depth,
            frame_base,
        });
        let run_stop = run_on_fiber_stack(|| match thrown_object {
            Some(thrown_object) => {
                let top_frame = frame_items.pop().expect("a suspended fiber has frames");
                self.frame_items.extend(frame_items);
                let throw_index = top_frame.instruction_index.saturating_sub(1);
                match self.unwind_exception(top_frame, thrown_object, throw_index) {
                    Some(run_stop) => run_stop,
                    None => self.run_frame_stack(),
                }
            }
            None => {
                self.frame_items.extend(frame_items);
                self.run_frame_stack()
            }
        });
        self.fiber_context_items.pop();
        self.nested_run_depth -= 1;
        let restore_caller = |runner: &mut Self, caller_frame: &mut CallFrame| {
            *caller_frame = *runner.frame_items.pop().expect("the caller's frame");
            runner.active_unit_path = caller_frame.function_handle.unit_path.clone();
        };
        let mut fiber_state = downcast_fiber(&fiber_payload).state.borrow_mut();
        match run_stop {
            RunStop::FiberSuspended(transfer_value) => {
                fiber_state.suspended_frame_items = self.frame_items.split_off(frame_base);
                fiber_state.phase = FiberPhase::Suspended;
                drop(fiber_state);
                restore_caller(self, caller_frame);
                Ok(transfer_value)
            }
            RunStop::BoundaryReturned(return_value) => {
                fiber_state.phase = FiberPhase::Returned;
                fiber_state.return_value = return_value;
                fiber_state.vm_stack_page = Vec::new();
                drop(fiber_state);
                restore_caller(self, caller_frame);
                Ok(PhpValue::Null)
            }
            RunStop::BoundaryThrown(thrown_object) => {
                fiber_state.phase = FiberPhase::Threw;
                fiber_state.vm_stack_page = Vec::new();
                drop(fiber_state);
                restore_caller(self, caller_frame);
                Err(RaisedError::from_object(thrown_object))
            }
            other_stop => {
                fiber_state.phase = FiberPhase::Threw;
                fiber_state.vm_stack_page = Vec::new();
                Err(RaisedError::from_stop(other_stop))
            }
        }
    }

    /// PHP's call stack size `Error` when one more fiber would run nested
    /// deeper than [`MAX_FIBER_NESTING_DEPTH`].
    fn check_fiber_nesting(&self) -> Result<(), RaisedError> {
        if self.fiber_context_items.len() < MAX_FIBER_NESTING_DEPTH {
            return Ok(());
        }
        // The C stacks php-src would have given that many fibers.
        let stack_size = MAX_FIBER_NESTING_DEPTH * DEFAULT_FIBER_STACK_SIZE;
        Err(
            ThrownError::create_error("Error", nphp_ext_api::describe_stack_error(stack_size))
                .into(),
        )
    }

    /// Destroys a fiber: a suspended one is unwound first, which runs the
    /// `finally` blocks of its frames (php-src's "graceful exit", which no
    /// `catch` can catch).
    pub(super) fn destroy_fiber(&mut self, fiber_object: &ObjectHandle) -> Result<(), RaisedError> {
        let Some(fiber_payload) = read_fiber_data(fiber_object) else {
            return Ok(());
        };
        let mut fiber_state = downcast_fiber(&fiber_payload).state.borrow_mut();
        if fiber_state.phase != FiberPhase::Suspended {
            return Ok(());
        }
        fiber_state.phase = FiberPhase::Threw;
        fiber_state.vm_stack_page = Vec::new();
        let mut frame_items = std::mem::take(&mut fiber_state.suspended_frame_items);
        drop(fiber_state);
        let Some(mut top_frame) = frame_items.pop() else {
            return Ok(());
        };
        if let Some(base_frame) = frame_items.first_mut() {
            base_frame.is_call_boundary = true;
        } else {
            top_frame.is_call_boundary = true;
        }
        let exit_object = ObjectHandle::create_object(PhpString::from("FiberError"), false);
        self.graceful_exit_id = Some(exit_object.get_object_id());
        let frame_base = self.frame_items.len();
        self.frame_items.extend(frame_items);
        self.nested_run_depth += 1;
        let throw_index = top_frame.instruction_index.saturating_sub(1);
        let run_stop = run_on_fiber_stack(|| {
            match self.unwind_exception(top_frame, exit_object, throw_index) {
                Some(run_stop) => run_stop,
                None => self.run_frame_stack(),
            }
        });
        self.nested_run_depth -= 1;
        self.graceful_exit_id = None;
        self.frame_items.truncate(frame_base);
        match run_stop {
            RunStop::BoundaryThrown(_) | RunStop::BoundaryReturned(_) => Ok(()),
            RunStop::FiberSuspended(_) => Err(ThrownError::create_error(
                "FiberError",
                "Cannot suspend in a force-closed fiber",
            )
            .into()),
            other_stop => Err(RaisedError::from_stop(other_stop)),
        }
    }
}

/// Runs a fiber's frames: on the current native stack, or on a new
/// segment when little of it is left.
fn run_on_fiber_stack<ResultType>(run_callback: impl FnOnce() -> ResultType) -> ResultType {
    match nphp_ext_api::read_remaining_stack() {
        Some(remaining_size) if remaining_size >= FIBER_STACK_RED_ZONE => run_callback(),
        _ => stacker::grow(FIBER_STACK_SEGMENT_SIZE, run_callback),
    }
}

/// Which built-ins this module runs.
pub(super) fn is_fiber_function(builtin_function: BuiltinFunction) -> bool {
    matches!(
        builtin_function,
        BuiltinFunction::FiberConstruct
            | BuiltinFunction::FiberStart
            | BuiltinFunction::FiberResume
            | BuiltinFunction::FiberThrow
            | BuiltinFunction::FiberGetReturn
            | BuiltinFunction::FiberIsStarted
            | BuiltinFunction::FiberIsSuspended
            | BuiltinFunction::FiberIsRunning
            | BuiltinFunction::FiberIsTerminated
            | BuiltinFunction::FiberSuspend
            | BuiltinFunction::FiberGetCurrent
    )
}

/// The value a fiber is resumed with is the result of the
/// `Fiber::suspend()` call it stopped at (the instruction before its
/// current one).
fn set_suspend_result(top_frame: &mut CallFrame, sent_value: PhpValue) {
    let Some(previous_index) = top_frame.instruction_index.checked_sub(1) else {
        return;
    };
    if let Instruction::DoCall {
        result_slot: Some(result_slot),
    } = top_frame.function_handle.get_function().instruction_items[previous_index]
    {
        top_frame.temporary_slot_items[result_slot as usize] = sent_value;
    }
}

/// Where a fiber is, as reflection sees it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FiberStage {
    NotStarted,
    RunningNow,
    SuspendedNow,
    Terminated,
}

/// Runs `reader` on a fiber's stage, its callable and (while suspended)
/// its frames, the base one first (`None` for another object).
pub(super) fn read_fiber_view<ResultType>(
    object_handle: &ObjectHandle,
    reader: impl FnOnce(FiberStage, &PhpValue, &[Box<CallFrame>]) -> ResultType,
) -> Option<ResultType> {
    read_fiber_state(object_handle, |fiber_state| {
        let fiber_stage = match fiber_state.phase {
            FiberPhase::Created => FiberStage::NotStarted,
            FiberPhase::Running => FiberStage::RunningNow,
            FiberPhase::Suspended => FiberStage::SuspendedNow,
            FiberPhase::Returned | FiberPhase::Threw => FiberStage::Terminated,
        };
        reader(
            fiber_stage,
            &fiber_state.callable_value,
            &fiber_state.suspended_frame_items,
        )
    })
}

/// The arguments of a suspended fiber's `Fiber::suspend()` call.
pub(super) fn read_suspend_arguments(object_handle: &ObjectHandle) -> Vec<PhpValue> {
    read_fiber_state(object_handle, |fiber_state| {
        fiber_state.suspend_argument_items.clone()
    })
    .unwrap_or_default()
}

fn read_fiber_state<ResultType>(
    object_handle: &ObjectHandle,
    reader: impl FnOnce(&FiberState) -> ResultType,
) -> Option<ResultType> {
    let fiber_payload = read_fiber_data(object_handle)?;
    let fiber_state = downcast_fiber(&fiber_payload).state.borrow();
    Some(reader(&fiber_state))
}

/// Where a running fiber's frames are in `frame_items`: from its base
/// frame to the frame that runs the next fiber (`None` when it isn't
/// running), and whether it is the innermost running fiber.
pub(super) fn find_fiber_frame_range(
    fiber_context_items: &[FiberContext],
    frame_count: usize,
    fiber_object: &ObjectHandle,
) -> Option<(std::ops::Range<usize>, bool)> {
    let context_index = fiber_context_items
        .iter()
        .position(|fiber_context| fiber_context.fiber_object.is_same_object(fiber_object))?;
    let frame_base = fiber_context_items[context_index].frame_base;
    match fiber_context_items.get(context_index + 1) {
        // Up to the frame that started or resumed the next fiber.
        Some(next_context) => Some((frame_base..next_context.frame_base, false)),
        None => Some((frame_base..frame_count, true)),
    }
}

/// The fiber started or resumed from a running fiber's top frame, when
/// it isn't the innermost one.
pub(super) fn find_next_fiber(
    fiber_context_items: &[FiberContext],
    fiber_object: &ObjectHandle,
) -> Option<(ObjectHandle, usize)> {
    let context_index = fiber_context_items
        .iter()
        .position(|fiber_context| fiber_context.fiber_object.is_same_object(fiber_object))?;
    fiber_context_items
        .get(context_index + 1)
        .map(|next_context| (next_context.fiber_object.clone(), next_context.frame_base))
}
