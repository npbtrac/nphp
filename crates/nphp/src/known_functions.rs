//! Which functions a value that is called surely is one of (epic 19, story
//! 5). A call that finds its function while the script runs may find one
//! with a parameter `&$name`, and the variables it gives would all need a
//! reference for that. Most often it can't: `$add = function ($size) { ... };`
//! is the only thing the script gives `$add`. What is said here holds
//! always, unlike what [`crate::closure_sources`] finds.

use std::collections::{BTreeMap, BTreeSet};

use crate::program_walk::{
    TreePart, visit_expression_parts, visit_statement_parts, visit_target_parts,
};
use crate::script_program::{
    AssignTarget, ScriptConstant, ScriptExpression, ScriptProgram, ScriptStatement,
};
use crate::value_rules::ScopeUse;

/// How often the program is read at most. When there is more to find then,
/// nothing is known.
const MAX_READ_ROUNDS: usize = 6;

/// How many levels of an expression are looked at.
const MAX_VALUE_DEPTH: usize = 16;

/// Something that holds values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum KnownHolder {
    /// A variable, by its slot, with the function it is in: `None` for one
    /// of the script's own.
    ScopeVariable(Option<usize>, usize),
    /// Any variable of a scope: what is written by a name that is worked
    /// out (`$$name = <value>`).
    AnyVariable(Option<usize>),
    /// What a function gives.
    ReturnedValue(usize),
}

/// Every function a call of a value, or of an element of it, can run.
#[derive(Debug, Clone, Default, PartialEq)]
struct CalledFunctions {
    function_items: BTreeSet<usize>,
    /// Whether the value may be a string: its characters are names too.
    has_text: bool,
    /// Whether it may be any function.
    is_any: bool,
}

impl CalledFunctions {
    const ANY_FUNCTION: CalledFunctions = CalledFunctions {
        function_items: BTreeSet::new(),
        has_text: true,
        is_any: true,
    };

    /// Gives whether it adds something.
    fn add_items(&mut self, other_functions: &CalledFunctions) -> bool {
        if self.is_any {
            return false;
        }
        if other_functions.is_any {
            *self = CalledFunctions::ANY_FUNCTION;
            return true;
        }
        let known_state = (self.function_items.len(), self.has_text);
        self.function_items.extend(&other_functions.function_items);
        self.has_text |= other_functions.has_text;
        (self.function_items.len(), self.has_text) != known_state
    }
}

/// What each variable and each function's result can be.
#[derive(Debug, Default)]
pub struct KnownFunctions {
    /// What isn't here is given nothing.
    holder_items: BTreeMap<KnownHolder, CalledFunctions>,
    /// The functions of each name, in small letters: there is more than one
    /// where declarations are in branches.
    function_names: BTreeMap<Vec<u8>, Vec<usize>>,
    /// The name of each function, in small letters; none for one without a
    /// body, whose result nothing is known of.
    body_names: Vec<Option<Vec<u8>>>,
    /// Which parameters of each function are `&$name`: the last answer
    /// stands for every value past its parameters.
    shared_places: Vec<Vec<bool>>,
    has_changed: bool,
    /// Whether nothing is known.
    is_unknown: bool,
}

impl KnownFunctions {
    /// Reads the program, whose code is all there is: none arrives while it
    /// runs.
    pub fn read_program(script_program: &mut ScriptProgram) -> KnownFunctions {
        let mut known_functions = KnownFunctions::default();
        // What `global` and `$GLOBALS['name']` name.
        for &global_slot in &script_program.global_slot_items {
            known_functions.open_variable(None, global_slot as usize);
        }
        for (function_index, script_function) in script_program.function_items.iter().enumerate() {
            let lower_name = script_function
                .function_name
                .to_ascii_lowercase()
                .into_bytes();
            if !script_function.is_unnamed {
                known_functions
                    .function_names
                    .entry(lower_name.clone())
                    .or_default()
                    .push(function_index);
            }
            let function_body = script_function.function_body.as_ref();
            known_functions
                .shared_places
                .push(function_body.map_or(Vec::new(), |function_body| {
                    let parameter_items = function_body.parameter_items.iter();
                    parameter_items
                        .map(|function_parameter| function_parameter.is_reference)
                        .chain([function_body.is_rest_reference])
                        .collect()
                }));
            known_functions
                .body_names
                .push(function_body.map(|_| lower_name));
            let Some(function_body) = function_body else {
                continue;
            };
            let captured_slots = function_body
                .captured_items
                .iter()
                .map(|captured_variable| captured_variable.variable_slot);
            let given_count = function_body.parameter_items.len()
                + usize::from(function_body.rest_line.is_some());
            for given_slot in (0..given_count).chain(captured_slots) {
                known_functions.open_variable(Some(function_index), given_slot);
            }
        }
        for _ in 0..MAX_READ_ROUNDS {
            known_functions.has_changed = false;
            for script_file in &mut script_program.file_items {
                known_functions
                    .read_statements(script_file.frame_function, &mut script_file.statement_list);
            }
            for (function_index, script_function) in
                script_program.function_items.iter_mut().enumerate()
            {
                if let Some(function_body) = &mut script_function.function_body {
                    known_functions
                        .read_statements(Some(function_index), &mut function_body.statement_list);
                }
            }
            if !known_functions.has_changed {
                return known_functions;
            }
        }
        known_functions.is_unknown = true;
        known_functions
    }

