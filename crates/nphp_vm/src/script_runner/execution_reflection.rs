//! What `ReflectionGenerator` and `ReflectionFiber` read of code that is
//! running or suspended: php-src's `ReflectionGenerator` and
//! `ReflectionFiber` walk `zend_execute_data`; nphp reads its frames.

use std::cell::RefCell;
use std::rc::Rc;

use nphp_ext_api::{
    FiberDescription, FiberStatus, FunctionDescription, FunctionTarget, GeneratorDescription,
};
use nphp_runtime::{ArrayKey, ObjectHandle, PhpArray, PhpString, PhpValue};

use super::class_registry::RuntimeClass;
use super::closure_operation::ClosureData;
use super::exception_operation::wrap_sensitive_value;
use super::fiber_operation::{
    FiberStage, find_fiber_frame_range, find_next_fiber, read_fiber_view, read_suspend_arguments,
};
use super::generator_operation::read_generator_view;
use super::{CallFrame, CallTarget, FunctionHandle, ScriptRunner, TraceArgument};

/// `DEBUG_BACKTRACE_PROVIDE_OBJECT`.
const PROVIDE_OBJECT_OPTION: i64 = 1;
/// `DEBUG_BACKTRACE_IGNORE_ARGS`.
const IGNORE_ARGS_OPTION: i64 = 2;

/// What a trace entry and a description need of a frame, copied out of it
/// (a suspended frame is borrowed from its generator or fiber).
struct FrameSnapshot {
    function_handle: FunctionHandle,
    closure_label: Option<Rc<str>>,
    scope_class: Option<Rc<RuntimeClass>>,
    static_class: Option<Rc<RuntimeClass>>,
    static_scope_id: u32,
    this_object: Option<ObjectHandle>,
    argument_items: Vec<TraceArgument>,
    include_label: Option<(&'static str, PhpValue)>,
    /// Where the frame is now.
    executing_line: u32,
    /// Where it was called from.
    call_path: Rc<str>,
    call_line: u32,
}

impl FrameSnapshot {
    fn create_from(call_frame: &CallFrame) -> Self {
        Self {
            function_handle: call_frame.function_handle.clone(),
            closure_label: call_frame.closure_label.clone(),
            scope_class: call_frame.scope_class.clone(),
            static_class: call_frame.static_class.clone(),
            static_scope_id: call_frame.static_scope_id,
            this_object: call_frame.this_object.clone(),
            argument_items: call_frame.read_trace_argument_items(),
            include_label: call_frame.include_label.clone(),
            executing_line: read_frame_line(call_frame),
            call_path: call_frame.call_path.clone(),
            call_line: call_frame.call_line,
        }
    }

    fn get_function_name(&self) -> String {
        match (&self.closure_label, &self.include_label) {
            (Some(closure_label), _) => closure_label.to_string(),
            (None, Some((include_keyword, _))) => include_keyword.to_string(),
            (None, None) => {
                String::from_utf8_lossy(&self.function_handle.get_function().function_name)
                    .into_owned()
            }
        }
    }

    /// Frames a trace leaves out: the main script's, and an initializer's.
    fn is_hidden(&self) -> bool {
        self.function_handle.function_index.is_none()
            || self.function_handle.get_function().is_initializer
    }

    fn is_internal(&self) -> bool {
        self.function_handle.function_index.is_some()
            && self.function_handle.get_function().is_internal
    }
}

/// The line a frame is at: the instruction it runs (or will resume at).
fn read_frame_line(call_frame: &CallFrame) -> u32 {
    let compiled_function = call_frame.function_handle.get_function();
    if compiled_function.is_internal {
        return call_frame.call_line;
    }
    let line_items = &compiled_function.line_number_items;
    line_items
        .get(call_frame.instruction_index)
        .or_else(|| line_items.last())
        .copied()
        .unwrap_or(0)
}

impl ScriptRunner<'_> {
    /// `ReflectionGenerator`'s view of a generator (once it has finished,
    /// only its function).
    pub(super) fn describe_generator_object(
        &mut self,
        generator_object: &ObjectHandle,
    ) -> Option<GeneratorDescription> {
        let Some(generator_chain) = self.collect_generator_chain(generator_object) else {
            let origin_snapshot = read_generator_view(generator_object, |generator_view| {
                let generator_origin = generator_view.generator_origin;
                FrameSnapshot {
                    function_handle: generator_origin.function_handle.clone(),
                    closure_label: generator_origin.closure_label.clone(),
                    scope_class: generator_origin.scope_class.clone(),
                    static_class: generator_origin.scope_class.clone(),
                    static_scope_id: u32::MAX,
                    this_object: None,
                    argument_items: Vec::new(),
                    include_label: None,
                    executing_line: 0,
                    call_path: generator_origin.function_handle.unit_path.clone(),
                    call_line: 0,
                }
            })?;
            let function_target = self.make_snapshot_target(&origin_snapshot);
            let function_description = self.describe_function_target(&function_target)?;
            return Some(GeneratorDescription {
                is_closed: true,
                executing_file: String::new(),
                executing_line: 0,
                function_description,
                function_target,
                this_object: None,
                executing_generator: generator_object.clone(),
            });
        };
        let (_, outer_snapshot) = generator_chain.first()?;
        let executing_generator = generator_chain.last()?.0.clone();
        let executing_file = outer_snapshot.function_handle.unit_path.to_string();
        let executing_line = outer_snapshot.executing_line;
        let this_object = outer_snapshot.this_object.clone();
        let function_target = self.make_snapshot_target(outer_snapshot);
        let function_description: FunctionDescription =
            self.describe_function_target(&function_target)?;
        Some(GeneratorDescription {
            is_closed: false,
            executing_file,
            executing_line,
            function_description,
            function_target,
            this_object,
            executing_generator,
        })
    }

