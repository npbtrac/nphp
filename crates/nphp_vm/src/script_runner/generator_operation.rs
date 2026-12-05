//! Generators.
//!
//! Calling a function that uses `yield` binds its arguments into a frame
//! but doesn't run it: the frame goes into a new `Generator` object. Each
//! time the generator is resumed (`current()`, `next()`, `send()`,
//! `foreach`, ...), the frame runs as a nested call until a `yield` stops
//! it: the frame then goes back into the object with the key and value it
//! yielded. Frames are plain values here, so a generator needs no stack
//! switching.
//!
//! `yield from` delegates to an array, an iterator or another generator:
//! while the delegate has values, resuming the generator advances the
//! delegate instead of running the frame. A chain of generators that
//! delegate to each other is resumed in a loop, never with nested calls
//! (see `resume_generator`), so chains of any depth work.

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use nphp_compiler::bytecode::Instruction;
use nphp_runtime::php_object::ObjectPayload;
use nphp_runtime::{ArrayKey, ObjectHandle, PhpArray, PhpString, PhpValue};

use super::class_registry::RuntimeClass;
use super::exception_operation::TraceEntry;
use super::{CallFrame, FunctionHandle, RaisedError, RunStop, ScriptRunner, TraceArgument};
use crate::builtin_registry::BuiltinFunction;
use crate::value_operation::ThrownError;

/// Where a generator is in its life.
#[derive(Clone, Copy, PartialEq, Eq)]
enum GeneratorPhase {
    /// Created; the body hasn't started.
    Created,
    /// Stopped at a `yield`.
    Suspended,
    /// Its body is running.
    Running,
    /// It returned or threw.
    Finished,
}

/// What `yield from` reads from.
enum GeneratorDelegate {
    Array {
        array_value: PhpArray,
        next_position: usize,
    },
    /// Another generator; once started, resuming the outer one resumes it.
    Generator {
        inner_object: ObjectHandle,
        is_started: bool,
    },
    /// An `Iterator` (an `IteratorAggregate` is turned into one first).
    Iterator {
        iterator_object: ObjectHandle,
        is_started: bool,
    },
}

struct GeneratorState {
    phase: GeneratorPhase,
    suspended_frame: Option<Box<CallFrame>>,
    current_key: PhpValue,
    current_value: PhpValue,
    /// The largest integer key so far: an automatic key is the next one.
    largest_int_key: i64,
    return_value: Option<PhpValue>,
    delegate: Option<GeneratorDelegate>,
    /// Still at its first `yield` (it can be rewound).
    is_at_first_yield: bool,
    /// The function's name, which `var_dump` shows.
    function_label: String,
    /// While its body runs: the index of its frame in `frame_items` (or
    /// the running frame itself when that is the length), for reflection.
    running_depth: Option<usize>,
    /// While it runs a `yield from` generator: that generator.
    running_inner: Option<ObjectHandle>,
    /// Its function, which reflection reads even once it has finished.
    generator_origin: GeneratorOrigin,
}

/// The function a generator runs.
pub(super) struct GeneratorOrigin {
    pub(super) function_handle: FunctionHandle,
    pub(super) closure_label: Option<Rc<str>>,
    pub(super) scope_class: Option<Rc<RuntimeClass>>,
}

/// The `Generator` object's payload.
pub(super) struct GeneratorData {
    state: RefCell<GeneratorState>,
}