    /// Whether a call of this value in this scope can run the function.
    pub fn may_call(
        &self,
        scope_function: Option<usize>,
        name_value: &ScriptExpression,
        function_index: usize,
    ) -> bool {
        if self.is_unknown {
            return true;
        }
        let called_functions = self.find_functions(scope_function, name_value, MAX_VALUE_DEPTH);
        called_functions.is_any || called_functions.function_items.contains(&function_index)
    }

    fn read_statements(
        &mut self,
        scope_function: Option<usize>,
        statement_list: &mut [ScriptStatement],
    ) {
        visit_statement_parts(statement_list, &mut |tree_part| {
            self.read_part(scope_function, tree_part);
        });
        self.read_own_statements(scope_function, statement_list);
    }

    /// What `return` gives, and the variables `global` and `static` link.
    fn read_own_statements(
        &mut self,
        scope_function: Option<usize>,
        statement_list: &mut [ScriptStatement],
    ) {
        for script_statement in statement_list {
            match script_statement {
                ScriptStatement::ReturnValue {
                    return_value: Some(return_value),
                    ..
                } => {
                    if let Some(function_index) = scope_function {
                        let given_functions =
                            self.find_functions(scope_function, return_value, MAX_VALUE_DEPTH);
                        self.add_functions(
                            KnownHolder::ReturnedValue(function_index),
                            &given_functions,
                        );
                    }
                }
                ScriptStatement::LinkVariable(linked_variable) => {
                    self.open_variable(scope_function, linked_variable.variable_slot);
                }
                _ => {}
            }
            for body_list in script_statement.list_inner_lists() {
                self.read_own_statements(scope_function, body_list);
            }
        }
    }

    fn read_part(&mut self, scope_function: Option<usize>, tree_part: TreePart<'_>) {
        match tree_part {
            TreePart::ValueExpression(script_expression) => {
                match script_expression {
                    ScriptExpression::AssignVariable {
                        variable_slot,
                        assigned_value,
                        ..
                    } => {
                        let given_functions =
                            self.find_functions(scope_function, assigned_value, MAX_VALUE_DEPTH);
                        self.add_functions(
                            KnownHolder::ScopeVariable(scope_function, *variable_slot),
                            &given_functions,
                        );
                    }
                    ScriptExpression::ShareVariable { variable_slot }
                    | ScriptExpression::WalkVariable { variable_slot }
                    | ScriptExpression::SharedName { variable_slot } => {
                        self.open_variable(scope_function, *variable_slot);
                    }
                    ScriptExpression::AssignByName {
                        name_value,
                        assigned_value,
                        ..
                    } => {
                        let given_functions =
                            self.find_functions(scope_function, assigned_value, MAX_VALUE_DEPTH);
                        if let Some(named_holder) = find_named_holder(scope_function, name_value) {
                            self.add_functions(named_holder, &given_functions);
                        }
                    }
                    ScriptExpression::UseScope {
                        scope_use: ScopeUse::ExtractArray,
                        ..
                    } => self.open_scope(scope_function),
                    // Its call was read before (`shared_arguments.rs`).
                    ScriptExpression::ShareFound(found_argument) => {
                        self.open_shared(scope_function, &found_argument.argument_value);
                    }
                    ScriptExpression::CallFunction { .. } | ScriptExpression::CallByName { .. } => {
                        self.open_arguments(scope_function, script_expression, true);
                    }
                    ScriptExpression::NamedCall(named_call) => {
                        self.open_arguments(scope_function, &named_call.call_expression, false);
                    }
                    _ => {}
                }
                visit_expression_parts(script_expression, &mut |inner_part| {
                    self.read_part(scope_function, inner_part);
                });
            }
            // Any other way to write it than `$name = <value>`.
            TreePart::WrittenTarget(assign_target) => {
                match assign_target {
                    AssignTarget::VariableSlot(variable_slot) => {
                        self.open_variable(scope_function, *variable_slot);
                    }
                    AssignTarget::NamedVariable { name_value, .. } => {
                        if let Some(named_holder) = find_named_holder(scope_function, name_value) {
                            self.add_functions(named_holder, &CalledFunctions::ANY_FUNCTION);
                        }
                    }
                    _ => {}
                }
                visit_target_parts(assign_target, &mut |inner_part| {
                    self.read_part(scope_function, inner_part);
                });
            }
        }
    }

