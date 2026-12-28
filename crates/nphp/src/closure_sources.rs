//! Which of the program's functions a value may be (epic 19, story 5):
//! `$add = function (...) { ... }; $add(1);` calls that one, and most
//! likely nothing else. A call of a value looks whether it is one of these
//! before it looks for any function, and then runs a copy of the body
//! ([`crate::script_bytecode`]). It is only what is likely: the call looks
//! at the value it has.

use std::collections::BTreeMap;

use crate::program_walk::{
    TreePart, visit_expression_parts, visit_statement_parts, visit_target_parts,
};
use crate::script_program::{
    AssignTarget, CapturedValue, ScriptConstant, ScriptExpression, ScriptProgram, ScriptStatement,
};

/// How many functions a value is looked at as, at most: one that may be
/// more of them is found as any other.
const MAX_LIKELY_FUNCTIONS: usize = 4;

/// How often the program is read: each time, what is known goes one
/// assignment, one call or one `return` further.
const MAX_READ_ROUNDS: usize = 4;

/// How many levels of an expression are looked at for what it gives.
const MAX_VALUE_DEPTH: usize = 16;

/// Something that holds values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ValueHolder {
    /// A variable, by its slot, with the function it is in: `None` for one
    /// of the script's own.
    ScopeVariable(Option<u32>, usize),
    /// What a function gives.
    ReturnedValue(u32),
}

/// The functions a value may be, or that its elements may be.
#[derive(Debug, Clone, Default, PartialEq)]
struct LikelyFunctions {
    /// By index, in the order they are found.
    function_items: Vec<u32>,
    /// Whether there are more than [`MAX_LIKELY_FUNCTIONS`].
    is_any: bool,
}

impl LikelyFunctions {
    /// Gives whether it adds one.
    fn add_items(&mut self, other_functions: &LikelyFunctions) -> bool {
        let known_count = self.function_items.len();
        let was_any = self.is_any;
        self.is_any |= other_functions.is_any;
        for &function_index in &other_functions.function_items {
            if self.is_any {
                break;
            }
            if self.function_items.contains(&function_index) {
                continue;
            }
            self.function_items.push(function_index);
            self.is_any = self.function_items.len() > MAX_LIKELY_FUNCTIONS;
        }
        if self.is_any {
            self.function_items.clear();
            return !was_any;
        }
        self.function_items.len() != known_count
    }
}

/// What each variable and each function's result may be.
#[derive(Debug, Default)]
pub struct ClosureSources {
    holder_items: BTreeMap<ValueHolder, LikelyFunctions>,
    /// The functions by their names in small letters.
    function_names: BTreeMap<Vec<u8>, u32>,
    /// The variables a closure's function has from the closure, for each
    /// function.
    captured_slot_items: Vec<Vec<usize>>,
    /// The function a call of each runs.
    call_index_items: Vec<u32>,
    /// Whether each is on from the start, and nothing else can have its
    /// name.
    started_items: Vec<bool>,
    has_changed: bool,
}

impl ClosureSources {
    /// Reads the program, whose calls and variables are as the reader gave
    /// them.
    pub fn read_program(script_program: &mut ScriptProgram) -> ClosureSources {
        let mut closure_sources = ClosureSources::default();
        for (function_index, script_function) in script_program.function_items.iter().enumerate() {
            let function_body = script_function.function_body.as_ref();
            closure_sources
                .captured_slot_items
                .push(function_body.map_or_else(Vec::new, |function_body| {
                    function_body
                        .captured_items
                        .iter()
                        .map(|captured_variable| captured_variable.variable_slot)
                        .collect()
                }));
            closure_sources
                .call_index_items
                .push(script_function.call_index as u32);
            closure_sources
                .started_items
                .push(script_function.is_on_from_start() && !script_function.is_contested);
            if !script_function.is_unnamed && function_body.is_some() {
                closure_sources
                    .function_names
                    .entry(
                        script_function
                            .function_name
                            .to_ascii_lowercase()
                            .into_bytes(),
                    )
                    .or_insert(function_index as u32);
            }
        }
        for _ in 0..MAX_READ_ROUNDS {
            closure_sources.has_changed = false;
            for script_file in &mut script_program.file_items {
                let scope_function = script_file
                    .frame_function
                    .map(|function_index| function_index as u32);
                closure_sources.read_statements(scope_function, &mut script_file.statement_list);
            }
            for (function_index, script_function) in
                script_program.function_items.iter_mut().enumerate()
            {
                if let Some(function_body) = &mut script_function.function_body {
                    closure_sources.read_statements(
                        Some(function_index as u32),
                        &mut function_body.statement_list,
                    );
                }
            }
            if !closure_sources.has_changed {
                break;
            }
        }
        closure_sources
    }

