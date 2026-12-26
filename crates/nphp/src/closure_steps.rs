//! The steps of closures (epic 19, story 5): what makes one, gives its
//! function the values it took along, and finds the function that a call
//! of one runs.

use super::{ScriptInterpreter, *};
use crate::closure_blocks::{ClosureValue, ClosureView};
use crate::script_bytecode::ClosureStep;
use crate::value_rules::find_closure_address;

/// The first bytes of the names that find functions no script can name: a
/// closure's in code from `eval`, and any of the script's own by its
/// number.
const ARRIVED_CLOSURE_MARK: &str = "\0e";
const HOST_NUMBER_MARK: &str = "\0h";

/// The name a function of the script is found by in code from `eval`, for
/// a closure that knows its number.
fn create_number_name(function_number: i64) -> Box<[u8]> {
    format!("{HOST_NUMBER_MARK}{function_number}")
        .into_bytes()
        .into()
}

/// The number in [`create_number_name`]'s name; `None` for any other.
pub(crate) fn read_number_name(lower_name: &[u8]) -> Option<i64> {
    let number_digits = lower_name.strip_prefix(HOST_NUMBER_MARK.as_bytes())?;
    core::str::from_utf8(number_digits).ok()?.parse().ok()
}

/// Whether a name is one of these, which `get_defined_functions` doesn't
/// give and no script finds.
pub(crate) fn is_hidden_name(lower_name: &[u8]) -> bool {
    lower_name.starts_with(ARRIVED_CLOSURE_MARK.as_bytes())
        || lower_name.starts_with(HOST_NUMBER_MARK.as_bytes())
}