    /// The variables a call gives to a parameter `&$name` may have any
    /// value after it. `has_places`: each value is for the parameter at its
    /// place.
    fn open_arguments(
        &mut self,
        scope_function: Option<usize>,
        call_expression: &ScriptExpression,
        has_places: bool,
    ) {
        let (called_functions, argument_items) = match call_expression {
            ScriptExpression::CallFunction {
                function_index,
                argument_items,
                ..
            } => match self.body_names.get(*function_index) {
                Some(Some(body_name)) => (self.find_named(body_name), argument_items),
                _ => return,
            },
            ScriptExpression::CallByName {
                name_value,
                argument_items,
                ..
            } => (
                self.find_functions(scope_function, name_value, MAX_VALUE_DEPTH),
                argument_items,
            ),
            _ => return,
        };
        let takes_reference = |shared_places: &Vec<bool>, argument_index: usize| {
            let shared_place = shared_places.get(argument_index);
            !has_places && shared_places.contains(&true)
                || shared_place.or(shared_places.last()) == Some(&true)
        };
        for (argument_index, argument_value) in argument_items.iter().enumerate() {
            let is_shared = if called_functions.is_any {
                self.shared_places
                    .iter()
                    .any(|shared_places| takes_reference(shared_places, argument_index))
            } else {
                called_functions.function_items.iter().any(|&called_index| {
                    takes_reference(&self.shared_places[called_index], argument_index)
                })
            };
            if is_shared {
                self.open_shared(scope_function, argument_value);
            }
        }
    }

    /// The variable a value is, or is an element of, may have any value.
    fn open_shared(&mut self, scope_function: Option<usize>, mut shared_value: &ScriptExpression) {
        while let ScriptExpression::ReadOffset {
            container_value, ..
        } = shared_value
        {
            shared_value = container_value;
        }
        match shared_value {
            ScriptExpression::VariableRead { variable_slot, .. } => {
                self.open_variable(scope_function, *variable_slot);
            }
            ScriptExpression::VariableByName { name_value, .. } => {
                if let Some(named_holder) = find_named_holder(scope_function, name_value) {
                    self.add_functions(named_holder, &CalledFunctions::ANY_FUNCTION);
                }
            }
            _ => {}
        }
    }

    /// The variable may have any value.
    fn open_variable(&mut self, scope_function: Option<usize>, variable_slot: usize) {
        self.add_functions(
            KnownHolder::ScopeVariable(scope_function, variable_slot),
            &CalledFunctions::ANY_FUNCTION,
        );
    }

    /// Any variable of the scope may have any value.
    fn open_scope(&mut self, scope_function: Option<usize>) {
        self.add_functions(
            KnownHolder::AnyVariable(scope_function),
            &CalledFunctions::ANY_FUNCTION,
        );
    }

    fn add_functions(&mut self, known_holder: KnownHolder, given_functions: &CalledFunctions) {
        self.has_changed |= self
            .holder_items
            .entry(known_holder)
            .or_default()
            .add_items(given_functions);
    }

    /// The functions of this name: none when the program has none.
    fn find_named(&self, name_bytes: &[u8]) -> CalledFunctions {
        let lower_name = name_bytes
            .strip_prefix(b"\\")
            .unwrap_or(name_bytes)
            .to_ascii_lowercase();
        CalledFunctions {
            function_items: self
                .function_names
                .get(&lower_name)
                .into_iter()
                .flatten()
                .copied()
                .collect(),
            has_text: false,
            is_any: false,
        }
    }

    fn find_held(&self, known_holder: KnownHolder) -> CalledFunctions {
        self.holder_items
            .get(&known_holder)
            .cloned()
            .unwrap_or_default()
    }