    /// `ReflectionGenerator::getTrace()`: its `yield from` chain, the
    /// innermost generator first; each is "called" from the line of the
    /// generator that delegates to it.
    pub(super) fn read_generator_trace_array(
        &self,
        generator_object: &ObjectHandle,
        trace_options: i64,
    ) -> PhpArray {
        let mut trace_array = PhpArray::create_empty();
        let Some(generator_chain) = self.collect_generator_chain(generator_object) else {
            return trace_array;
        };
        for chain_index in (0..generator_chain.len()).rev() {
            let call_location = chain_index.checked_sub(1).map(|outer_index| {
                let outer_snapshot = &generator_chain[outer_index].1;
                (
                    outer_snapshot.function_handle.unit_path.clone(),
                    outer_snapshot.executing_line,
                )
            });
            let _ = trace_array.push_value(make_entry_value(
                &generator_chain[chain_index].1,
                call_location,
                trace_options,
            ));
        }
        trace_array
    }

    /// `ReflectionFiber`'s view of a fiber. `current_frame` is the frame of
    /// the reflection method that asks.
    pub(super) fn describe_fiber_object(
        &self,
        current_frame: &CallFrame,
        fiber_object: &ObjectHandle,
    ) -> Option<FiberDescription> {
        let (fiber_stage, callable_value, suspended_top) =
            read_fiber_view(fiber_object, |fiber_stage, callable_value, frame_items| {
                (
                    fiber_stage,
                    callable_value.clone(),
                    frame_items
                        .last()
                        .map(|boxed_frame| FrameSnapshot::create_from(boxed_frame)),
                )
            })?;
        let top_snapshot = match fiber_stage {
            FiberStage::SuspendedNow => suspended_top,
            FiberStage::RunningNow => self
                .collect_running_fiber_frames(current_frame, fiber_object)
                .into_iter()
                .find(|frame_snapshot| {
                    !frame_snapshot.is_internal() && !frame_snapshot.is_hidden()
                }),
            FiberStage::NotStarted | FiberStage::Terminated => None,
        };
        Some(FiberDescription {
            fiber_status: match fiber_stage {
                FiberStage::NotStarted => FiberStatus::NotStarted,
                FiberStage::RunningNow => FiberStatus::RunningNow,
                FiberStage::SuspendedNow => FiberStatus::SuspendedNow,
                FiberStage::Terminated => FiberStatus::FiberTerminated,
            },
            executing_file: top_snapshot
                .as_ref()
                .map(|frame_snapshot| frame_snapshot.function_handle.unit_path.to_string()),
            executing_line: top_snapshot.map(|frame_snapshot| frame_snapshot.executing_line),
            callable_value,
        })
    }