    /// The program's functions that a value of the scope of
    /// `scope_function` is most likely one of, by index; none when nothing
    /// says so.
    pub fn list_likely(
        &self,
        scope_function: Option<u32>,
        script_expression: &ScriptExpression,
    ) -> Vec<u32> {
        self.find_functions(scope_function, script_expression)
            .function_items
    }

    /// The function `name(...)` names, by index, when it is on from the
    /// start.
    pub fn find_started(&self, name_value: &ScriptExpression) -> Option<u32> {
        let ScriptExpression::ConstantValue(ScriptConstant::TextBytes(name_bytes)) = name_value
        else {
            return None;
        };
        let lower_name = name_bytes
            .strip_prefix(b"\\")
            .unwrap_or(name_bytes)
            .to_ascii_lowercase();
        let named_index = *self.function_names.get(&lower_name)?;
        let function_index = self.call_index_items[named_index as usize];
        self.started_items[function_index as usize].then_some(function_index)
    }

    fn read_statements(
        &mut self,
        scope_function: Option<u32>,
        statement_list: &mut [ScriptStatement],
    ) {
        visit_statement_parts(statement_list, &mut |tree_part| {
            self.read_part(scope_function, tree_part);
        });
        self.read_results(scope_function, statement_list);
    }

    /// What `return` gives, and `foreach` its variable.
    fn read_results(
        &mut self,
        scope_function: Option<u32>,
        statement_list: &mut [ScriptStatement],
    ) {
        for script_statement in statement_list {
            match script_statement {
                ScriptStatement::ReturnValue {
                    return_value: Some(return_value),
                    ..
                } => {
                    if let Some(function_index) = scope_function {
                        let given_functions = self.find_functions(scope_function, return_value);
                        self.add_functions(
                            ValueHolder::ReturnedValue(function_index),
                            &given_functions,
                        );
                    }
                }
                ScriptStatement::WalkArray {
                    walked_value,
                    value_target,
                    ..
                } => {
                    let walked_functions = self.find_functions(scope_function, walked_value);
                    self.add_target(scope_function, value_target, &walked_functions);
                }
                _ => {}
            }
            for body_list in script_statement.list_inner_lists() {
                self.read_results(scope_function, body_list);
            }
        }
    }

    fn read_part(&mut self, scope_function: Option<u32>, tree_part: TreePart<'_>) {
        match tree_part {
            TreePart::ValueExpression(script_expression) => {
                self.read_expression(scope_function, script_expression);
                visit_expression_parts(script_expression, &mut |inner_part| {
                    self.read_part(scope_function, inner_part);
                });
            }
            TreePart::WrittenTarget(assign_target) => {
                visit_target_parts(assign_target, &mut |inner_part| {
                    self.read_part(scope_function, inner_part);
                });
            }
        }
    }

    /// What an expression gives a variable, a parameter or a closure.
    fn read_expression(
        &mut self,
        scope_function: Option<u32>,
        script_expression: &ScriptExpression,
    ) {
        match script_expression {
            ScriptExpression::AssignVariable {
                variable_slot,
                assigned_value,
                ..
            } => {
                let given_functions = self.find_functions(scope_function, assigned_value);
                self.add_functions(
                    ValueHolder::ScopeVariable(scope_function, *variable_slot),
                    &given_functions,
                );
            }
            ScriptExpression::AssignOffset {
                assign_target,
                assigned_value: given_value,
            }
            | ScriptExpression::FillAssign {
                assign_target,
                filling_value: given_value,
                ..
            } => {
                let given_functions = self.find_functions(scope_function, given_value);
                self.add_target(scope_function, assign_target, &given_functions);
            }
            ScriptExpression::CreateClosure(closure_creation) => {
                let function_index = closure_creation.function_index;
                let captured_slots = self.captured_slot_items[function_index].clone();
                for (captured_slot, captured_value) in captured_slots
                    .into_iter()
                    .zip(&closure_creation.value_items)
                {
                    let (CapturedValue::GivenValue(given_value)
                    | CapturedValue::ValueIfSet(given_value)
                    | CapturedValue::NewReference(given_value)) = captured_value;
                    let given_functions = self.find_functions(scope_function, given_value);
                    self.add_functions(
                        ValueHolder::ScopeVariable(Some(function_index as u32), captured_slot),
                        &given_functions,
                    );
                }
            }
            ScriptExpression::CallFunction {
                function_index,
                argument_items,
                ..
            } => {
                let called_index = self.call_index_items[*function_index];
                self.read_arguments(scope_function, called_index, argument_items);
            }
            ScriptExpression::CallByName {
                name_value,
                argument_items,
                ..
            } => {
                let called_functions = self.find_functions(scope_function, name_value);
                for called_index in called_functions.function_items {
                    self.read_arguments(scope_function, called_index, argument_items);
                }
            }
            _ => {}
        }
    }