    /// The functions a call of the value can run, `depth_left` levels of
    /// values deep at most.
    fn find_functions(
        &self,
        scope_function: Option<usize>,
        script_expression: &ScriptExpression,
        depth_left: usize,
    ) -> CalledFunctions {
        let Some(depth_left) = depth_left.checked_sub(1) else {
            return CalledFunctions::ANY_FUNCTION;
        };
        let find_all = |inner_items: &mut dyn Iterator<Item = &ScriptExpression>| {
            let mut found_functions = CalledFunctions::default();
            for inner_value in inner_items {
                found_functions.add_items(&self.find_functions(
                    scope_function,
                    inner_value,
                    depth_left,
                ));
            }
            found_functions
        };
        match script_expression {
            ScriptExpression::CreateClosure(closure_creation) => CalledFunctions {
                function_items: BTreeSet::from([closure_creation.function_index]),
                has_text: false,
                is_any: false,
            },
            ScriptExpression::FunctionValue { name_value, .. } => {
                self.find_functions(scope_function, name_value, depth_left)
            }
            ScriptExpression::ConstantValue(script_constant) => match script_constant {
                ScriptConstant::TextBytes(name_bytes) => CalledFunctions {
                    has_text: true,
                    ..self.find_named(name_bytes)
                },
                ScriptConstant::ArrayItems(_) => CalledFunctions::ANY_FUNCTION,
                ScriptConstant::NullValue
                | ScriptConstant::BooleanValue(_)
                | ScriptConstant::IntegerNumber(_)
                | ScriptConstant::FloatNumber(_) => CalledFunctions::default(),
            },
            ScriptExpression::VariableRead { variable_slot, .. } => {
                let mut found_functions =
                    self.find_held(KnownHolder::ScopeVariable(scope_function, *variable_slot));
                found_functions
                    .add_items(&self.find_held(KnownHolder::AnyVariable(scope_function)));
                found_functions
            }
            ScriptExpression::AssignVariable { assigned_value, .. } => {
                self.find_functions(scope_function, assigned_value, depth_left)
            }
            // A character of a string can be a name.
            ScriptExpression::ReadOffset {
                container_value, ..
            } => {
                let held_functions =
                    self.find_functions(scope_function, container_value, depth_left);
                if held_functions.has_text {
                    CalledFunctions::ANY_FUNCTION
                } else {
                    held_functions
                }
            }
            ScriptExpression::ArrayLiteral { element_items, .. } => find_all(
                &mut element_items
                    .iter()
                    .map(|array_element| &array_element.element_value),
            ),
            ScriptExpression::ChooseValue {
                condition_value,
                chosen_value,
                other_value,
                ..
            } => find_all(
                &mut [
                    chosen_value.as_deref().unwrap_or(condition_value),
                    &**other_value,
                ]
                .into_iter(),
            ),
            ScriptExpression::FallbackValue {
                checked_value,
                other_value,
            } => find_all(&mut [&**checked_value, &**other_value].into_iter()),
            ScriptExpression::MatchValue { arm_items, .. } => {
                find_all(&mut arm_items.iter().map(|match_arm| &match_arm.arm_value))
            }
            ScriptExpression::CallFunction { function_index, .. } => {
                let Some(Some(body_name)) = self.body_names.get(*function_index) else {
                    return CalledFunctions::ANY_FUNCTION;
                };
                let mut found_functions = CalledFunctions::default();
                for same_named in self.find_named(body_name).function_items {
                    found_functions
                        .add_items(&self.find_held(KnownHolder::ReturnedValue(same_named)));
                }
                found_functions
            }
            // Of two arrays, `+` gives an array of their elements.
            ScriptExpression::ArithmeticValue {
                left_value,
                right_value,
                ..
            } => find_all(&mut [&**left_value, &**right_value].into_iter()),
            // Numbers, `true` and `false`.
            ScriptExpression::RandomNumber { .. }
            | ScriptExpression::CompareValues { .. }
            | ScriptExpression::NotValue(_)
            | ScriptExpression::LogicValue { .. }
            | ScriptExpression::CheckPresent { .. }
            | ScriptExpression::CheckEmpty(_)
            | ScriptExpression::CheckFunction { .. }
            | ScriptExpression::CountArguments { .. } => CalledFunctions::default(),
            _ => CalledFunctions::ANY_FUNCTION,
        }
    }
}