impl ScriptInterpreter<'_> {
    /// One of the steps, whose value goes into `target_slot`.
    #[inline(never)]
    pub(super) fn use_closure(
        &mut self,
        target_slot: u32,
        closure_step: ClosureStep,
    ) -> Result<(), InstructionFailure> {
        let given_value = match closure_step {
            ClosureStep::CreateClosure {
                function_index,
                first_slot,
                value_count,
            } => {
                let program_mark = match self.arrived_program {
                    Some(_) => self.mark_arrived_closure(function_index),
                    None => 0,
                };
                let closure_value = ClosureValue::create_closure(
                    i64::from(function_index),
                    program_mark,
                    false,
                    value_count as usize,
                )
                .ok_or_else(create_text_failure)?;
                for value_index in 0..value_count {
                    let taken_value = self.take_slot(first_slot + value_index);
                    let item_value = create_item(taken_value).ok_or_else(create_text_failure)?;
                    closure_value.write_value(value_index as usize, item_value);
                }
                ScriptValue::ClosureItem(closure_value)
            }
            ClosureStep::GiveFunction { callee_slot } => {
                let function_number = self.read_callee(callee_slot);
                match self.view_numbered(function_number) {
                    Some(closure_view) => ScriptValue::ClosureItem(closure_view.share_closure()),
                    None => {
                        let (function_number, program_mark) = self.name_function(function_number);
                        ScriptValue::ClosureItem(
                            ClosureValue::create_closure(function_number, program_mark, true, 0)
                                .ok_or_else(create_text_failure)?,
                        )
                    }
                }
            }
            ClosureStep::CopyIfSet { source_slot } => {
                match &self.slot_cells[source_slot as usize] {
                    ScriptValue::SharedValue(shared_value) => {
                        read_item(shared_value.find_value()).ok_or_else(create_text_failure)?
                    }
                    source_value => source_value.clone(),
                }
            }
            ClosureStep::WrapValue => {
                shared_steps::share_cell(&mut self.slot_cells[target_slot as usize])?;
                return Ok(());
            }
            ClosureStep::ReadNumber { callee_slot } => {
                let function_number = self.read_callee(callee_slot);
                ScriptValue::IntegerNumber(self.resolve_closure(function_number))
            }
            ClosureStep::TakeValue { value_index, .. } => {
                // Safety: whoever called the function keeps the closure
                // until its values are taken.
                let closure_view = unsafe { ClosureView::from_address(self.read_called_closure()) };
                read_item(closure_view.find_value(value_index as usize))
                    .ok_or_else(create_text_failure)?
            }
        };
        self.write_slot(target_slot, given_value);
        Ok(())
    }

    /// The number of the function to call for the number a call found
    /// (`function_number`): a closure's is the one it calls, which takes
    /// the closure's values when it starts.
    #[inline(always)]
    pub(super) fn enter_closure(&mut self, function_number: i64) -> i64 {
        let Some(closure_address) = find_closure_address(function_number) else {
            return function_number;
        };
        self.write_called_closure(closure_address);
        self.resolve_closure(function_number)
    }

    /// [`Self::enter_closure`] with no call of it.
    pub(super) fn resolve_closure(&mut self, function_number: i64) -> i64 {
        let Some(closure_view) = self.view_numbered(function_number) else {
            return function_number;
        };
        let closure_number = closure_view.find_number();
        let program_mark = closure_view.find_program();
        if program_mark == 0 {
            // The script's own functions are another program's for code
            // from `eval`.
            return match self.arrived_program {
                Some(_) if is_script_number(closure_number) => {
                    self.find_hidden_function(&create_number_name(closure_number))
                }
                _ => closure_number,
            };
        }
        let closure_name =
            self.shared_world.borrow().closure_name_items[program_mark as usize - 1].clone();
        if let Some(function_index) = self.find_arrived_function(&closure_name) {
            self.function_switch_items[function_index] = true;
            return function_index as i64;
        }
        if is_hidden_name(&closure_name) {
            return self.find_hidden_function(&closure_name);
        }
        self.find_own_number(&closure_name)
            .or_else(|| self.find_outside_function(&closure_name))
            .expect("a function that was found stays")
    }

    /// The number of a function this program has, or one of nphp's own, by
    /// its name in lower case, when a call can find it now.
    pub(super) fn find_own_number(&mut self, lower_name: &[u8]) -> Option<i64> {
        if self.arrived_program.is_none()
            && let Some(function_number) = read_number_name(lower_name)
        {
            return Some(function_number);
        }
        let function_name_map = self.function_name_map.get_or_insert_with(|| {
            Box::new(create_function_name_map(
                self.script_program,
                &self.function_switch_items,
            ))
        });
        find_switched_function(function_name_map, &self.function_switch_items, lower_name)
    }

    /// The closure whose value a call takes along, while its function
    /// starts.
    #[cfg(not(nphp_runtime))]
    #[inline(always)]
    pub(super) fn read_called_closure(&self) -> u64 {
        self.shared_world.borrow().called_closure
    }

    #[cfg(not(nphp_runtime))]
    #[inline(always)]
    pub(super) fn write_called_closure(&self, closure_address: u64) {
        self.shared_world.borrow_mut().called_closure = closure_address;
    }

    /// In a compiled program, the program's own place of it.
    #[cfg(nphp_runtime)]
    pub(super) fn read_called_closure(&self) -> u64 {
        // Safety: the field is in the program's memory, which this one
        // thread reads and writes.
        unsafe { *(crate::native_layout::CALLED_CLOSURE_ADDRESS as *const u64) }
    }

    #[cfg(nphp_runtime)]
    pub(super) fn write_called_closure(&self, closure_address: u64) {
        // Safety: as above.
        unsafe { *(crate::native_layout::CALLED_CLOSURE_ADDRESS as *mut u64) = closure_address };
    }

    /// The function's number that a call found into `callee_slot`.
    fn read_callee(&self, callee_slot: u32) -> i64 {
        match self.slot_cells[callee_slot as usize] {
            ScriptValue::IntegerNumber(function_number) => function_number,
            _ => unreachable!("a call by name has found its function"),
        }
    }

    /// The closure a found number is of.
    fn view_numbered<'closure>(&self, function_number: i64) -> Option<ClosureView<'closure>> {
        // Safety: whoever found the number keeps the closure until the
        // call.
        find_closure_address(function_number)
            .map(|closure_address| unsafe { ClosureView::from_address(closure_address) })
    }

    /// The number of a function by a name only nphp gives it: of the
    /// script that runs this code, or of other code that arrived.
    fn find_hidden_function(&mut self, hidden_name: &[u8]) -> i64 {
        match self.outside_function_map.get(hidden_name) {
            Some(&function_number) => function_number,
            None => self.add_outside_function(hidden_name),
        }
    }

    /// The mark of the closures of this program's function
    /// `function_index`, for a program that is code from `eval`: other
    /// programs find the function by the name it is given here.
    fn mark_arrived_closure(&mut self, function_index: u32) -> u32 {
        let arrived_program = self
            .arrived_program
            .expect("the program is one that arrived");
        let program_address = Rc::as_ptr(arrived_program) as usize;
        let closure_name: Box<[u8]> =
            format!("{ARRIVED_CLOSURE_MARK}{program_address}:{function_index}")
                .into_bytes()
                .into();
        let mut shared_world = self.shared_world.borrow_mut();
        let program_mark = shared_world.mark_closure_name(&closure_name);
        let declared_order = shared_world.eval_function_map.len() as u32;
        if !shared_world.eval_function_map.contains_key(&closure_name) {
            shared_world.eval_function_map.insert(
                closure_name,
                EvalFunction {
                    prepared_program: Rc::clone(arrived_program),
                    function_index,
                    declared_order,
                },
            );
        }
        program_mark
    }

    /// The number and the program's mark by which every program finds the
    /// function this one's `function_number` is of.
    fn name_function(&mut self, function_number: i64) -> (i64, u32) {
        let lower_name: Box<[u8]> = if function_number >= OUTSIDE_FUNCTION_BASE
            && let Some(outside_name) = self
                .outside_name_items
                .get((function_number - OUTSIDE_FUNCTION_BASE) as usize)
        {
            outside_name.clone()
        } else if self.arrived_program.is_some() && is_script_number(function_number) {
            self.script_program.function_items[function_number as usize]
                .function_name
                .to_ascii_lowercase()
                .into_bytes()
                .into()
        } else {
            return (function_number, 0);
        };
        let program_mark = self
            .shared_world
            .borrow_mut()
            .mark_closure_name(&lower_name);
        (0, program_mark)
    }
}

impl SharedWorld {
    /// The name [`Self::mark_closure_name`] gave a mark for.
    #[cfg(nphp_runtime)]
    pub(crate) fn find_closure_name(&self, program_mark: u32) -> Option<&[u8]> {
        let name_index = (program_mark as usize).checked_sub(1)?;
        Some(self.closure_name_items.get(name_index)?)
    }

    /// The mark of closures whose function has this name: one more than
    /// its place in the list. Those marked last are looked at first.
    pub(crate) fn mark_closure_name(&mut self, closure_name: &[u8]) -> u32 {
        let name_items = &mut self.closure_name_items;
        let name_index = name_items
            .iter()
            .rposition(|marked_name| **marked_name == *closure_name)
            .unwrap_or_else(|| {
                name_items.push(closure_name.into());
                name_items.len() - 1
            });
        name_index as u32 + 1
    }
}