    /// `ReflectionFiber::getTrace()`: the fiber's calls, innermost first
    /// (a suspended fiber's first is its `Fiber::suspend()`).
    pub(super) fn read_fiber_trace_array(
        &self,
        current_frame: &CallFrame,
        fiber_object: &ObjectHandle,
        trace_options: i64,
    ) -> PhpArray {
        let mut trace_array = PhpArray::create_empty();
        let Some((fiber_stage, suspended_items)) =
            read_fiber_view(fiber_object, |fiber_stage, _, frame_items| {
                let snapshot_items: Vec<FrameSnapshot> = frame_items
                    .iter()
                    .rev()
                    .map(|boxed_frame| FrameSnapshot::create_from(boxed_frame))
                    .collect();
                (fiber_stage, snapshot_items)
            })
        else {
            return trace_array;
        };
        let snapshot_items = match fiber_stage {
            FiberStage::SuspendedNow => {
                if let Some(top_snapshot) = suspended_items.first() {
                    let mut suspend_entry = PhpArray::create_empty();
                    let mut set_entry = |entry_name: &str, entry_value: PhpValue| {
                        suspend_entry
                            .set_value(ArrayKey::String(PhpString::from(entry_name)), entry_value);
                    };
                    set_entry(
                        "file",
                        PhpValue::from(&*top_snapshot.function_handle.unit_path),
                    );
                    set_entry(
                        "line",
                        PhpValue::Int(i64::from(top_snapshot.executing_line)),
                    );
                    set_entry("function", PhpValue::from("suspend"));
                    set_entry("class", PhpValue::from("Fiber"));
                    set_entry("type", PhpValue::from("::"));
                    if trace_options & IGNORE_ARGS_OPTION == 0 {
                        set_entry(
                            "args",
                            PhpValue::Array(PhpArray::create_list(read_suspend_arguments(
                                fiber_object,
                            ))),
                        );
                    }
                    let _ = trace_array.push_value(PhpValue::Array(suspend_entry));
                }
                suspended_items
            }
            FiberStage::RunningNow => {
                let snapshot_items = self.collect_running_fiber_frames(current_frame, fiber_object);
                // A fiber that runs another: its first entry is the
                // `Fiber->start()` (or `resume()`) call that runs it.
                if let Some((next_fiber, next_base)) =
                    find_next_fiber(&self.fiber_context_items, fiber_object)
                    && let Some(resume_entry) = self
                        .frame_items
                        .get(next_base)
                        .and_then(|base_frame| base_frame.resume_trace_entry.as_ref())
                {
                    let next_snapshot = FrameSnapshot {
                        closure_label: Some(Rc::from(resume_entry.function_name.as_str())),
                        scope_class: self.find_class(b"Fiber"),
                        this_object: Some(next_fiber),
                        argument_items: resume_entry.argument_items.clone(),
                        ..FrameSnapshot::create_from(current_frame)
                    };
                    let _ = trace_array.push_value(make_entry_value(
                        &next_snapshot,
                        resume_entry
                            .file_path
                            .clone()
                            .map(|file_path| (file_path, resume_entry.line_number)),
                        trace_options,
                    ));
                }
                snapshot_items
            }
            FiberStage::NotStarted | FiberStage::Terminated => return trace_array,
        };
        // The base frame was called by `Fiber::start()`: no file and line.
        let frame_count = snapshot_items.len();
        for (frame_index, frame_snapshot) in snapshot_items.iter().enumerate() {
            if frame_snapshot.is_hidden() && frame_snapshot.include_label.is_none() {
                continue;
            }
            let is_called_internally = snapshot_items
                .get(frame_index + 1)
                .is_some_and(FrameSnapshot::is_internal);
            let call_location = (frame_index + 1 < frame_count && !is_called_internally)
                .then(|| (frame_snapshot.call_path.clone(), frame_snapshot.call_line));
            let _ = trace_array.push_value(make_entry_value(
                frame_snapshot,
                call_location,
                trace_options,
            ));
        }
        trace_array
    }

    /// A generator and the generators it delegates to, the outermost
    /// first; `None` when it has finished.
    fn collect_generator_chain(
        &self,
        generator_object: &ObjectHandle,
    ) -> Option<Vec<(ObjectHandle, FrameSnapshot)>> {
        let mut generator_chain = Vec::new();
        let mut next_generator = Some(generator_object.clone());
        while let Some(chain_generator) = next_generator {
            let (frame_snapshot, inner_generator) =
                read_generator_view(&chain_generator, |generator_view| {
                    if generator_view.is_finished {
                        return None;
                    }
                    let generator_frame = match generator_view.suspended_frame {
                        Some(suspended_frame) => suspended_frame,
                        None => self.frame_items.get(generator_view.running_depth?)?,
                    };
                    let mut frame_snapshot = FrameSnapshot::create_from(generator_frame);
                    // Before it runs, it is at its declaration (php-src's
                    // first opcode).
                    if generator_view.is_created {
                        frame_snapshot.executing_line =
                            generator_frame.function_handle.get_function().declared_line;
                    }
                    Some((frame_snapshot, generator_view.inner_generator))
                })??;
            generator_chain.push((chain_generator, frame_snapshot));
            next_generator = inner_generator;
        }
        Some(generator_chain)
    }