/// The variables a worked-out name may name: the script's own in
/// `$GLOBALS[<name>]`, else those of the scope. `None` for the one
/// variable of `$GLOBALS['name']`, which may have any value from the start.
fn find_named_holder(
    scope_function: Option<usize>,
    name_value: &ScriptExpression,
) -> Option<KnownHolder> {
    match name_value {
        ScriptExpression::GlobalName {
            global_index: Some(_),
            ..
        } => None,
        ScriptExpression::GlobalName { .. } => Some(KnownHolder::AnyVariable(None)),
        _ => Some(KnownHolder::AnyVariable(scope_function)),
    }
}

#[cfg(test)]
mod known_functions_test {
    use super::*;
    use crate::script_reader::read_script_source;

    /// Whether a call of each of the script's own variables named here can
    /// run its function 0.
    fn list_possible(script_source: &[u8], name_items: &[&str]) -> Vec<bool> {
        let mut script_program =
            read_script_source(script_source, "known_functions.php").expect("valid");
        let known_functions = KnownFunctions::read_program(&mut script_program);
        name_items
            .iter()
            .map(|variable_name| {
                let variable_slot = script_program
                    .variable_names
                    .find_slot(variable_name)
                    .expect("a variable of the script");
                known_functions.may_call(
                    None,
                    &ScriptExpression::VariableRead {
                        variable_slot,
                        line_number: 1,
                    },
                    0,
                )
            })
            .collect()
    }

    #[test]
    fn follow_every_value() {
        assert_eq!(
            list_possible(
                b"<?php
function set_word($word) { return $word; }
function choose_other($size) { return $size ? fn($size) => 1 : 'choose_other'; }
$own = fn($size) => $size;
$number = 5;
$other = 'choose_other';
$chosen = choose_other(1);
$named = set_word(...);
$text = 'SET_word';
$copied = $text;
$either = rand(0, 1) ? $own : $copied;
",
                &[
                    "own", "number", "other", "chosen", "named", "text", "copied", "either"
                ],
            ),
            [false, false, false, false, true, true, true, true]
        );
    }

    #[test]
    fn know_nothing_of_other_values() {
        assert_eq!(
            list_possible(
                b"<?php
function set_word($word) { return $word; }
$joined = 'set' . '_word';
$character = 'abc'[0];
$changed = 'set'; $changed .= '_word';
$walked = 5; foreach (['x'] as $walked) { }
$shared = 5; $second = &$shared;
$merged = [5] + ['', 'set_word'];
$linked = 5; function link_word() { global $linked; $linked = 'set_word'; }
",
                &[
                    "joined",
                    "character",
                    "changed",
                    "walked",
                    "shared",
                    "merged",
                    "linked"
                ],
            ),
            [true; 7]
        );
        assert_eq!(
            list_possible(
                b"<?php
function set_word($word) { return $word; }
$found = 5; $name = 'found'; $$name = 'set_word';
",
                &["found"],
            ),
            [true]
        );
        for any_write in [
            "$$name .= '_word';",
            "[$$name] = ['set_word'];",
            "foreach (['set_word'] as $$name) { }",
            "extract(['found' => 'set_word']);",
            "$key = 'found'; $GLOBALS[$key] = 'set_word';",
            "function set_named($key) { $GLOBALS[$key] = 'set_word'; } set_named('found');",
        ] {
            assert_eq!(
                list_possible(
                    format!(
                        "<?php
function set_word($word) {{ return $word; }}
$found = 5; $name = 'found'; {any_write}
"
                    )
                    .as_bytes(),
                    &["found"],
                ),
                [true],
                "{any_write}"
            );
        }
    }

    #[test]
    fn follow_given_variables() {
        assert_eq!(
            list_possible(
                b"<?php
function set_word($word) { return $word; }
function change_word($size, &$word) { $word = 'set_word'; }
function change_every(&...$word_items) { }
$placed = 5; $named = 5; $found = 5; $gathered = 5; $kept = 5; $by_name = 'change_word';
change_word($kept, $placed); change_word(word: $named, size: 1);
$by_name(1, $found); change_every(1, 2, $gathered);
$listed = [[fn($size) => $size]]; change_word(1, $listed[0][0]);
",
                &["placed", "named", "found", "gathered", "listed", "kept"],
            ),
            [true, true, true, true, true, false]
        );
    }

    #[test]
    fn follow_written_names() {
        assert_eq!(
            list_possible(
                b"<?php
function set_word($word) { $own = 'word'; $$own = 'set_word'; return $word; }
$add = fn($size) => $size;
$name = 'other'; $$name = rand(0, 6); $GLOBALS['third'] = 5;
$GLOBALS['third'] += 5; $copied = $GLOBALS;
",
                &["add"],
            ),
            [false]
        );
    }
}