    /// The values of a call, by their places.
    fn read_arguments(
        &mut self,
        scope_function: Option<u32>,
        called_index: u32,
        argument_items: &[ScriptExpression],
    ) {
        for (argument_index, argument_value) in argument_items.iter().enumerate() {
            if matches!(argument_value, ScriptExpression::SpreadValue { .. }) {
                break;
            }
            let given_functions = self.find_functions(scope_function, argument_value);
            self.add_functions(
                ValueHolder::ScopeVariable(Some(called_index), argument_index),
                &given_functions,
            );
        }
    }

    /// The variable a value goes into, or whose element it is.
    fn add_target(
        &mut self,
        scope_function: Option<u32>,
        assign_target: &AssignTarget,
        given_functions: &LikelyFunctions,
    ) {
        match assign_target {
            AssignTarget::VariableSlot(variable_slot) => self.add_functions(
                ValueHolder::ScopeVariable(scope_function, *variable_slot),
                given_functions,
            ),
            AssignTarget::TextOffset {
                base_target: inner_target,
                ..
            }
            | AssignTarget::SharedTarget(inner_target) => {
                self.add_target(scope_function, inner_target, given_functions);
            }
            AssignTarget::NamedVariable { .. } | AssignTarget::ElementList { .. } => {}
        }
    }

    fn add_functions(&mut self, value_holder: ValueHolder, given_functions: &LikelyFunctions) {
        if given_functions.function_items.is_empty() && !given_functions.is_any {
            return;
        }
        let held_functions = self.holder_items.entry(value_holder).or_default();
        self.has_changed |= held_functions.add_items(given_functions);
    }

    /// The functions a value, or an element of it, may be.
    fn find_functions(
        &self,
        scope_function: Option<u32>,
        script_expression: &ScriptExpression,
    ) -> LikelyFunctions {
        self.find_inner(scope_function, script_expression, MAX_VALUE_DEPTH)
    }