    /// A running fiber's frames, the innermost first (from the asking
    /// reflection method's own frame when the fiber is the innermost one).
    fn collect_running_fiber_frames(
        &self,
        current_frame: &CallFrame,
        fiber_object: &ObjectHandle,
    ) -> Vec<FrameSnapshot> {
        let Some((frame_range, is_innermost)) = find_fiber_frame_range(
            &self.fiber_context_items,
            self.frame_items.len(),
            fiber_object,
        ) else {
            return Vec::new();
        };
        let mut snapshot_items = Vec::new();
        if is_innermost {
            snapshot_items.push(FrameSnapshot::create_from(current_frame));
        }
        if let Some(frame_slice) = self.frame_items.get(frame_range) {
            snapshot_items.extend(
                frame_slice
                    .iter()
                    .rev()
                    .map(|boxed_frame| FrameSnapshot::create_from(boxed_frame)),
            );
        }
        snapshot_items
    }

    /// What reflection calls a frame's function by: a closure's frame
    /// gets a new `Closure` for its function (the frame keeps none).
    fn make_snapshot_target(&mut self, frame_snapshot: &FrameSnapshot) -> FunctionTarget {
        let compiled_function = frame_snapshot.function_handle.get_function();
        if let Some(closure_label) = &frame_snapshot.closure_label {
            let closure_object = self.create_closure_object(ClosureData {
                call_target: CallTarget::User(frame_snapshot.function_handle.clone()),
                bound_this: frame_snapshot.this_object.clone(),
                scope_class: frame_snapshot.scope_class.clone(),
                called_class: frame_snapshot.static_class.clone(),
                captured_items: RefCell::new(Vec::new()),
                static_scope_id: frame_snapshot.static_scope_id,
                is_static: false,
                function_label: closure_label.clone(),
                magic_name: None,
                is_from_callable: false,
                unit_path: frame_snapshot.function_handle.unit_path.clone(),
            });
            return FunctionTarget::ClosureObject(closure_object);
        }
        let function_name = PhpString::from(&compiled_function.function_name[..]);
        match &frame_snapshot.scope_class {
            Some(scope_class) => FunctionTarget::ClassMethod {
                class_name: scope_class.class_name.clone(),
                method_name: function_name,
            },
            None => FunctionTarget::NamedFunction(function_name),
        }
    }
}

/// One `debug_backtrace()` entry: `file` and `line` (where it was called
/// from, when known), `function`, `class`, `object`, `type`, `args`.
fn make_entry_value(
    frame_snapshot: &FrameSnapshot,
    call_location: Option<(Rc<str>, u32)>,
    trace_options: i64,
) -> PhpValue {
    let mut entry_array = PhpArray::create_empty();
    let mut set_entry = |entry_name: &str, entry_value: PhpValue| {
        entry_array.set_value(ArrayKey::String(PhpString::from(entry_name)), entry_value);
    };
    if let Some((file_path, line_number)) = call_location {
        set_entry("file", PhpValue::from(&*file_path));
        set_entry("line", PhpValue::Int(i64::from(line_number)));
    }
    if let Some((_, include_path)) = &frame_snapshot.include_label {
        if trace_options & IGNORE_ARGS_OPTION == 0 {
            set_entry(
                "args",
                PhpValue::Array(PhpArray::create_list(vec![include_path.clone()])),
            );
        }
        set_entry(
            "function",
            PhpValue::from(frame_snapshot.get_function_name().as_str()),
        );
        return PhpValue::Array(entry_array);
    }
    set_entry(
        "function",
        PhpValue::from(frame_snapshot.get_function_name().as_str()),
    );
    if let Some(scope_class) = &frame_snapshot.scope_class {
        set_entry("class", PhpValue::String(scope_class.class_name.clone()));
        if let Some(this_object) = &frame_snapshot.this_object
            && trace_options & PROVIDE_OBJECT_OPTION != 0
        {
            set_entry("object", PhpValue::Object(this_object.clone()));
        }
        set_entry(
            "type",
            PhpValue::from(if frame_snapshot.this_object.is_some() {
                "->"
            } else {
                "::"
            }),
        );
    }
    if trace_options & IGNORE_ARGS_OPTION == 0 {
        let mut argument_array = PhpArray::create_empty();
        for trace_argument in &frame_snapshot.argument_items {
            let argument_value = if trace_argument.is_sensitive {
                wrap_sensitive_value(trace_argument.argument_value.clone())
            } else {
                trace_argument.argument_value.clone()
            };
            match &trace_argument.argument_name {
                Some(argument_name) => argument_array.set_value(
                    ArrayKey::String(PhpString::from(&argument_name[..])),
                    argument_value,
                ),
                None => {
                    let _ = argument_array.push_value(argument_value);
                }
            }
        }
        set_entry("args", PhpValue::Array(argument_array));
    }
    PhpValue::Array(entry_array)
}