impl ObjectPayload for GeneratorData {
    fn take_owned_values(&self) -> Vec<PhpValue> {
        let mut generator_state = self.state.borrow_mut();
        let mut owned_items = Vec::new();
        if let Some(mut suspended_frame) = generator_state.suspended_frame.take() {
            owned_items.extend(suspended_frame.variable_slot_items.drain(..).flatten());
            owned_items.append(&mut suspended_frame.temporary_slot_items);
            if let Some(this_object) = suspended_frame.this_object.take() {
                owned_items.push(PhpValue::Object(this_object));
            }
        }
        owned_items.push(std::mem::take(&mut generator_state.current_value));
        match generator_state.delegate.take() {
            Some(GeneratorDelegate::Generator { inner_object, .. }) => {
                owned_items.push(PhpValue::Object(inner_object));
            }
            Some(GeneratorDelegate::Iterator {
                iterator_object, ..
            }) => owned_items.push(PhpValue::Object(iterator_object)),
            Some(GeneratorDelegate::Array { array_value, .. }) => {
                owned_items.push(PhpValue::Array(array_value));
            }
            None => {}
        }
        owned_items
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    /// What the suspended frame holds (its variables, temporaries, `$this`
    /// and the exception it caught), the current key and value, the
    /// return value and the `yield from` delegate (php-src's
    /// `zend_generator_get_gc`), so a cycle through a generator (a
    /// closure's generator that captured the object holding it) is
    /// collected. While the body runs its frame is on the engine's stack,
    /// not here: what it holds then keeps the values alive, as in php-src.
    fn visit_held_values(
        &self,
        value_visitor: &mut dyn FnMut(nphp_runtime::php_object::HeldValue<'_>),
    ) -> bool {
        use nphp_runtime::php_object::HeldValue;
        let Ok(generator_state) = self.state.try_borrow() else {
            return false;
        };
        if let Some(suspended_frame) = &generator_state.suspended_frame {
            suspended_frame.visit_held_frame_values(value_visitor);
        }
        value_visitor(HeldValue::Value(&generator_state.current_key));
        value_visitor(HeldValue::Value(&generator_state.current_value));
        if let Some(return_value) = &generator_state.return_value {
            value_visitor(HeldValue::Value(return_value));
        }
        match &generator_state.delegate {
            Some(GeneratorDelegate::Generator { inner_object, .. }) => {
                value_visitor(HeldValue::Object(inner_object));
            }
            Some(GeneratorDelegate::Iterator {
                iterator_object, ..
            }) => value_visitor(HeldValue::Object(iterator_object)),
            Some(GeneratorDelegate::Array { array_value, .. }) => {
                value_visitor(HeldValue::Array(array_value));
            }
            None => {}
        }
        true
    }
}

/// How a generator is resumed.
enum ResumeInput {
    /// With this value as the result of the `yield` it stopped at.
    Send(PhpValue),
    /// With this exception thrown at the `yield`.
    Throw(ObjectHandle),
}

/// What a step of a generator's delegate gave.
enum DelegateStep {
    /// A key and value to yield.
    Value(PhpValue, PhpValue),
    /// The delegate is done; this is the `yield from` expression's value.
    Done(PhpValue),
}

/// A call of a `Generator` method from PHP code, which a stack trace of
/// the generator's body shows as its caller.
pub(super) struct GeneratorMethodCall {
    pub(super) file_path: Rc<str>,
    pub(super) line_number: u32,
    pub(super) method_name: &'static str,
    pub(super) argument_items: Vec<PhpValue>,
}

impl GeneratorMethodCall {
    /// The stack trace entry: `Generator->send(1)`.
    fn create_trace_entry(&self) -> TraceEntry {
        let mut trace_entry = TraceEntry::create_builtin(
            self.file_path.clone(),
            self.line_number,
            &format!("Generator::{}", self.method_name),
            self.argument_items
                .iter()
                .map(|argument_value| TraceArgument::create_positional(argument_value.clone()))
                .collect(),
        );
        trace_entry.call_type = Some("->");
        trace_entry
    }
}

/// The most levels a kept chain list may hold room for: a longer one
/// (from a deep chain) is freed.
const KEPT_CHAIN_CAPACITY: usize = 64;

/// One generator of a `yield from` chain being resumed.
pub(super) struct ChainLevel {
    generator_object: ObjectHandle,
    generator_payload: Rc<dyn ObjectPayload>,
    /// It is being started: once it stops, it is at its first `yield`.
    is_starting: bool,
}

/// How a generator of a chain stopped, which its parent receives.
enum LevelOutcome {
    /// At a `yield` (its own or its delegate's): its current key and
    /// value are the yielded ones.
    Yielded,
    /// It returned this value.
    Returned(PhpValue),
    /// It threw this exception.
    Threw(ObjectHandle),
}

/// What resuming one generator of a chain led to.
enum LevelStep {
    /// It delegates to this generator, to resume with this input.
    Descend(ChainLevel, ResumeInput),
    /// It stopped.
    Finish(LevelOutcome),
}

/// The generator payload of an object, if it is a generator.
fn read_generator_data(object_handle: &ObjectHandle) -> Option<Rc<dyn ObjectPayload>> {
    object_handle
        .get_native_payload()
        .filter(|native_payload| native_payload.as_any().is::<GeneratorData>())
}

fn downcast_generator(native_payload: &Rc<dyn ObjectPayload>) -> &GeneratorData {
    native_payload
        .as_any()
        .downcast_ref::<GeneratorData>()
        .expect("checked by read_generator_data")
}

impl ScriptRunner<'_> {
    /// A new `Generator` object holding a generator function's frame.
    pub(super) fn create_generator(
        &mut self,
        mut generator_frame: Box<CallFrame>,
        function_label: String,
    ) -> ObjectHandle {
        generator_frame.return_slot = None;
        generator_frame.is_call_boundary = true;
        let generator_origin = GeneratorOrigin {
            function_handle: generator_frame.function_handle.clone(),
            closure_label: generator_frame.closure_label.clone(),
            scope_class: generator_frame.scope_class.clone(),
        };
        // Destroying a suspended generator runs its `finally` blocks.
        let generator_object = ObjectHandle::create_object(PhpString::from("Generator"), true);
        generator_object.set_native_payload(Rc::new(GeneratorData {
            state: RefCell::new(GeneratorState {
                phase: GeneratorPhase::Created,
                suspended_frame: Some(generator_frame),
                current_key: PhpValue::Null,
                current_value: PhpValue::Null,
                largest_int_key: -1,
                return_value: None,
                delegate: None,
                is_at_first_yield: true,
                function_label,
                running_depth: None,
                running_inner: None,
                generator_origin,
            }),
        }));
        generator_object
    }

    /// Whether an object is a generator.
    pub(super) fn is_generator_object(object_handle: &ObjectHandle) -> bool {
        read_generator_data(object_handle).is_some()
    }

    /// What `var_dump` shows for a generator: the function it runs.
    pub(super) fn describe_generator(object_handle: &ObjectHandle) -> Option<PhpArray> {
        let generator_payload = read_generator_data(object_handle)?;
        let generator_data = downcast_generator(&generator_payload);
        let mut debug_array = PhpArray::create_empty();
        debug_array.set_value(
            ArrayKey::String(PhpString::from("function")),
            PhpValue::from(generator_data.state.borrow().function_label.as_str()),
        );
        Some(debug_array)
    }

    /// Runs a created generator to its first `yield`.
    fn ensure_generator_started(
        &mut self,
        generator_object: &ObjectHandle,
        generator_payload: &Rc<dyn ObjectPayload>,
        running_frame: Option<&mut CallFrame>,
        call_line: u32,
    ) -> Result<(), RaisedError> {
        let generator_data = downcast_generator(generator_payload);
        if generator_data.state.borrow().phase == GeneratorPhase::Created {
            self.resume_generator(
                generator_object,
                generator_payload,
                running_frame,
                call_line,
                ResumeInput::Send(PhpValue::Null),
            )?;
            generator_data.state.borrow_mut().is_at_first_yield = true;
        }
        Ok(())
    }

    /// Resumes a generator until its next `yield` (or its end).
    ///
    /// A generator that delegates with `yield from` to another generator
    /// resumes that one instead, and so on down the chain: only the
    /// innermost generator's frame runs. The chain is walked with a list,
    /// not with nested calls, and what the innermost generator gives
    /// (a value, its return value or an exception) goes back up the list
    /// in a loop, so a chain of any depth uses the same native stack
    /// (php-src's `zend_generator_get_current()` and the way a finished
    /// leaf hands its result to its parent).
    fn resume_generator(
        &mut self,
        generator_object: &ObjectHandle,
        generator_payload: &Rc<dyn ObjectPayload>,
        running_frame: Option<&mut CallFrame>,
        call_line: u32,
        resume_input: ResumeInput,
    ) -> Result<(), RaisedError> {
        {
            let mut generator_state = downcast_generator(generator_payload).state.borrow_mut();
            match generator_state.phase {
                GeneratorPhase::Running => {
                    return Err(ThrownError::create_error(
                        "Error",
                        "Cannot resume an already running generator",
                    )
                    .into());
                }
                GeneratorPhase::Finished => {
                    return match resume_input {
                        ResumeInput::Throw(thrown_object) => {
                            Err(RaisedError::from_object(thrown_object))
                        }
                        ResumeInput::Send(_) => Ok(()),
                    };
                }
                _ => {}
            }
            generator_state.is_at_first_yield = false;
        }
        // The generators below this one that are being resumed, the
        // outermost first; empty unless it delegates to a generator.
        let mut child_level_items = Vec::new();
        let resume_result = self.run_generator_chain(
            generator_object,
            generator_payload,
            &mut child_level_items,
            running_frame,
            call_line,
            resume_input,
        );
        // The list is kept for the next chain (resuming one is frequent).
        if child_level_items.capacity() > 0 && child_level_items.capacity() <= KEPT_CHAIN_CAPACITY {
            child_level_items.clear();
            self.generator_chain_buffer_items.push(child_level_items);
        }
        resume_result
    }

    /// The loop of [`Self::resume_generator`]: `child_level_items` grows
    /// while the chain is walked down and shrinks as results go back up.
    fn run_generator_chain(
        &mut self,
        generator_object: &ObjectHandle,
        generator_payload: &Rc<dyn ObjectPayload>,
        child_level_items: &mut Vec<ChainLevel>,
        mut running_frame: Option<&mut CallFrame>,
        call_line: u32,
        resume_input: ResumeInput,
    ) -> Result<(), RaisedError> {
        let mut step_result = self.run_chain_level(
            generator_object,
            generator_payload,
            running_frame.as_deref_mut(),
            call_line,
            resume_input,
        );
        loop {
            let level_step = match step_result {
                Ok(level_step) => level_step,
                Err(raised_error) => {
                    // The generators above the one that failed stop
                    // waiting for it.
                    let payload_items = std::iter::once(generator_payload).chain(
                        child_level_items
                            .iter()
                            .map(|chain_level| &chain_level.generator_payload),
                    );
                    for chain_payload in payload_items {
                        let mut chain_state = downcast_generator(chain_payload).state.borrow_mut();
                        if chain_state.phase == GeneratorPhase::Running {
                            chain_state.phase = GeneratorPhase::Suspended;
                            chain_state.running_inner = None;
                        }
                    }
                    return Err(raised_error);
                }
            };
            match level_step {
                LevelStep::Descend(child_level, child_input) => {
                    if child_level_items.capacity() == 0
                        && let Some(kept_buffer) = self.generator_chain_buffer_items.pop()
                    {
                        *child_level_items = kept_buffer;
                    }
                    child_level_items.push(child_level);
                    let child_level = child_level_items.last().expect("just pushed");
                    step_result = self.run_chain_level(
                        &child_level.generator_object,
                        &child_level.generator_payload,
                        running_frame.as_deref_mut(),
                        call_line,
                        child_input,
                    );
                }
                LevelStep::Finish(level_outcome) => {
                    let Some(finished_level) = child_level_items.pop() else {
                        return match level_outcome {
                            LevelOutcome::Threw(thrown_object) => {
                                Err(RaisedError::from_object(thrown_object))
                            }
                            LevelOutcome::Yielded | LevelOutcome::Returned(_) => Ok(()),
                        };
                    };
                    let finished_data = downcast_generator(&finished_level.generator_payload);
                    if finished_level.is_starting
                        && !matches!(level_outcome, LevelOutcome::Threw(_))
                    {
                        finished_data.state.borrow_mut().is_at_first_yield = true;
                    }
                    let (parent_object, parent_payload) = match child_level_items.last() {
                        Some(parent_level) => (
                            &parent_level.generator_object,
                            &parent_level.generator_payload,
                        ),
                        None => (generator_object, generator_payload),
                    };
                    let parent_data = downcast_generator(parent_payload);
                    let mut parent_state = parent_data.state.borrow_mut();
                    parent_state.phase = GeneratorPhase::Suspended;
                    parent_state.running_inner = None;
                    step_result = match level_outcome {
                        // The parent yields what its delegate yielded.
                        LevelOutcome::Yielded => {
                            let finished_state = finished_data.state.borrow();
                            parent_state.current_key = finished_state.current_key.clone();
                            parent_state.current_value = finished_state.current_value.clone();
                            drop(finished_state);
                            parent_state.delegate = Some(GeneratorDelegate::Generator {
                                inner_object: finished_level.generator_object,
                                is_started: true,
                            });
                            Ok(LevelStep::Finish(LevelOutcome::Yielded))
                        }
                        // The `yield from` gives the return value.
                        LevelOutcome::Returned(return_value) => {
                            drop(parent_state);
                            self.run_chain_level(
                                parent_object,
                                parent_payload,
                                running_frame.as_deref_mut(),
                                call_line,
                                ResumeInput::Send(return_value),
                            )
                        }
                        // The exception is thrown at the `yield from`.
                        LevelOutcome::Threw(thrown_object) => {
                            drop(parent_state);
                            self.run_chain_level(
                                parent_object,
                                parent_payload,
                                running_frame.as_deref_mut(),
                                call_line,
                                ResumeInput::Throw(thrown_object),
                            )
                        }
                    };
                }
            }
        }
    }

    /// Resumes one generator of a chain: its delegate, or its frame. It
    /// either stops (yields, returns or throws) or, when it delegates to
    /// another generator, gives that generator to resume next.
    #[inline(always)]
    fn run_chain_level(
        &mut self,
        generator_object: &ObjectHandle,
        generator_payload: &Rc<dyn ObjectPayload>,
        running_frame: Option<&mut CallFrame>,
        call_line: u32,
        resume_input: ResumeInput,
    ) -> Result<LevelStep, RaisedError> {
        // The usual step in the middle of a chain: the generator it runs
        // is waiting at a `yield`, so that one is resumed next.
        let generator_data = downcast_generator(generator_payload);
        let mut generator_state = generator_data.state.borrow_mut();
        if let Some(GeneratorDelegate::Generator {
            inner_object,
            is_started: true,
        }) = &generator_state.delegate
            && let Some(inner_payload) = read_generator_data(inner_object)
        {
            let mut inner_state = downcast_generator(&inner_payload).state.borrow_mut();
            if inner_state.phase == GeneratorPhase::Suspended {
                inner_state.is_at_first_yield = false;
                drop(inner_state);
                let inner_object = inner_object.clone();
                generator_state.delegate = None;
                generator_state.phase = GeneratorPhase::Running;
                generator_state.running_inner = Some(inner_object.clone());
                return Ok(LevelStep::Descend(
                    ChainLevel {
                        generator_object: inner_object,
                        generator_payload: inner_payload,
                        is_starting: false,
                    },
                    resume_input,
                ));
            }
        }
        drop(generator_state);
        self.run_chain_level_body(
            generator_object,
            generator_payload,
            running_frame,
            call_line,
            resume_input,
        )
    }

    /// The rest of [`Self::run_chain_level`].
    #[inline(never)]
    fn run_chain_level_body(
        &mut self,
        generator_object: &ObjectHandle,
        generator_payload: &Rc<dyn ObjectPayload>,
        mut running_frame: Option<&mut CallFrame>,
        call_line: u32,
        mut resume_input: ResumeInput,
    ) -> Result<LevelStep, RaisedError> {
        let generator_data = downcast_generator(generator_payload);
        loop {
            // While delegating, the delegate gives the values.
            let delegate = generator_data.state.borrow_mut().delegate.take();
            match delegate {
                Some(GeneratorDelegate::Generator {
                    inner_object,
                    is_started,
                }) => {
                    let inner_payload = read_generator_data(&inner_object).expect("a generator");
                    let inner_data = downcast_generator(&inner_payload);
                    let inner_phase = inner_data.state.borrow().phase;
                    match (inner_phase, &resume_input) {
                        // `yield from` a generator that already ran goes on
                        // from where it is.
                        (_, ResumeInput::Send(_))
                            if !is_started && inner_phase != GeneratorPhase::Created =>
                        {
                            let inner_state = inner_data.state.borrow();
                            if inner_state.phase == GeneratorPhase::Finished {
                                resume_input = ResumeInput::Send(
                                    inner_state.return_value.clone().unwrap_or_default(),
                                );
                            } else {
                                let current_key = inner_state.current_key.clone();
                                let current_value = inner_state.current_value.clone();
                                drop(inner_state);
                                let mut generator_state = generator_data.state.borrow_mut();
                                generator_state.delegate = Some(GeneratorDelegate::Generator {
                                    inner_object,
                                    is_started: true,
                                });
                                generator_state.current_key = current_key;
                                generator_state.current_value = current_value;
                                return Ok(LevelStep::Finish(LevelOutcome::Yielded));
                            }
                        }
                        (GeneratorPhase::Running, _) => {
                            return Err(ThrownError::create_error(
                                "Error",
                                "Cannot resume an already running generator",
                            )
                            .into());
                        }
                        (GeneratorPhase::Finished, ResumeInput::Throw(thrown_object)) => {
                            resume_input = ResumeInput::Throw(thrown_object.clone());
                        }
                        (GeneratorPhase::Finished, ResumeInput::Send(_)) => {
                            resume_input = ResumeInput::Send(
                                inner_data
                                    .state
                                    .borrow()
                                    .return_value
                                    .clone()
                                    .unwrap_or_default(),
                            );
                        }
                        (GeneratorPhase::Created | GeneratorPhase::Suspended, _) => {
                            inner_data.state.borrow_mut().is_at_first_yield = false;
                            {
                                let mut generator_state = generator_data.state.borrow_mut();
                                generator_state.phase = GeneratorPhase::Running;
                                generator_state.running_inner = Some(inner_object.clone());
                            }
                            let is_starting = inner_phase == GeneratorPhase::Created;
                            // Starting a generator runs it to its first
                            // `yield`, whatever the outer one was resumed with.
                            let child_input = if is_starting {
                                ResumeInput::Send(PhpValue::Null)
                            } else {
                                resume_input
                            };
                            return Ok(LevelStep::Descend(
                                ChainLevel {
                                    generator_object: inner_object,
                                    generator_payload: inner_payload,
                                    is_starting,
                                },
                                child_input,
                            ));
                        }
                    }
                }
                Some(plain_delegate) => {
                    generator_data.state.borrow_mut().phase = GeneratorPhase::Running;
                    let step_result = self.advance_delegate(
                        plain_delegate,
                        running_frame.as_deref_mut(),
                        call_line,
                        &resume_input,
                    );
                    generator_data.state.borrow_mut().phase = GeneratorPhase::Suspended;
                    match step_result {
                        Ok((DelegateStep::Value(step_key, step_value), Some(delegate))) => {
                            let mut generator_state = generator_data.state.borrow_mut();
                            generator_state.delegate = Some(delegate);
                            generator_state.current_key = step_key;
                            generator_state.current_value = step_value;
                            return Ok(LevelStep::Finish(LevelOutcome::Yielded));
                        }
                        Ok((DelegateStep::Value(..), None)) => {
                            unreachable!("a value keeps the delegate")
                        }
                        Ok((DelegateStep::Done(result_value), _)) => {
                            resume_input = ResumeInput::Send(result_value);
                        }
                        Err(raised_error) => match raised_error.thrown_object {
                            // The delegate's exception is thrown at the
                            // `yield from`.
                            Some(thrown_object) if raised_error.stop_reason.is_none() => {
                                resume_input = ResumeInput::Throw(thrown_object);
                            }
                            _ => return Err(raised_error),
                        },
                    }
                }
                None => {}
            }
            let Some(mut generator_frame) =
                generator_data.state.borrow_mut().suspended_frame.take()
            else {
                return Ok(LevelStep::Finish(LevelOutcome::Yielded));
            };
            {
                let mut generator_state = generator_data.state.borrow_mut();
                generator_state.phase = GeneratorPhase::Running;
                generator_state.running_depth =
                    Some(self.frame_items.len() + usize::from(running_frame.is_some()));
            }
            // A stack trace shows the generator called from where it
            // resumes.
            generator_frame.call_line = call_line;
            generator_frame.call_path = match running_frame.as_deref() {
                Some(running_frame) => running_frame.function_handle.unit_path.clone(),
                None => self.active_unit_path.clone(),
            };
            generator_frame.silence_base = self.engine_state.silence_stack.len();
            generator_frame.resume_trace_entry = self
                .generator_resume_entry
                .as_ref()
                .map(GeneratorMethodCall::create_trace_entry);
            let run_stop = match resume_input {
                ResumeInput::Send(sent_value) => {
                    if let Some(result_slot) = find_resume_slot(&generator_frame) {
                        generator_frame.temporary_slot_items[result_slot as usize] = sent_value;
                    }
                    self.run_frame_segment(running_frame.as_deref_mut(), *generator_frame, None)
                }
                ResumeInput::Throw(thrown_object) => self.run_frame_segment(
                    running_frame.as_deref_mut(),
                    *generator_frame,
                    Some(thrown_object),
                ),
            };
            let mut generator_state = generator_data.state.borrow_mut();
            generator_state.phase = GeneratorPhase::Suspended;
            generator_state.running_depth = None;
            match run_stop {
                RunStop::BoundaryYielded(generator_frame, yielded_key, yielded_value) => {
                    let current_key = match yielded_key {
                        None => {
                            generator_state.largest_int_key += 1;
                            PhpValue::Int(generator_state.largest_int_key)
                        }
                        Some(PhpValue::Int(int_key)) => {
                            if int_key > generator_state.largest_int_key {
                                generator_state.largest_int_key = int_key;
                            }
                            PhpValue::Int(int_key)
                        }
                        Some(other_key) => other_key,
                    };
                    generator_state.current_key = current_key;
                    generator_state.current_value = yielded_value;
                    generator_state.suspended_frame = Some(generator_frame);
                    return Ok(LevelStep::Finish(LevelOutcome::Yielded));
                }
                RunStop::BoundaryDelegated(generator_frame, source_value) => {
                    generator_state.suspended_frame = Some(generator_frame);
                    drop(generator_state);
                    match self.create_delegate(generator_object, source_value) {
                        Ok(delegate) => {
                            generator_data.state.borrow_mut().delegate = Some(delegate);
                            resume_input = ResumeInput::Send(PhpValue::Null);
                        }
                        Err(raised_error) => match raised_error.thrown_object {
                            Some(thrown_object) => resume_input = ResumeInput::Throw(thrown_object),
                            None => {
                                let thrown_object = self.create_generator_error(
                                    generator_object,
                                    &raised_error,
                                    call_line,
                                );
                                resume_input = ResumeInput::Throw(thrown_object);
                            }
                        },
                    }
                }
                RunStop::BoundaryReturned(return_value) => {
                    generator_state.phase = GeneratorPhase::Finished;
                    generator_state.return_value = Some(return_value.clone());
                    generator_state.current_key = PhpValue::Null;
                    generator_state.current_value = PhpValue::Null;
                    return Ok(LevelStep::Finish(LevelOutcome::Returned(return_value)));
                }
                RunStop::BoundaryThrown(thrown_object) => {
                    generator_state.phase = GeneratorPhase::Finished;
                    generator_state.current_key = PhpValue::Null;
                    generator_state.current_value = PhpValue::Null;
                    return Ok(LevelStep::Finish(LevelOutcome::Threw(thrown_object)));
                }
                other_stop => {
                    generator_state.phase = GeneratorPhase::Finished;
                    return Err(RaisedError::from_stop(other_stop));
                }
            }
        }
    }

    /// An exception object for an error raised while setting up a `yield
    /// from`, thrown inside the generator.
    fn create_generator_error(
        &mut self,
        generator_object: &ObjectHandle,
        raised_error: &RaisedError,
        call_line: u32,
    ) -> ObjectHandle {
        let generator_payload = read_generator_data(generator_object).expect("a generator");
        let generator_data = downcast_generator(&generator_payload);
        let generator_state = generator_data.state.borrow();
        let line_number = generator_state
            .suspended_frame
            .as_ref()
            .map(|generator_frame| {
                let compiled_function = generator_frame.function_handle.get_function();
                compiled_function.line_number_items
                    [generator_frame.instruction_index.saturating_sub(1)]
            })
            .unwrap_or(call_line);
        let placeholder_frame = match &generator_state.suspended_frame {
            Some(generator_frame) => self.create_placeholder_frame(generator_frame),
            None => return ObjectHandle::create_object(PhpString::from("Error"), false),
        };
        drop(generator_state);
        self.create_error_object(
            &raised_error.thrown_error,
            None,
            &placeholder_frame,
            line_number,
        )
    }

    /// Runs a frame as a nested call: until it returns, throws or stops at
    /// a `yield`. With `thrown_object`, that exception is thrown at the
    /// instruction before the frame's current one (the `yield`).
    fn run_frame_segment(
        &mut self,
        parked_frame: Option<&mut CallFrame>,
        mut segment_frame: CallFrame,
        thrown_object: Option<ObjectHandle>,
    ) -> RunStop {
        let mut parked_frame = parked_frame;
        if let Some(parked_frame) = parked_frame.as_deref_mut() {
            let placeholder_frame = self.create_placeholder_frame(parked_frame);
            let saved_frame = std::mem::replace(parked_frame, placeholder_frame);
            self.frame_items.push(Box::new(saved_frame));
        }
        segment_frame.is_call_boundary = true;
        let run_stop = match thrown_object {
            Some(thrown_object) => {
                let throw_index = segment_frame.instruction_index.saturating_sub(1);
                match self.unwind_exception(Box::new(segment_frame), thrown_object, throw_index) {
                    Some(run_stop) => run_stop,
                    None => self.run_frame_stack(),
                }
            }
            None => {
                self.frame_items.push(Box::new(segment_frame));
                self.nested_run_depth += 1;
                let run_stop = self.run_frame_stack();
                self.nested_run_depth -= 1;
                run_stop
            }
        };
        if matches!(
            run_stop,
            RunStop::BoundaryReturned(_)
                | RunStop::BoundaryThrown(_)
                | RunStop::BoundaryYielded(..)
                | RunStop::BoundaryDelegated(..)
        ) && let Some(parked_frame) = parked_frame
        {
            *parked_frame = *self.frame_items.pop().expect("the parked frame");
            self.active_unit_path = parked_frame.function_handle.unit_path.clone();
        }
        run_stop
    }

    /// The delegate of `yield from $source`.
    fn create_delegate(
        &mut self,
        generator_object: &ObjectHandle,
        source_value: PhpValue,
    ) -> Result<GeneratorDelegate, RaisedError> {
        match source_value.resolve_reference() {
            PhpValue::Array(array_value) => Ok(GeneratorDelegate::Array {
                array_value,
                next_position: 0,
            }),
            PhpValue::Object(source_object) if Self::is_generator_object(&source_object) => {
                if source_object.is_same_object(generator_object) {
                    return Err(ThrownError::create_error(
                        "Error",
                        "Impossible to yield from the Generator being currently run",
                    )
                    .into());
                }
                Ok(GeneratorDelegate::Generator {
                    inner_object: source_object,
                    is_started: false,
                })
            }
            PhpValue::Object(source_object)
                if self
                    .get_object_class(&source_object)
                    .ancestor_name_set
                    .contains(&b"traversable"[..]) =>
            {
                Ok(GeneratorDelegate::Iterator {
                    iterator_object: source_object,
                    is_started: false,
                })
            }
            _ => Err(ThrownError::create_error(
                "Error",
                "Can use \"yield from\" only with arrays and Traversables",
            )
            .into()),
        }
    }

    /// One step of a `yield from` array or iterator. Returns the step and
    /// the delegate to keep (none once it is done).
    fn advance_delegate(
        &mut self,
        delegate: GeneratorDelegate,
        mut running_frame: Option<&mut CallFrame>,
        call_line: u32,
        resume_input: &ResumeInput,
    ) -> Result<(DelegateStep, Option<GeneratorDelegate>), RaisedError> {
        match delegate {
            GeneratorDelegate::Array {
                array_value,
                next_position,
            } => {
                if let ResumeInput::Throw(thrown_object) = resume_input {
                    return Err(RaisedError::from_object(thrown_object.clone()));
                }
                let Some(entry_position) = array_value.find_next_position(next_position) else {
                    return Ok((DelegateStep::Done(PhpValue::Null), None));
                };
                let (array_key, element_value) = array_value
                    .get_entry_at_position(entry_position)
                    .map(|(array_key, element_value)| {
                        (array_key, element_value.resolve_reference())
                    })
                    .expect("the position was just found");
                Ok((
                    DelegateStep::Value(convert_array_key(array_key), element_value),
                    Some(GeneratorDelegate::Array {
                        array_value,
                        next_position: entry_position + 1,
                    }),
                ))
            }
            GeneratorDelegate::Generator { .. } => {
                unreachable!("a generator delegate is resumed through the chain")
            }
            GeneratorDelegate::Iterator {
                iterator_object,
                is_started,
            } => {
                if let ResumeInput::Throw(thrown_object) = resume_input {
                    return Err(RaisedError::from_object(thrown_object.clone()));
                }
                let iterator_object = if is_started {
                    self.call_iterator_method(
                        running_frame.as_deref_mut(),
                        &iterator_object,
                        b"next",
                        call_line,
                    )?;
                    iterator_object
                } else {
                    let iterator_object = self.resolve_iterator_object(
                        running_frame.as_deref_mut(),
                        iterator_object,
                        call_line,
                    )?;
                    self.call_iterator_method(
                        running_frame.as_deref_mut(),
                        &iterator_object,
                        b"rewind",
                        call_line,
                    )?;
                    iterator_object
                };
                let is_valid = self.call_iterator_method(
                    running_frame.as_deref_mut(),
                    &iterator_object,
                    b"valid",
                    call_line,
                )?;
                if !nphp_runtime::value_conversion::convert_to_bool(
                    &is_valid,
                    &mut self.diagnostic_items,
                ) {
                    return Ok((DelegateStep::Done(PhpValue::Null), None));
                }
                let current_value = self.call_iterator_method(
                    running_frame.as_deref_mut(),
                    &iterator_object,
                    b"current",
                    call_line,
                )?;
                let current_key =
                    self.call_iterator_method(running_frame, &iterator_object, b"key", call_line)?;
                Ok((
                    DelegateStep::Value(current_key, current_value),
                    Some(GeneratorDelegate::Iterator {
                        iterator_object,
                        is_started: true,
                    }),
                ))
            }
        }
    }

    /// An `Iterator`'s method (`current`, `next`, ...), or a generator's.
    pub(super) fn call_iterator_method(
        &mut self,
        running_frame: Option<&mut CallFrame>,
        iterator_object: &ObjectHandle,
        method_name: &[u8],
        call_line: u32,
    ) -> Result<PhpValue, RaisedError> {
        if let Some(generator_payload) = read_generator_data(iterator_object) {
            let builtin_function = match method_name {
                b"current" => BuiltinFunction::GeneratorCurrent,
                b"key" => BuiltinFunction::GeneratorKey,
                b"next" => BuiltinFunction::GeneratorNext,
                b"valid" => BuiltinFunction::GeneratorValid,
                _ => BuiltinFunction::GeneratorRewind,
            };
            return self.run_payload_method(
                builtin_function,
                iterator_object,
                &generator_payload,
                Vec::new(),
                running_frame,
                call_line,
            );
        }
        let object_class = self.get_object_class(iterator_object);
        let Some(runtime_method) = object_class.method_map.get(method_name).cloned() else {
            return Err(ThrownError::create_error(
                "Error",
                format!(
                    "Call to undefined method {}::{}()",
                    object_class.get_name_text(),
                    String::from_utf8_lossy(method_name)
                ),
            )
            .into());
        };
        let pending_call = self.make_method_call(
            &runtime_method,
            Some(iterator_object.clone()),
            object_class,
            Vec::new(),
        );
        self.run_nested_call(running_frame, pending_call, call_line)
    }

    /// The `Iterator` behind a `Traversable`: an `IteratorAggregate`'s
    /// `getIterator()`, followed until it gives an `Iterator`.
    pub(super) fn resolve_iterator_object(
        &mut self,
        mut running_frame: Option<&mut CallFrame>,
        mut iterator_object: ObjectHandle,
        call_line: u32,
    ) -> Result<ObjectHandle, RaisedError> {
        loop {
            // An internal class with its own iterator (php-src's
            // `get_iterator`): a new `InternalIterator` over it.
            if let Some(native_payload) = iterator_object.get_native_payload()
                && self
                    .get_object_class(&iterator_object)
                    .method_map
                    .get(&b"getiterator"[..])
                    .is_none_or(|iterator_method| iterator_method.is_internal_method())
                && let Some(iteration_payload) =
                    native_payload.create_iteration_payload(&iterator_object)
            {
                let internal_iterator =
                    ObjectHandle::create_object(PhpString::from("InternalIterator"), false);
                internal_iterator.set_native_payload(iteration_payload);
                return Ok(internal_iterator);
            }
            let object_class = self.get_object_class(&iterator_object);
            if Self::is_generator_object(&iterator_object)
                || object_class.ancestor_name_set.contains(&b"iterator"[..])
            {
                return Ok(iterator_object);
            }
            if !object_class
                .ancestor_name_set
                .contains(&b"iteratoraggregate"[..])
            {
                return Ok(iterator_object);
            }
            let next_value = self.call_iterator_method(
                running_frame.as_deref_mut(),
                &iterator_object,
                b"getiterator",
                call_line,
            )?;
            match next_value {
                PhpValue::Object(next_object)
                    if self
                        .get_object_class(&next_object)
                        .ancestor_name_set
                        .contains(&b"traversable"[..]) =>
                {
                    iterator_object = next_object;
                }
                _ => {
                    return Err(ThrownError::create_error(
                        "Exception",
                        format!(
                            "Objects returned by {}::getIterator() must be traversable or implement interface Iterator",
                            object_class.get_name_text()
                        ),
                    )
                    .into());
                }
            }
        }
    }

    /// `Generator`'s methods.
    pub(super) fn run_generator_method(
        &mut self,
        builtin_function: BuiltinFunction,
        generator_object: &ObjectHandle,
        argument_items: Vec<PhpValue>,
        running_frame: Option<&mut CallFrame>,
        call_line: u32,
    ) -> Result<PhpValue, RaisedError> {
        let generator_payload = read_generator_data(generator_object).expect("a generator");
        self.run_payload_method(
            builtin_function,
            generator_object,
            &generator_payload,
            argument_items,
            running_frame,
            call_line,
        )
    }

    /// [`Self::run_generator_method`] with the generator's payload, already
    /// read.
    fn run_payload_method(
        &mut self,
        builtin_function: BuiltinFunction,
        generator_object: &ObjectHandle,
        generator_payload: &Rc<dyn ObjectPayload>,
        argument_items: Vec<PhpValue>,
        mut running_frame: Option<&mut CallFrame>,
        call_line: u32,
    ) -> Result<PhpValue, RaisedError> {
        let read_state = |read_current: fn(&GeneratorState) -> PhpValue| {
            read_current(&downcast_generator(generator_payload).state.borrow())
        };
        match builtin_function {
            BuiltinFunction::GeneratorCurrent => {
                self.ensure_generator_started(
                    generator_object,
                    generator_payload,
                    running_frame,
                    call_line,
                )?;
                Ok(read_state(|generator_state| {
                    generator_state.current_value.clone()
                }))
            }
            BuiltinFunction::GeneratorKey => {
                self.ensure_generator_started(
                    generator_object,
                    generator_payload,
                    running_frame,
                    call_line,
                )?;
                Ok(read_state(|generator_state| {
                    generator_state.current_key.clone()
                }))
            }
            BuiltinFunction::GeneratorValid => {
                self.ensure_generator_started(
                    generator_object,
                    generator_payload,
                    running_frame,
                    call_line,
                )?;
                Ok(read_state(|generator_state| {
                    PhpValue::Bool(generator_state.phase != GeneratorPhase::Finished)
                }))
            }
            BuiltinFunction::GeneratorNext => {
                self.ensure_generator_started(
                    generator_object,
                    generator_payload,
                    running_frame.as_deref_mut(),
                    call_line,
                )?;
                self.resume_generator(
                    generator_object,
                    generator_payload,
                    running_frame,
                    call_line,
                    ResumeInput::Send(PhpValue::Null),
                )?;
                Ok(PhpValue::Null)
            }
            BuiltinFunction::GeneratorSend => {
                let sent_value = argument_items.into_iter().next().unwrap_or_default();
                let phase = downcast_generator(generator_payload).state.borrow().phase;
                if phase == GeneratorPhase::Created {
                    self.ensure_generator_started(
                        generator_object,
                        generator_payload,
                        running_frame.as_deref_mut(),
                        call_line,
                    )?;
                }
                self.resume_generator(
                    generator_object,
                    generator_payload,
                    running_frame,
                    call_line,
                    ResumeInput::Send(sent_value),
                )?;
                Ok(read_state(|generator_state| {
                    generator_state.current_value.clone()
                }))
            }
            BuiltinFunction::GeneratorThrow => {
                let Some(PhpValue::Object(thrown_object)) = argument_items.into_iter().next()
                else {
                    return Err(ThrownError::create_error(
                        "TypeError",
                        "Generator::throw(): Argument #1 ($exception) must be of type Throwable",
                    )
                    .into());
                };
                let phase = downcast_generator(generator_payload).state.borrow().phase;
                if phase == GeneratorPhase::Created {
                    // Nothing has run: the generator just ends.
                    let mut generator_state =
                        downcast_generator(generator_payload).state.borrow_mut();
                    generator_state.phase = GeneratorPhase::Finished;
                    generator_state.suspended_frame = None;
                    return Err(RaisedError::from_object(thrown_object));
                }
                self.resume_generator(
                    generator_object,
                    generator_payload,
                    running_frame,
                    call_line,
                    ResumeInput::Throw(thrown_object),
                )?;
                Ok(read_state(|generator_state| {
                    generator_state.current_value.clone()
                }))
            }
            BuiltinFunction::GeneratorRewind => {
                self.ensure_generator_started(
                    generator_object,
                    generator_payload,
                    running_frame,
                    call_line,
                )?;
                let generator_state = downcast_generator(generator_payload).state.borrow();
                if !generator_state.is_at_first_yield
                    && generator_state.phase != GeneratorPhase::Created
                {
                    return Err(ThrownError::create_error(
                        "Exception",
                        "Cannot rewind a generator that was already run",
                    )
                    .into());
                }
                Ok(PhpValue::Null)
            }
            BuiltinFunction::GeneratorGetReturn => {
                let generator_state = downcast_generator(generator_payload).state.borrow();
                match (&generator_state.phase, &generator_state.return_value) {
                    (GeneratorPhase::Finished, Some(return_value)) => Ok(return_value.clone()),
                    (GeneratorPhase::Finished, None) => Err(ThrownError::create_error(
                        "Exception",
                        "Cannot get return value of a generator that hasn't returned",
                    )
                    .into()),
                    _ => Err(ThrownError::create_error(
                        "Exception",
                        "Cannot get return value of a generator that hasn't returned",
                    )
                    .into()),
                }
            }
            other_function => unreachable!("not a generator method: {other_function:?}"),
        }
    }

    /// PHP's error for iterating a generator that has finished (`foreach`,
    /// `iterator_to_array()`, `[...$generator]`); other objects pass.
    pub(super) fn check_generator_open(object_handle: &ObjectHandle) -> Result<(), RaisedError> {
        let Some(generator_payload) = read_generator_data(object_handle) else {
            return Ok(());
        };
        if downcast_generator(&generator_payload).state.borrow().phase == GeneratorPhase::Finished {
            return Err(ThrownError::create_error(
                "Exception",
                "Cannot traverse an already closed generator",
            )
            .into());
        }
        Ok(())
    }

    /// `foreach` over a generator starts: it must not be finished, and
    /// is rewound.
    pub(super) fn start_generator_loop(
        &mut self,
        generator_object: &ObjectHandle,
        running_frame: &mut CallFrame,
        call_line: u32,
    ) -> Result<(), RaisedError> {
        let generator_payload = read_generator_data(generator_object).expect("a generator");
        let is_finished =
            downcast_generator(&generator_payload).state.borrow().phase == GeneratorPhase::Finished;
        if is_finished {
            return Err(ThrownError::create_error(
                "Exception",
                "Cannot traverse an already closed generator",
            )
            .into());
        }
        self.run_payload_method(
            BuiltinFunction::GeneratorRewind,
            generator_object,
            &generator_payload,
            Vec::new(),
            Some(running_frame),
            call_line,
        )?;
        Ok(())
    }

    /// Destroys a generator: a suspended one first runs the `finally`
    /// blocks around the `yield` it stopped at.
    ///
    /// Like php-src's `zend_generator_dtor_storage()`, a generator first
    /// lets go of the generator it delegates to, so when that was the
    /// last handle, the inner generator is destroyed first and its
    /// `finally` blocks run before the outer one's. The chain of such
    /// generators is collected in a list, not destroyed with nested
    /// calls, so a chain of any depth uses the same native stack.
    pub(super) fn destroy_generator(
        &mut self,
        generator_object: &ObjectHandle,
    ) -> Result<(), RaisedError> {
        let mut doomed_chain_items = vec![generator_object.clone()];
        while let Some(generator_payload) = doomed_chain_items.last().and_then(read_generator_data)
        {
            let delegate = downcast_generator(&generator_payload)
                .state
                .borrow_mut()
                .delegate
                .take();
            match delegate {
                Some(GeneratorDelegate::Generator { inner_object, .. })
                    if inner_object.get_handle_count() == 1
                        && inner_object.has_pending_destructor() =>
                {
                    // This was its last handle: destroyed here, not queued.
                    inner_object.mark_destructed();
                    doomed_chain_items.push(inner_object);
                }
                _ => break,
            }
        }
        let mut first_error = None;
        for doomed_generator in doomed_chain_items.iter().rev() {
            if let Err(raised_error) = self.close_generator_frame(doomed_generator) {
                first_error.get_or_insert(raised_error);
            }
        }
        // The inner generators are freed from the outermost, which drops
        // only one handle at a time.
        drop(doomed_chain_items);
        first_error.map_or(Ok(()), Err)
    }

    /// Ends one generator being destroyed: a suspended one runs the
    /// `finally` blocks around the `yield` it stopped at.
    fn close_generator_frame(
        &mut self,
        generator_object: &ObjectHandle,
    ) -> Result<(), RaisedError> {
        let Some(generator_payload) = read_generator_data(generator_object) else {
            return Ok(());
        };
        let generator_data = downcast_generator(&generator_payload);
        let mut generator_state = generator_data.state.borrow_mut();
        if generator_state.phase != GeneratorPhase::Suspended {
            generator_state.suspended_frame = None;
            return Ok(());
        }
        generator_state.phase = GeneratorPhase::Finished;
        let Some(mut generator_frame) = generator_state.suspended_frame.take() else {
            return Ok(());
        };
        drop(generator_state);
        let yield_index = generator_frame.instruction_index.saturating_sub(1) as u32;
        let compiled_function = generator_frame.function_handle.get_function();
        let finally_region = compiled_function
            .try_region_items
            .iter()
            .enumerate()
            .rev()
            .find(|(_, try_region)| {
                try_region.finally_start.is_some()
                    && try_region.try_start <= yield_index
                    && yield_index < try_region.catch_end
            })
            .map(|(region_index, try_region)| (region_index, *try_region));
        let Some((region_index, try_region)) = finally_region else {
            return Ok(());
        };
        let region_count = compiled_function.try_region_items.len();
        if generator_frame.pending_action_items.len() < region_count {
            generator_frame
                .pending_action_items
                .resize_with(region_count, || None);
        }
        generator_frame.pending_action_items[region_index] =
            Some(super::PendingAction::Return(PhpValue::Null));
        generator_frame.instruction_index =
            try_region.finally_start.expect("a region with finally") as usize;
        match self.run_frame_segment(None, *generator_frame, None) {
            RunStop::BoundaryThrown(thrown_object) => Err(RaisedError::from_object(thrown_object)),
            RunStop::BoundaryReturned(_)
            | RunStop::BoundaryYielded(..)
            | RunStop::BoundaryDelegated(..) => Ok(()),
            other_stop => Err(RaisedError::from_stop(other_stop)),
        }
    }
}

/// The slot the value sent into a generator goes to: the result of the
/// `yield` (or `yield from`) it stopped at.
fn find_resume_slot(generator_frame: &CallFrame) -> Option<u32> {
    let previous_index = generator_frame.instruction_index.checked_sub(1)?;
    match &generator_frame
        .function_handle
        .get_function()
        .instruction_items[previous_index]
    {
        Instruction::Yield { result_slot, .. } | Instruction::YieldFrom { result_slot, .. } => {
            Some(*result_slot)
        }
        _ => None,
    }
}

fn convert_array_key(array_key: ArrayKey) -> PhpValue {
    match array_key {
        ArrayKey::Int(int_key) => PhpValue::Int(int_key),
        ArrayKey::String(string_key) => PhpValue::String(string_key),
    }
}

/// What reflection reads of a generator.
pub(super) struct GeneratorView<'view> {
    /// It returned or threw.
    pub(super) is_finished: bool,
    /// It hasn't run yet.
    pub(super) is_created: bool,
    /// Its frame while it isn't running (`None` while its body runs).
    pub(super) suspended_frame: Option<&'view CallFrame>,
    /// The generator it is running through `yield from`, once started.
    pub(super) inner_generator: Option<ObjectHandle>,
    /// While its body runs: where its frame is (see
    /// `GeneratorState::running_depth`).
    pub(super) running_depth: Option<usize>,
    pub(super) generator_origin: &'view GeneratorOrigin,
}

/// Runs `reader` on a generator's state (`None` for another object).
pub(super) fn read_generator_view<ResultType>(
    object_handle: &ObjectHandle,
    reader: impl FnOnce(GeneratorView<'_>) -> ResultType,
) -> Option<ResultType> {
    let generator_payload = read_generator_data(object_handle)?;
    let generator_state = downcast_generator(&generator_payload).state.borrow();
    let inner_generator = match &generator_state.delegate {
        Some(GeneratorDelegate::Generator {
            inner_object,
            is_started: true,
        }) => Some(inner_object.clone()),
        _ => generator_state.running_inner.clone(),
    };
    Some(reader(GeneratorView {
        running_depth: generator_state.running_depth,
        generator_origin: &generator_state.generator_origin,
        is_finished: generator_state.phase == GeneratorPhase::Finished,
        is_created: generator_state.phase == GeneratorPhase::Created,
        suspended_frame: generator_state.suspended_frame.as_deref(),
        inner_generator,
    }))
}