    /// [`Self::find_functions`] of a value `depth_left` levels of values may
    /// be in: a longer one says nothing.
    fn find_inner(
        &self,
        scope_function: Option<u32>,
        script_expression: &ScriptExpression,
        depth_left: usize,
    ) -> LikelyFunctions {
        let Some(depth_left) = depth_left.checked_sub(1) else {
            return LikelyFunctions::default();
        };
        let find_held = |value_holder| {
            self.holder_items
                .get(&value_holder)
                .cloned()
                .unwrap_or_default()
        };
        let find_all = |inner_items: &[&ScriptExpression]| {
            let mut found_functions = LikelyFunctions::default();
            for inner_value in inner_items {
                found_functions.add_items(&self.find_inner(
                    scope_function,
                    inner_value,
                    depth_left,
                ));
            }
            found_functions
        };
        let known_function = |function_index: u32| LikelyFunctions {
            function_items: vec![function_index],
            is_any: false,
        };
        match script_expression {
            ScriptExpression::CreateClosure(closure_creation) => {
                known_function(closure_creation.function_index as u32)
            }
            ScriptExpression::FunctionValue { name_value, .. } => match &**name_value {
                ScriptExpression::ConstantValue(ScriptConstant::TextBytes(name_bytes)) => {
                    let lower_name = name_bytes
                        .strip_prefix(b"\\")
                        .unwrap_or(name_bytes)
                        .to_ascii_lowercase();
                    self.function_names
                        .get(&lower_name)
                        .map_or_else(LikelyFunctions::default, |&function_index| {
                            known_function(function_index)
                        })
                }
                called_value => self.find_inner(scope_function, called_value, depth_left),
            },
            ScriptExpression::VariableRead { variable_slot, .. }
            | ScriptExpression::SharedName { variable_slot, .. }
            | ScriptExpression::ShareVariable { variable_slot } => {
                find_held(ValueHolder::ScopeVariable(scope_function, *variable_slot))
            }
            ScriptExpression::VariableByName {
                name_value: inner_value,
                ..
            }
            | ScriptExpression::AssignVariable {
                assigned_value: inner_value,
                ..
            }
            | ScriptExpression::ReadOffset {
                container_value: inner_value,
                ..
            } => match &**inner_value {
                // `$$name` where the name is a value of its own.
                ScriptExpression::VariableRead { .. }
                    if matches!(script_expression, ScriptExpression::VariableByName { .. }) =>
                {
                    LikelyFunctions::default()
                }
                inner_value => self.find_inner(scope_function, inner_value, depth_left),
            },
            ScriptExpression::ArrayLiteral { element_items, .. } => {
                let mut found_functions = LikelyFunctions::default();
                for array_element in element_items {
                    found_functions.add_items(&self.find_inner(
                        scope_function,
                        &array_element.element_value,
                        depth_left,
                    ));
                }
                found_functions
            }
            ScriptExpression::ChooseValue {
                condition_value,
                chosen_value,
                other_value,
                ..
            } => find_all(&[
                chosen_value.as_deref().unwrap_or(condition_value),
                other_value,
            ]),
            ScriptExpression::FallbackValue {
                checked_value,
                other_value,
            } => find_all(&[checked_value, other_value]),
            ScriptExpression::MatchValue { arm_items, .. } => {
                let arm_values: Vec<&ScriptExpression> = arm_items
                    .iter()
                    .map(|match_arm| &match_arm.arm_value)
                    .collect();
                find_all(&arm_values)
            }
            ScriptExpression::CallFunction { function_index, .. } => find_held(
                ValueHolder::ReturnedValue(self.call_index_items[*function_index]),
            ),
            ScriptExpression::CallByName { name_value, .. } => {
                let mut found_functions = LikelyFunctions::default();
                for called_index in self
                    .find_inner(scope_function, name_value, depth_left)
                    .function_items
                {
                    found_functions.add_items(&find_held(ValueHolder::ReturnedValue(called_index)));
                }
                found_functions
            }
            ScriptExpression::PipeValue { piped_call, .. } => {
                self.find_inner(scope_function, piped_call, depth_left)
            }
            _ => LikelyFunctions::default(),
        }
    }
}

#[cfg(test)]
mod closure_sources_test {
    use super::*;
    use crate::script_reader::read_script_source;

    /// The functions each of the script's own variables named here may be.
    fn list_variables(script_source: &[u8], name_items: &[&str]) -> Vec<Vec<u32>> {
        let mut script_program =
            read_script_source(script_source, "closure_sources.php").expect("valid");
        let closure_sources = ClosureSources::read_program(&mut script_program);
        name_items
            .iter()
            .map(|variable_name| {
                let variable_slot = script_program
                    .variable_names
                    .find_slot(variable_name)
                    .expect("a variable of the script");
                closure_sources
                    .holder_items
                    .get(&ValueHolder::ScopeVariable(None, variable_slot))
                    .map_or_else(Vec::new, |likely_functions| {
                        likely_functions.function_items.clone()
                    })
            })
            .collect()
    }

    #[test]
    fn follow_values_to_variables() {
        assert_eq!(
            list_variables(
                b"<?php
function add_step($size) { return $size + 3; }
function make_adder($step) { return fn($size) => $size + $step; }
$named = add_step(...);
$made = make_adder(2);
$copied = $named;
$listed = ['a' => $made, 'b' => $copied];
$picked = $listed['a'];
$number = 5;
",
                &["named", "made", "copied", "picked", "number"],
            ),
            [vec![0], vec![2], vec![0], vec![0, 2], vec![]]
        );
    }

    #[test]
    fn leave_variables_of_many_functions() {
        assert_eq!(
            list_variables(
                b"<?php
$few = fn() => 1; $few = fn() => 2;
$many = fn() => 1; $many = fn() => 2; $many = fn() => 3; $many = fn() => 4; $many = fn() => 5;
",
                &["few", "many"],
            ),
            [vec![0, 1], vec![]]
        );
    }
}
