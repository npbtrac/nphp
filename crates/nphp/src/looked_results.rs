//! Finds, when a script is compiled, the arrays that nothing keeps (epic
//! 21, story 1): what a function on arrays gives to a variable that is
//! then only looked into, `$keys = array_keys($items);
//! echo $keys[3], count($keys);`, `count(array_keys($items, 5))`, and an
//! array written in the script that only `array_first` and the like read.
//! The calls and the looks become those of `array_looks.rs`, which work the
//! answers out from what the function was given; the array itself is made
//! only where they can't.
//!
//! A variable is one of these when every use of it in its scope is a look
//! in the same list of statements as the call, after it, with nothing in
//! between that could change it or what the call was given: no loop, no
//! branch, no call of a function of the script, no write to either. Its
//! scope finds no variable by a name worked out while the script runs.

use std::rc::Rc;

use crate::array_blocks::ArrayKey;
use crate::array_looks::MOST_JOINED_LOOK;
use crate::program_walk::{
    TreePart, visit_expression_parts, visit_statement_parts, visit_target_parts,
};
use crate::scope_names::ScopeNames;
use crate::script_bytecode::find_named_own;
use crate::script_program::{
    ArrayElement, AssignTarget, ScriptConstant, ScriptExpression, ScriptProgram, ScriptStatement,
    UnsetScope,
};
use crate::shared_variables::{SharedScope, list_shared_variables};
use crate::value_rules::*;

/// How many statements after a call are searched for the looks into what
/// it gives.
const MOST_WATCHED_STATEMENTS: usize = 32;
/// The most elements of a written array that is left out.
const MOST_WRITTEN_ELEMENTS: usize = 16;
/// The name of a value a call is given or a key, kept for the ordinary way:
/// no variable of a script has it.
const HELD_VALUE_NAME: &str = "\0held";

/// What a variable that is only looked into is given.
#[derive(Clone, Copy, PartialEq)]
enum ResultKind {
    /// `array_keys($array)`
    ListedKeys,
    /// `array_keys($array, <value>)`
    MatchingKeys,
    /// `array_values($array)`
    ListedValues,
    /// `array_count_values($array)`
    ValueCounts,
    /// `array_column($array, <key>)`
    RowColumn,
    /// `array_column($array, <key>, <key>)`
    IndexedColumn,
    /// `range(...)`, but for:
    NumberRange,
    /// `range(..., ..., 0.5)`
    FloatRange,
    /// `[...]`
    WrittenArray,
}

/// How a result is looked into.
#[derive(Clone, Copy, PartialEq)]
enum LookKind {
    /// `$result[<key>]`
    ReadElement,
    /// A function on arrays, or `count`, by its number.
    CallFunction(i64),
}

impl ResultKind {
    fn find_plan(self) -> i64 {
        match self {
            ResultKind::ListedKeys => PLAN_KEYS_LOOK,
            ResultKind::MatchingKeys => PLAN_MATCHES_LOOK,
            ResultKind::ListedValues => PLAN_VALUES_LOOK,
            ResultKind::ValueCounts => PLAN_COUNTS_LOOK,
            ResultKind::RowColumn => PLAN_COLUMN_LOOK,
            ResultKind::IndexedColumn => PLAN_ROWS_LOOK,
            ResultKind::NumberRange => PLAN_RANGE_LOOK,
            ResultKind::FloatRange => PLAN_FLOATS_LOOK,
            ResultKind::WrittenArray => unreachable!("no function gives it"),
        }
    }

    /// The number of the look, when there is one of this kind.
    fn find_look(self, look_kind: LookKind) -> Option<i64> {
        match (look_kind, self) {
            (LookKind::ReadElement, ResultKind::ListedKeys) => Some(READ_KEYS_LOOK),
            (LookKind::ReadElement, ResultKind::ListedValues) => Some(READ_VALUES_LOOK),
            (LookKind::ReadElement, ResultKind::ValueCounts) => Some(READ_COUNTS_LOOK),
            (LookKind::ReadElement, ResultKind::RowColumn) => Some(READ_COLUMN_LOOK),
            (LookKind::ReadElement, ResultKind::IndexedColumn) => Some(READ_ROWS_LOOK),
            (LookKind::ReadElement, ResultKind::NumberRange) => Some(READ_RANGE_LOOK),
            (LookKind::ReadElement, ResultKind::FloatRange) => Some(READ_FLOATS_LOOK),
            (
                LookKind::CallFunction(COUNT_FUNCTION | SIZE_FUNCTION),
                ResultKind::NumberRange | ResultKind::FloatRange,
            ) => Some(COUNT_RANGE_LOOK),
            (
                LookKind::CallFunction(COUNT_FUNCTION | SIZE_FUNCTION),
                ResultKind::ListedKeys
                | ResultKind::MatchingKeys
                | ResultKind::ListedValues
                | ResultKind::RowColumn,
            ) => Some(COUNT_RESULT_LOOK),
            (LookKind::CallFunction(SUM_FUNCTION), ResultKind::ValueCounts) => {
                Some(SUM_COUNTS_LOOK)
            }
            _ => None,
        }
    }
}

/// A variable given a result, and how far its looks go.
struct LookedResult {
    variable_slot: usize,
    result_kind: ResultKind,
    /// The statement that gives it, by its place in the list.
    given_index: usize,
    /// The last one with a look.
    last_index: usize,
    look_count: u32,
    /// How many of [`KnownVariables::set_slots`] were known there.
    set_count: usize,
    /// The variables that hold a whole number from there to the last look.
    whole_slots: Vec<usize>,
}

/// What is known of a scope's variables where a list of statements is.
struct KnownVariables {
    /// Those that surely have a value, in the order they got one.
    set_slots: Vec<usize>,
    /// Those whose value is surely a whole number.
    whole_slots: Vec<usize>,
}

/// A scope whose variables are looked at.
struct ScopeLooks<'scope> {
    unset_scope: &'scope UnsetScope,
    shared_scope: Option<&'scope SharedScope>,
    /// The script's variables that a function reaches.
    reached_slots: &'scope [u32],
    /// How often each variable is used, by slot.
    use_items: Vec<u32>,
    /// How many of those uses are looks, or give what is looked into.
    looked_items: Vec<u32>,
    given_count: usize,
    /// The slot the next held value gets.
    next_slot: usize,
}

/// The number of the function on arrays, or on numbers, or of `count`, a
/// call names.
fn find_call(script_expression: &ScriptExpression) -> Option<(i64, &[ScriptExpression])> {
    let ScriptExpression::CallByName {
        name_value,
        argument_items,
        find_kind: FindKind::VariableCall,
        is_named: true,
        ..
    } = script_expression
    else {
        return None;
    };
    let ScriptExpression::ConstantValue(ScriptConstant::TextBytes(name_bytes)) = &**name_value
    else {
        return None;
    };
    let function_number = find_named_own(name_bytes)?;
    Some((function_number, argument_items))
}

/// Whether a call says if an array has a key.
fn find_key_test(script_expression: &ScriptExpression) -> Option<[&ScriptExpression; 2]> {
    match find_call(script_expression)? {
        (HAS_KEY_FUNCTION | KEY_EXISTS_FUNCTION, [key_value, array_value]) => {
            Some([key_value, array_value])
        }
        _ => None,
    }
}

/// The two sides of `'<text>' . $variable`, when the text is one that
/// [`JOINED_KEY_LOOK`] takes.
pub fn find_joined_parts(script_expression: &ScriptExpression) -> Option<[&ScriptExpression; 2]> {
    let ScriptExpression::JoinValues {
        left_value,
        right_value,
        ..
    } = script_expression
    else {
        return None;
    };
    let ScriptExpression::ConstantValue(ScriptConstant::TextBytes(text_bytes)) = &**left_value
    else {
        return None;
    };
    let is_taken = text_bytes
        .first()
        .is_some_and(|&first_byte| first_byte > b'9')
        && text_bytes.len() <= MOST_JOINED_LOOK
        && matches!(**right_value, ScriptExpression::VariableRead { .. });
    is_taken.then_some([left_value, right_value])
}

/// The key a test of an array reads from a variable, when nothing but the
/// test's own values is worked out before it.
fn find_first_key(
    script_expression: &mut ScriptExpression,
    variable_slot: usize,
) -> Option<&mut ScriptExpression> {
    if find_key_test(script_expression).is_some_and(|[key_value, _]| {
        matches!(key_value, ScriptExpression::VariableRead { variable_slot: key_slot, .. }
            if *key_slot == variable_slot)
    }) {
        let ScriptExpression::CallByName { argument_items, .. } = script_expression else {
            return None;
        };
        return argument_items.first_mut();
    }
    let first_value = match script_expression {
        ScriptExpression::AssignVariable { assigned_value, .. } => assigned_value,
        ScriptExpression::CombineAssign {
            assign_target: AssignTarget::VariableSlot(_),
            right_value,
            ..
        } => right_value,
        ScriptExpression::ChooseValue {
            condition_value, ..
        } => condition_value,
        ScriptExpression::ArithmeticValue { left_value, .. }
        | ScriptExpression::JoinValues { left_value, .. }
        | ScriptExpression::CompareValues { left_value, .. }
        | ScriptExpression::LogicValue { left_value, .. } => left_value,
        ScriptExpression::NotValue(inner_value)
        | ScriptExpression::CastValue { inner_value, .. } => inner_value,
        _ => return None,
    };
    find_first_key(first_value, variable_slot)
}

/// What a call gives, when it is one of those that may be left out.
fn find_result(script_expression: &ScriptExpression) -> Option<ResultKind> {
    if let ScriptExpression::ArrayLiteral { .. } = script_expression {
        return Some(ResultKind::WrittenArray);
    }
    let (function_number, argument_items) = find_call(script_expression)?;
    Some(match (function_number, argument_items) {
        (LIST_KEYS_FUNCTION, [_]) => ResultKind::ListedKeys,
        (LIST_KEYS_FUNCTION, [_, _] | [_, _, _]) => ResultKind::MatchingKeys,
        (LIST_VALUES_FUNCTION, [_]) => ResultKind::ListedValues,
        (COUNT_VALUES_FUNCTION, [_]) => ResultKind::ValueCounts,
        (COLUMN_FUNCTION, [_, _]) => ResultKind::RowColumn,
        (COLUMN_FUNCTION, [_, _, _]) => ResultKind::IndexedColumn,
        (
            RANGE_FUNCTION,
            [
                _,
                _,
                ScriptExpression::ConstantValue(ScriptConstant::FloatNumber(_)),
            ],
        ) => ResultKind::FloatRange,
        (RANGE_FUNCTION, [_, _] | [_, _, _]) => ResultKind::NumberRange,
        _ => return None,
    })
}

/// Whether what is left out is this call's result, not something found out
/// about it: its variable is only looked into, so that nothing reads it
/// when the call fails.
pub fn gives_looked(script_expression: &ScriptExpression) -> bool {
    find_result(script_expression).is_some()
}

/// Whether a value is written in the script, and is no array.
fn is_plain_constant(script_expression: &ScriptExpression) -> bool {
    matches!(
        script_expression,
        ScriptExpression::ConstantValue(script_constant)
            if !matches!(script_constant, ScriptConstant::ArrayItems(_))
    )
}

fn create_look(
    look_number: i64,
    argument_items: Vec<ScriptExpression>,
    line_number: u32,
) -> ScriptExpression {
    ScriptExpression::CallByName {
        name_value: Box::new(ScriptExpression::ConstantValue(
            ScriptConstant::IntegerNumber(look_number),
        )),
        argument_items,
        argument_lines: Box::default(),
        find_kind: FindKind::VariableCall,
        is_named: true,
        line_number,
    }
}

fn create_fallback(
    checked_value: ScriptExpression,
    other_value: ScriptExpression,
) -> ScriptExpression {
    ScriptExpression::FallbackValue {
        checked_value: Box::new(checked_value),
        other_value: Box::new(other_value),
    }
}

/// The looks of a statement, or of a part of one.
struct LookSearch {
    variable_slot: usize,
    result_kind: ResultKind,
    look_count: u32,
}

impl LookSearch {
    /// Whether working out the value changes no variable and runs no code
    /// of the script but for an error handler, and only looks into the
    /// variable.
    fn check_value(&mut self, script_expression: &ScriptExpression) -> bool {
        match script_expression {
            ScriptExpression::ConstantValue(_) | ScriptExpression::PlacePath { .. } => true,
            ScriptExpression::VariableRead { variable_slot, .. } => {
                *variable_slot != self.variable_slot
            }
            ScriptExpression::ReadOffset {
                container_value,
                key_value,
                ..
            } => {
                if self.is_variable(container_value) {
                    self.look_count += 1;
                    let is_known = self.result_kind == ResultKind::WrittenArray
                        || self.result_kind.find_look(LookKind::ReadElement).is_some();
                    return is_known && self.check_value(key_value);
                }
                self.check_value(container_value) && self.check_value(key_value)
            }
            ScriptExpression::CallByName { .. } => {
                let Some((function_number, argument_items)) = find_call(script_expression) else {
                    return false;
                };
                // Of the variable, or of what the result is worked out from.
                if is_changing_function(function_number) {
                    return false;
                }
                if let [argument_value] = argument_items
                    && self.is_variable(argument_value)
                {
                    self.look_count += 1;
                    return self.result_kind == ResultKind::WrittenArray
                        || self
                            .result_kind
                            .find_look(LookKind::CallFunction(function_number))
                            .is_some();
                }
                (is_array_function(function_number)
                    || is_number_function(function_number, argument_items.len() as u32)
                    || matches!(function_number, COUNT_FUNCTION | SIZE_FUNCTION))
                    && argument_items
                        .iter()
                        .all(|argument_value| self.check_value(argument_value))
            }
            ScriptExpression::ArithmeticValue {
                left_value: first_value,
                right_value: second_value,
                ..
            }
            | ScriptExpression::JoinValues {
                left_value: first_value,
                right_value: second_value,
                ..
            }
            | ScriptExpression::CompareValues {
                left_value: first_value,
                right_value: second_value,
                ..
            }
            | ScriptExpression::LogicValue {
                left_value: first_value,
                right_value: second_value,
                ..
            }
            | ScriptExpression::RandomNumber {
                minimum_value: first_value,
                maximum_value: second_value,
                ..
            } => self.check_value(first_value) && self.check_value(second_value),
            ScriptExpression::FallbackValue {
                checked_value,
                other_value,
            } => self.check_quietly(checked_value) && self.check_value(other_value),
            ScriptExpression::CheckEmpty(inner_value) => self.check_quietly(inner_value),
            ScriptExpression::CheckPresent { checked_items } => checked_items
                .iter()
                .all(|checked_value| self.check_quietly(checked_value)),
            ScriptExpression::NotValue(inner_value)
            | ScriptExpression::SilencedValue(inner_value)
            | ScriptExpression::CastValue { inner_value, .. } => self.check_value(inner_value),
            ScriptExpression::ChooseValue {
                condition_value,
                chosen_value,
                other_value,
                ..
            } => {
                self.check_value(condition_value)
                    && chosen_value
                        .as_ref()
                        .is_none_or(|chosen_value| self.check_value(chosen_value))
                    && self.check_value(other_value)
            }
            ScriptExpression::JoinParts { part_items } => part_items
                .iter()
                .all(|template_part| self.check_value(&template_part.part_value)),
            ScriptExpression::ArrayLiteral { element_items, .. } => {
                element_items.iter().all(|array_element| {
                    array_element
                        .key_value
                        .as_ref()
                        .is_none_or(|key_value| self.check_value(key_value))
                        && self.check_value(&array_element.element_value)
                })
            }
            _ => false,
        }
    }

    /// [`Self::check_value`] where a missing element gives no warning: no
    /// look is one there.
    fn check_quietly(&mut self, script_expression: &ScriptExpression) -> bool {
        let look_count = self.look_count;
        self.check_value(script_expression) && self.look_count == look_count
    }

    fn is_variable(&self, script_expression: &ScriptExpression) -> bool {
        matches!(script_expression, ScriptExpression::VariableRead { variable_slot, .. }
            if *variable_slot == self.variable_slot)
    }

    /// Whether a statement only looks into the variable, as
    /// [`Self::check_value`] says, with the variable it changes.
    fn check_statement(&mut self, script_statement: &ScriptStatement) -> Option<Option<usize>> {
        let (checked_value, changed_slot) = match script_statement {
            ScriptStatement::PrintText(_) => return Some(None),
            ScriptStatement::EchoValue { echo_value, .. } => (echo_value, None),
            ScriptStatement::ReturnValue {
                return_value: Some(return_value),
                ..
            } => (return_value, None),
            ScriptStatement::EvaluateExpression(script_expression) => match script_expression {
                ScriptExpression::AssignVariable {
                    variable_slot,
                    assigned_value,
                    ..
                } => (&**assigned_value, Some(*variable_slot)),
                ScriptExpression::CombineAssign {
                    assign_target: AssignTarget::VariableSlot(variable_slot),
                    right_value,
                    ..
                } => (&**right_value, Some(*variable_slot)),
                ScriptExpression::StepVariable {
                    assign_target: AssignTarget::VariableSlot(variable_slot),
                    ..
                } => return Some(Some(*variable_slot)),
                _ => return None,
            },
            _ => return None,
        };
        self.check_value(checked_value).then_some(changed_slot)
    }
}

/// Adds up the uses of a scope's variables; gives whether nothing in it
/// finds one by a name worked out while the script runs.
fn count_uses(tree_part: TreePart<'_>, use_items: &mut Vec<u32>, is_known: &mut bool) {
    let mut note_slot = |variable_slot: usize| {
        if use_items.len() <= variable_slot {
            use_items.resize(variable_slot + 1, 0);
        }
        use_items[variable_slot] += 1;
    };
    match tree_part {
        TreePart::WrittenTarget(assign_target) => {
            if let AssignTarget::VariableSlot(variable_slot) = assign_target {
                note_slot(*variable_slot);
            }
            visit_target_parts(assign_target, &mut |inner_part| {
                count_uses(inner_part, use_items, is_known);
            });
        }
        TreePart::ValueExpression(script_expression) => {
            match script_expression {
                ScriptExpression::VariableRead { variable_slot, .. }
                | ScriptExpression::AssignVariable { variable_slot, .. }
                | ScriptExpression::ShareVariable { variable_slot }
                | ScriptExpression::WalkVariable { variable_slot }
                | ScriptExpression::SharedName { variable_slot, .. } => note_slot(*variable_slot),
                ScriptExpression::CompactNames { name_items, .. } => name_items
                    .iter()
                    .for_each(|(_, variable_slot)| note_slot(*variable_slot)),
                // A file may be another by the time it is included.
                ScriptExpression::EvalCode { .. }
                | ScriptExpression::IncludeFile { .. }
                | ScriptExpression::IncludePath { .. }
                | ScriptExpression::UseScope { .. } => *is_known = false,
                _ => {}
            }
            visit_expression_parts(script_expression, &mut |inner_part| {
                count_uses(inner_part, use_items, is_known);
            });
        }
    }
}

/// Whether any code of the program can find a variable of the script's own
/// scope by a name that is not written in it.
fn reaches_script_scope(tree_part: TreePart<'_>) -> bool {
    let mut is_reached = false;
    match tree_part {
        TreePart::WrittenTarget(assign_target) => {
            visit_target_parts(assign_target, &mut |inner_part| {
                is_reached |= reaches_script_scope(inner_part);
            });
        }
        TreePart::ValueExpression(script_expression) => {
            is_reached = matches!(
                script_expression,
                ScriptExpression::EvalCode { .. }
                    | ScriptExpression::IncludeFile { .. }
                    | ScriptExpression::IncludePath { .. }
                    | ScriptExpression::ListGlobals { .. }
                    | ScriptExpression::GlobalName {
                        global_index: None,
                        ..
                    }
            );
            visit_expression_parts(script_expression, &mut |inner_part| {
                is_reached |= reaches_script_scope(inner_part);
            });
        }
    }
    is_reached
}

/// Whether the program calls one of the functions, or writes an array it
/// may look into: most don't, and are left as they are.
pub fn is_looked_function(lower_name: &str) -> bool {
    matches!(
        lower_name,
        "array_key_exists"
            | "key_exists"
            | "array_keys"
            | "array_values"
            | "array_count_values"
            | "array_column"
            | "range"
            | "array_first"
            | "array_last"
            | "array_key_first"
            | "array_key_last"
            | "array_is_list"
    )
}

/// Leaves out the arrays of the program that are only looked into.
pub fn leave_out_results(script_program: &mut ScriptProgram) {
    let shared_slot_map = list_shared_variables(script_program);
    let mut is_script_reached = false;
    for script_file in &mut script_program.file_items {
        visit_statement_parts(&mut script_file.statement_list, &mut |tree_part| {
            is_script_reached |= reaches_script_scope(tree_part);
        });
    }
    for script_function in &mut script_program.function_items {
        if let Some(function_body) = &mut script_function.function_body {
            visit_statement_parts(&mut function_body.statement_list, &mut |tree_part| {
                is_script_reached |= reaches_script_scope(tree_part);
            });
        }
    }
    let mut included_functions = Vec::new();
    for script_file in &script_program.file_items {
        included_functions.extend(script_file.frame_function);
    }
    for (function_index, script_function) in script_program.function_items.iter_mut().enumerate() {
        let Some(function_body) = &mut script_function.function_body else {
            continue;
        };
        if function_body.finds_variables_by_name || included_functions.contains(&function_index) {
            continue;
        }
        let given_count =
            function_body.parameter_items.len() + usize::from(function_body.rest_line.is_some());
        let mut scope_looks = ScopeLooks {
            unset_scope: &function_body.unset_scope,
            shared_scope: shared_slot_map.find_scope(Some(function_index as u32)),
            reached_slots: &[],
            use_items: Vec::new(),
            looked_items: Vec::new(),
            given_count,
            next_slot: function_body.variable_names.count_names(),
        };
        let first_slot = scope_looks.next_slot;
        scope_looks.change_lists(&mut [&mut function_body.statement_list]);
        add_held_names(
            &mut function_body.variable_names,
            scope_looks.next_slot - first_slot,
        );
    }
    if is_script_reached || script_program.finds_variables_by_name {
        return;
    }
    let reached_slots: Vec<u32> = script_program
        .global_slot_items
        .iter()
        .chain(&script_program.linked_global_slots)
        .copied()
        .collect();
    let mut scope_looks = ScopeLooks {
        unset_scope: &script_program.unset_scope,
        shared_scope: shared_slot_map.find_scope(None),
        reached_slots: &reached_slots,
        use_items: Vec::new(),
        looked_items: Vec::new(),
        given_count: 0,
        next_slot: script_program.variable_names.count_names(),
    };
    let first_slot = scope_looks.next_slot;
    let mut file_lists: Vec<&mut Vec<ScriptStatement>> = script_program
        .file_items
        .iter_mut()
        .filter(|script_file| script_file.frame_function.is_none())
        .map(|script_file| &mut script_file.statement_list)
        .collect();
    scope_looks.change_lists(&mut file_lists);
    add_held_names(
        &mut script_program.variable_names,
        scope_looks.next_slot - first_slot,
    );
}

fn add_held_names(variable_names: &mut Rc<ScopeNames>, held_count: usize) {
    if held_count != 0 {
        let variable_names = Rc::make_mut(variable_names);
        for _ in 0..held_count {
            variable_names.add_name(HELD_VALUE_NAME);
        }
    }
}

impl ScopeLooks<'_> {
    /// Leaves out the results of a scope's lists of statements.
    fn change_lists(&mut self, statement_lists: &mut [&mut Vec<ScriptStatement>]) {
        if self.unset_scope.has_labels || self.unset_scope.reaches_any_variable {
            return;
        }
        let mut is_known = true;
        for statement_list in statement_lists.iter_mut() {
            visit_statement_parts(statement_list, &mut |tree_part| {
                count_uses(tree_part, &mut self.use_items, &mut is_known);
            });
        }
        if !is_known {
            return;
        }
        self.use_items.resize(self.next_slot, 0);
        self.looked_items = vec![0; self.next_slot];
        for changes_list in [false, true] {
            for statement_list in statement_lists.iter_mut() {
                let mut known_variables = KnownVariables {
                    set_slots: (0..self.given_count).collect(),
                    whole_slots: Vec::new(),
                };
                self.walk_list(statement_list, &mut known_variables, changes_list);
            }
        }
    }

    /// Whether only the code of the scope reaches a variable, and it never
    /// loses its value.
    fn is_own_variable(&self, variable_slot: usize) -> bool {
        !self.unset_scope.may_unset(variable_slot)
            && !self.unset_scope.is_reached_outside(variable_slot)
            && !self.reached_slots.contains(&(variable_slot as u32))
            && !self
                .shared_scope
                .is_some_and(|shared_scope| shared_scope.may_share(variable_slot))
    }

    /// Goes over a list and those inside it: adds up the looks, or, once
    /// all are known (`changes_list`), leaves the results out.
    fn walk_list(
        &mut self,
        statement_list: &mut Vec<ScriptStatement>,
        known_variables: &mut KnownVariables,
        changes_list: bool,
    ) {
        let set_count = known_variables.set_slots.len();
        known_variables.whole_slots.clear();
        if changes_list {
            self.move_joined_keys(statement_list);
        }
        let mut looked_results = Vec::new();
        for statement_index in 0..statement_list.len() {
            if let Some(looked_result) =
                self.find_looked(statement_list, statement_index, known_variables)
            {
                if changes_list {
                    if self.looked_items[looked_result.variable_slot]
                        == self.use_items[looked_result.variable_slot]
                    {
                        looked_results.push(looked_result);
                    }
                } else {
                    self.looked_items[looked_result.variable_slot] += looked_result.look_count + 1;
                }
            }
            let script_statement = &mut statement_list[statement_index];
            let mut inner_lists = script_statement.take_inner_lists();
            if changes_list {
                // No result given before this statement is looked for in it
                // any more.
                visit_statement_parts(core::slice::from_mut(script_statement), &mut |tree_part| {
                    self.count_directly(tree_part, &known_variables.set_slots);
                });
            }
            if inner_lists.is_empty() {
                self.note_statement(script_statement, known_variables);
            } else {
                for inner_list in &mut inner_lists {
                    self.walk_list(inner_list, known_variables, changes_list);
                }
                known_variables.whole_slots.clear();
            }
            script_statement.give_inner_lists(inner_lists);
        }
        if changes_list {
            for looked_result in looked_results.iter().rev() {
                self.change_result(statement_list, looked_result, &known_variables.set_slots);
            }
            statement_list.retain(|script_statement| {
                !matches!(
                    script_statement,
                    ScriptStatement::EvaluateExpression(ScriptExpression::ConstantValue(
                        ScriptConstant::NullValue
                    ))
                )
            });
        }
        known_variables.set_slots.truncate(set_count);
        known_variables.whole_slots.clear();
    }

    /// Puts a key that is joined for one test of an array
    /// (`$name = 'k' . $number; array_key_exists($name, $list)`), and used
    /// nowhere else, where it is tested.
    fn move_joined_keys(&self, statement_list: &mut [ScriptStatement]) {
        for statement_index in 1..statement_list.len() {
            let [joined_statement, test_statement] =
                &mut statement_list[statement_index - 1..=statement_index]
            else {
                unreachable!("two statements");
            };
            let ScriptStatement::EvaluateExpression(ScriptExpression::AssignVariable {
                variable_slot,
                assigned_value,
                ..
            }) = joined_statement
            else {
                continue;
            };
            if find_joined_parts(assigned_value).is_none()
                || self.use_items[*variable_slot] != 2
                || *variable_slot < self.given_count
                || !self.is_own_variable(*variable_slot)
            {
                continue;
            }
            let first_value = match test_statement {
                ScriptStatement::EvaluateExpression(script_expression) => script_expression,
                ScriptStatement::EchoValue { echo_value, .. } => echo_value,
                ScriptStatement::IfBranch { branch_items, .. } => match branch_items.first_mut() {
                    Some(first_branch) => &mut first_branch.condition_value,
                    None => continue,
                },
                _ => continue,
            };
            if let Some(tested_key) = find_first_key(first_value, *variable_slot) {
                *tested_key = core::mem::replace(
                    &mut **assigned_value,
                    ScriptExpression::ConstantValue(ScriptConstant::NullValue),
                );
                *joined_statement = ScriptStatement::EvaluateExpression(
                    ScriptExpression::ConstantValue(ScriptConstant::NullValue),
                );
            }
        }
    }

    /// Notes what a statement that branches nowhere gives a variable.
    fn note_statement(
        &self,
        script_statement: &ScriptStatement,
        known_variables: &mut KnownVariables,
    ) {
        let mut is_plain = false;
        if let ScriptStatement::EvaluateExpression(script_expression) = script_statement {
            match script_expression {
                ScriptExpression::AssignVariable {
                    variable_slot,
                    assigned_value,
                    ..
                } => {
                    let mut look_search = LookSearch {
                        variable_slot: usize::MAX,
                        result_kind: ResultKind::WrittenArray,
                        look_count: 0,
                    };
                    is_plain = look_search.check_value(assigned_value);
                    let is_whole = match &**assigned_value {
                        ScriptExpression::RandomNumber { .. }
                        | ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(_)) => true,
                        ScriptExpression::VariableRead {
                            variable_slot: read_slot,
                            ..
                        } => known_variables.whole_slots.contains(read_slot),
                        _ => false,
                    };
                    known_variables
                        .whole_slots
                        .retain(|whole_slot| whole_slot != variable_slot);
                    if self.is_own_variable(*variable_slot) {
                        if !known_variables.set_slots.contains(variable_slot) {
                            known_variables.set_slots.push(*variable_slot);
                        }
                        if is_whole {
                            known_variables.whole_slots.push(*variable_slot);
                        }
                    }
                }
                ScriptExpression::CombineAssign {
                    assign_target: AssignTarget::VariableSlot(variable_slot),
                    ..
                }
                | ScriptExpression::StepVariable {
                    assign_target: AssignTarget::VariableSlot(variable_slot),
                    ..
                } => {
                    is_plain = true;
                    known_variables
                        .whole_slots
                        .retain(|whole_slot| whole_slot != variable_slot);
                }
                _ => {}
            }
        } else if let ScriptStatement::PrintText(_) | ScriptStatement::EchoValue { .. } =
            script_statement
        {
            is_plain = true;
        }
        if !is_plain {
            known_variables.whole_slots.clear();
        }
    }

    /// The result a statement gives a variable, when what follows only
    /// looks into it.
    fn find_looked(
        &self,
        statement_list: &[ScriptStatement],
        given_index: usize,
        known_variables: &KnownVariables,
    ) -> Option<LookedResult> {
        let ScriptStatement::EvaluateExpression(ScriptExpression::AssignVariable {
            variable_slot,
            assigned_value,
            ..
        }) = &statement_list[given_index]
        else {
            return None;
        };
        let variable_slot = *variable_slot;
        let result_kind = find_result(assigned_value)?;
        if variable_slot < self.given_count || !self.is_own_variable(variable_slot) {
            return None;
        }
        // What it was made from, which must stay as it is.
        let mut read_slots = Vec::new();
        match (&**assigned_value, result_kind) {
            (ScriptExpression::ArrayLiteral { element_items, .. }, _) => {
                self.check_elements(element_items, known_variables, &mut read_slots)?;
            }
            (call_expression, _) => {
                let (_, argument_items) = find_call(call_expression)?;
                let is_range = matches!(
                    result_kind,
                    ResultKind::NumberRange | ResultKind::FloatRange
                );
                for (argument_index, argument_value) in argument_items.iter().enumerate() {
                    let is_simple = self.is_simple_value(
                        argument_value,
                        &known_variables.set_slots,
                        &mut read_slots,
                    );
                    // An array is never held: it would be copied when its
                    // variable is written.
                    if !is_simple && (argument_index == 0 && !is_range) {
                        return None;
                    }
                    if !is_simple && !is_plain_value(argument_value) {
                        return None;
                    }
                }
            }
        }
        if read_slots.contains(&variable_slot) {
            return None;
        }
        let mut look_search = LookSearch {
            variable_slot,
            result_kind,
            look_count: 0,
        };
        let mut last_index = given_index;
        let mut whole_slots = known_variables.whole_slots.clone();
        for (statement_index, script_statement) in statement_list
            .iter()
            .enumerate()
            .skip(given_index + 1)
            .take(MOST_WATCHED_STATEMENTS)
        {
            let look_count = look_search.look_count;
            let Some(changed_slot) = look_search.check_statement(script_statement) else {
                look_search.look_count = look_count;
                break;
            };
            if look_search.look_count != look_count {
                last_index = statement_index;
            }
            whole_slots.retain(|&whole_slot| Some(whole_slot) != changed_slot);
            if let Some(changed_slot) = changed_slot
                && (changed_slot == variable_slot
                    || read_slots.contains(&changed_slot)
                    || !self.is_own_variable(changed_slot))
            {
                break;
            }
        }
        if look_search.look_count == 0 {
            return None;
        }
        if let ScriptExpression::ArrayLiteral { element_items, .. } = &**assigned_value {
            let is_answered =
                statement_list[given_index + 1..=last_index]
                    .iter()
                    .all(|script_statement| {
                        find_statement_value(script_statement).is_none_or(|checked_value| {
                            is_answered_whole(checked_value, variable_slot, element_items)
                        })
                    });
            if !is_answered {
                return None;
            }
        }
        Some(LookedResult {
            variable_slot,
            result_kind,
            given_index,
            last_index,
            look_count: look_search.look_count,
            set_count: known_variables.set_slots.len(),
            whole_slots,
        })
    }

    /// Whether a value can be worked out again at each look with nothing
    /// said twice: one written in the script, or a variable that surely
    /// has a value, which is added to `read_slots`.
    fn is_simple_value(
        &self,
        script_expression: &ScriptExpression,
        set_slots: &[usize],
        read_slots: &mut Vec<usize>,
    ) -> bool {
        match script_expression {
            ScriptExpression::VariableRead { variable_slot, .. }
                if set_slots.contains(variable_slot) && self.is_own_variable(*variable_slot) =>
            {
                read_slots.push(*variable_slot);
                true
            }
            _ => is_plain_constant(script_expression),
        }
    }

    /// Whether a written array can be left out: each key known, none twice,
    /// and each value simple.
    fn check_elements(
        &self,
        element_items: &[ArrayElement],
        known_variables: &KnownVariables,
        read_slots: &mut Vec<usize>,
    ) -> Option<()> {
        if element_items.is_empty() || element_items.len() > MOST_WRITTEN_ELEMENTS {
            return None;
        }
        let mut variable_keys = 0;
        let mut number_keys = 0;
        for (element_index, array_element) in element_items.iter().enumerate() {
            if array_element.is_spread
                || !self.is_simple_value(
                    &array_element.element_value,
                    &known_variables.set_slots,
                    read_slots,
                )
            {
                return None;
            }
            match &array_element.key_value {
                None => number_keys += 1,
                Some(ScriptExpression::VariableRead { variable_slot, .. })
                    if known_variables.whole_slots.contains(variable_slot) =>
                {
                    read_slots.push(*variable_slot);
                    variable_keys += 1;
                }
                Some(ScriptExpression::ConstantValue(key_constant)) => {
                    match key_constant {
                        ScriptConstant::IntegerNumber(_) => number_keys += 1,
                        ScriptConstant::TextBytes(key_bytes)
                            if matches!(find_text_key(key_bytes), ArrayKey::TextKey(_)) => {}
                        _ => return None,
                    }
                    let is_repeated = element_items[..element_index].iter().any(|other_element| {
                        matches!(&other_element.key_value,
                            Some(ScriptExpression::ConstantValue(other_constant))
                                if other_constant == key_constant)
                    });
                    if is_repeated {
                        return None;
                    }
                }
                Some(_) => return None,
            }
        }
        let has_places = element_items
            .iter()
            .any(|array_element| array_element.key_value.is_none());
        let has_keys = element_items
            .iter()
            .any(|array_element| array_element.key_value.is_some());
        // A key of a variable may be any whole number, and one that is not
        // written depends on those before it.
        let is_known = !(has_places && has_keys)
            && (variable_keys == 0 || variable_keys == 1 && number_keys == 0);
        is_known.then_some(())
    }

    /// Changes the call that gives a result, and the looks into it.
    fn change_result(
        &mut self,
        statement_list: &mut [ScriptStatement],
        looked_result: &LookedResult,
        set_slots: &[usize],
    ) {
        let LookedResult {
            variable_slot,
            result_kind,
            given_index,
            last_index,
            set_count,
            ref whole_slots,
            ..
        } = *looked_result;
        let set_slots = &set_slots[..set_count];
        let ScriptStatement::EvaluateExpression(ScriptExpression::AssignVariable {
            assigned_value,
            line_number,
            ..
        }) = &mut statement_list[given_index]
        else {
            unreachable!("the statement gives the result");
        };
        let read_line = *line_number;
        if let ScriptExpression::ArrayLiteral { element_items, .. } = &mut **assigned_value {
            let element_items = core::mem::take(element_items);
            for script_statement in &mut statement_list[given_index + 1..=last_index] {
                visit_statement_parts(core::slice::from_mut(script_statement), &mut |tree_part| {
                    answer_written(tree_part, variable_slot, &element_items);
                });
            }
            // Taken out of the list once every result is changed.
            statement_list[given_index] = ScriptStatement::EvaluateExpression(
                ScriptExpression::ConstantValue(ScriptConstant::NullValue),
            );
            return;
        }
        let ScriptExpression::CallByName { argument_items, .. } = &mut **assigned_value else {
            unreachable!("a call gives the result");
        };
        // What is no variable, not written in the script and no sum of whole
        // numbers is worked out once, and held.
        let mut held_items = Vec::new();
        for argument_value in argument_items.iter_mut() {
            if !self.is_simple_value(argument_value, set_slots, &mut Vec::new())
                && !is_whole_sum(argument_value, whole_slots)
            {
                let held_slot = self.next_slot;
                self.next_slot += 1;
                let held_value = core::mem::replace(
                    argument_value,
                    ScriptExpression::VariableRead {
                        variable_slot: held_slot,
                        line_number: read_line,
                    },
                );
                held_items.push((held_slot, held_value));
            }
        }
        let call_expression = (**assigned_value).clone();
        let ScriptExpression::CallByName {
            argument_items,
            line_number: call_line,
            ..
        } = &call_expression
        else {
            unreachable!("a copy of the call");
        };
        let mut plan_items = argument_items.clone();
        for plan_value in &mut plan_items {
            if let ScriptExpression::VariableRead { variable_slot, .. } = plan_value
                && let Some(held_index) = held_items
                    .iter()
                    .position(|(held_slot, _)| held_slot == variable_slot)
            {
                let (held_slot, held_value) = held_items.remove(held_index);
                *plan_value = ScriptExpression::AssignVariable {
                    variable_slot: held_slot,
                    assigned_value: Box::new(held_value),
                    line_number: read_line,
                };
            }
        }
        let plan_look = create_look(result_kind.find_plan(), plan_items, *call_line);
        **assigned_value = create_fallback(plan_look, call_expression.clone());
        let mut look_change = LookChange {
            variable_slot,
            result_kind,
            call_expression: &call_expression,
            scope_looks: self,
            set_slots,
            whole_slots,
        };
        for script_statement in &mut statement_list[given_index + 1..=last_index] {
            visit_statement_parts(core::slice::from_mut(script_statement), &mut |tree_part| {
                look_change.change_part(tree_part);
            });
        }
    }

    /// Changes `count(array_keys(...))` and the like, where no variable has
    /// the result.
    fn count_directly(&self, tree_part: TreePart<'_>, set_slots: &[usize]) {
        match tree_part {
            TreePart::WrittenTarget(assign_target) => {
                visit_target_parts(assign_target, &mut |inner_part| {
                    self.count_directly(inner_part, set_slots);
                });
            }
            TreePart::ValueExpression(script_expression) => {
                // The names of a call's values go with the call.
                if let ScriptExpression::NamedCall(_) = script_expression {
                    return;
                }
                choose_by_test(script_expression);
                visit_expression_parts(script_expression, &mut |inner_part| {
                    self.count_directly(inner_part, set_slots);
                });
                if let Some([key_value, array_value]) = find_key_test(script_expression)
                    && let Some([text_value, number_value]) = find_joined_parts(key_value)
                    && [number_value, array_value].iter().all(|read_value| {
                        self.is_simple_value(read_value, set_slots, &mut Vec::new())
                    })
                    && let ScriptExpression::CallByName { line_number, .. } = &*script_expression
                {
                    let key_look = create_look(
                        JOINED_KEY_LOOK,
                        vec![
                            text_value.clone(),
                            number_value.clone(),
                            array_value.clone(),
                        ],
                        *line_number,
                    );
                    let tested_expression = script_expression.clone();
                    *script_expression = create_fallback(key_look, tested_expression);
                    return;
                }
                let Some((COUNT_FUNCTION | SIZE_FUNCTION, [counted_value])) =
                    find_call(script_expression)
                else {
                    return;
                };
                let Some(
                    result_kind @ (ResultKind::ListedKeys
                    | ResultKind::MatchingKeys
                    | ResultKind::ListedValues),
                ) = find_result(counted_value)
                else {
                    return;
                };
                let Some((_, argument_items)) = find_call(counted_value) else {
                    return;
                };
                let is_simple = argument_items.iter().all(|argument_value| {
                    self.is_simple_value(argument_value, set_slots, &mut Vec::new())
                });
                if !is_simple {
                    return;
                }
                let ScriptExpression::CallByName { line_number, .. } = &*script_expression else {
                    return;
                };
                let plan_look = create_look(
                    result_kind.find_plan(),
                    argument_items.to_vec(),
                    *line_number,
                );
                let counted_expression = script_expression.clone();
                *script_expression = create_fallback(plan_look, counted_expression);
            }
        }
    }
}

/// Whether an expression is a comparison or a test of a key, which gives
/// `true` or `false` with no jump.
fn is_plain_test(script_expression: &ScriptExpression) -> bool {
    matches!(script_expression, ScriptExpression::CompareValues { .. })
        || find_key_test(script_expression).is_some()
}

/// `<test> ? 1 : 0` is the test as a whole number, which takes no jump:
/// whether an array has a key can't be guessed.
fn choose_by_test(script_expression: &mut ScriptExpression) {
    if let ScriptExpression::ChooseValue {
        condition_value,
        chosen_value: Some(chosen_value),
        other_value,
        line_number,
    } = script_expression
        && let ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(1)) = **chosen_value
        && let ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(0)) = **other_value
        && is_plain_test(condition_value)
    {
        let inner_value = Box::new(core::mem::replace(
            &mut **condition_value,
            ScriptExpression::ConstantValue(ScriptConstant::NullValue),
        ));
        *script_expression = ScriptExpression::CastValue {
            cast_kind: CastKind::IntegerNumber,
            inner_value,
            line_number: *line_number,
        };
    }
}

/// Changes the looks into one result.
struct LookChange<'change, 'scope> {
    variable_slot: usize,
    result_kind: ResultKind,
    call_expression: &'change ScriptExpression,
    scope_looks: &'change mut ScopeLooks<'scope>,
    set_slots: &'change [usize],
    whole_slots: &'change [usize],
}

impl LookChange<'_, '_> {
    fn change_part(&mut self, tree_part: TreePart<'_>) {
        // A statement that looks into a result writes no element.
        let TreePart::ValueExpression(script_expression) = tree_part else {
            return;
        };
        visit_expression_parts(script_expression, &mut |inner_part| {
            self.change_part(inner_part);
        });
        let is_variable = |script_expression: &ScriptExpression| {
            matches!(script_expression, ScriptExpression::VariableRead { variable_slot, .. }
                if *variable_slot == self.variable_slot)
        };
        if let Some((function_number, [argument_value])) = find_call(script_expression)
            && is_variable(argument_value)
            && let Some(look_number) = self
                .result_kind
                .find_look(LookKind::CallFunction(function_number))
            && let ScriptExpression::CallByName { line_number, .. } = &*script_expression
        {
            *script_expression =
                create_look(look_number, vec![argument_value.clone()], *line_number);
            return;
        }
        let ScriptExpression::ReadOffset {
            container_value,
            key_value,
            line_number,
        } = script_expression
        else {
            return;
        };
        if !is_variable(container_value) {
            return;
        }
        let read_line = *line_number;
        let look_number = self
            .result_kind
            .find_look(LookKind::ReadElement)
            .expect("the look was found");
        // The key is worked out once.
        let is_simple =
            self.scope_looks
                .is_simple_value(key_value, self.set_slots, &mut Vec::new())
                || is_whole_sum(key_value, self.whole_slots);
        let look_key = if is_simple {
            (**key_value).clone()
        } else {
            let held_slot = self.scope_looks.next_slot;
            self.scope_looks.next_slot += 1;
            let held_value = core::mem::replace(
                &mut **key_value,
                ScriptExpression::VariableRead {
                    variable_slot: held_slot,
                    line_number: read_line,
                },
            );
            ScriptExpression::AssignVariable {
                variable_slot: held_slot,
                assigned_value: Box::new(held_value),
                line_number: read_line,
            }
        };
        let Some((_, argument_items)) = find_call(self.call_expression) else {
            unreachable!("a call gives the result");
        };
        let result_value = (**container_value).clone();
        let mut look_items = match self.result_kind {
            ResultKind::NumberRange => vec![result_value.clone()],
            ResultKind::FloatRange => vec![result_value.clone(), argument_items[2].clone()],
            _ => vec![result_value.clone(), argument_items[0].clone()],
        };
        look_items.push(look_key);
        // The array is made now, once, and is the variable's from here on.
        let kept_look = create_look(KEEP_ARRAY_LOOK, vec![result_value], read_line);
        **container_value = ScriptExpression::AssignVariable {
            variable_slot: self.variable_slot,
            assigned_value: Box::new(create_fallback(kept_look, self.call_expression.clone())),
            line_number: read_line,
        };
        let ordinary_look = core::mem::replace(
            script_expression,
            ScriptExpression::ConstantValue(ScriptConstant::NullValue),
        );
        *script_expression = create_fallback(
            create_look(look_number, look_items, read_line),
            ordinary_look,
        );
    }
}

/// Whether working a value out changes no variable and calls nothing of
/// the script's.
fn is_plain_value(script_expression: &ScriptExpression) -> bool {
    LookSearch {
        variable_slot: usize::MAX,
        result_kind: ResultKind::WrittenArray,
        look_count: 0,
    }
    .check_value(script_expression)
}

/// Whether a value is one step of arithmetic on whole numbers, which says
/// nothing however often it is worked out: of variables among `whole_slots`
/// and numbers written in the script.
fn is_whole_sum(script_expression: &ScriptExpression, whole_slots: &[usize]) -> bool {
    let ScriptExpression::ArithmeticValue {
        arithmetic_operator,
        left_value,
        right_value,
        ..
    } = script_expression
    else {
        return false;
    };
    let is_whole = |side_value: &ScriptExpression| match side_value {
        ScriptExpression::VariableRead { variable_slot, .. } => whole_slots.contains(variable_slot),
        ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(_)) => true,
        _ => false,
    };
    let is_quiet = match arithmetic_operator {
        ArithmeticOperator::AddOperator
        | ArithmeticOperator::SubtractOperator
        | ArithmeticOperator::MultiplyOperator => true,
        ArithmeticOperator::ModuloOperator => matches!(
            **right_value,
            ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(right_number))
                if right_number != 0
        ),
        _ => false,
    };
    is_quiet && is_whole(left_value) && is_whole(right_value)
}

/// The value a statement that [`LookSearch::check_statement`] knows works
/// out.
fn find_statement_value(script_statement: &ScriptStatement) -> Option<&ScriptExpression> {
    match script_statement {
        ScriptStatement::EchoValue { echo_value, .. } => Some(echo_value),
        ScriptStatement::ReturnValue { return_value, .. } => return_value.as_ref(),
        ScriptStatement::EvaluateExpression(script_expression) => Some(script_expression),
        _ => None,
    }
}

/// Whether each look of an expression into a written array is one
/// [`find_written_answer`] knows. The expression is copied, as a part of a
/// tree is only visited to be changed.
fn is_answered_whole(
    script_expression: &ScriptExpression,
    variable_slot: usize,
    element_items: &[ArrayElement],
) -> bool {
    let mut changed_expression = script_expression.clone();
    answer_written(
        TreePart::ValueExpression(&mut changed_expression),
        variable_slot,
        element_items,
    );
    let mut use_items = Vec::new();
    count_uses(
        TreePart::ValueExpression(&mut changed_expression),
        &mut use_items,
        &mut true,
    );
    use_items
        .get(variable_slot)
        .is_none_or(|&use_count| use_count == 0)
}

/// Puts what a written array holds where it is looked into.
fn answer_written(tree_part: TreePart<'_>, variable_slot: usize, element_items: &[ArrayElement]) {
    let TreePart::ValueExpression(script_expression) = tree_part else {
        return;
    };
    visit_expression_parts(script_expression, &mut |inner_part| {
        answer_written(inner_part, variable_slot, element_items);
    });
    let is_variable = |script_expression: &ScriptExpression| {
        matches!(script_expression, ScriptExpression::VariableRead { variable_slot: read_slot, .. }
            if *read_slot == variable_slot)
    };
    let look_kind = if let Some((function_number, [argument_value])) = find_call(script_expression)
        && is_variable(argument_value)
    {
        LookKind::CallFunction(function_number)
    } else if let ScriptExpression::ReadOffset {
        container_value, ..
    } = &*script_expression
        && is_variable(container_value)
    {
        LookKind::ReadElement
    } else {
        return;
    };
    if let Some(found_answer) = find_written_answer(script_expression, look_kind, element_items) {
        *script_expression = found_answer;
    }
}

/// What a look into a written array gives; `None` where that is not known.
fn find_written_answer(
    script_expression: &ScriptExpression,
    look_kind: LookKind,
    element_items: &[ArrayElement],
) -> Option<ScriptExpression> {
    let create_number = |whole_number: usize| {
        ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(whole_number as i64))
    };
    let read_key = |element_index: usize| match &element_items[element_index].key_value {
        Some(key_value) => key_value.clone(),
        None => create_number(element_index),
    };
    let last_index = element_items.len().checked_sub(1)?;
    let function_number = match look_kind {
        LookKind::CallFunction(function_number) => function_number,
        LookKind::ReadElement => {
            let ScriptExpression::ReadOffset { key_value, .. } = script_expression else {
                return None;
            };
            let read_index = match &**key_value {
                ScriptExpression::ConstantValue(ScriptConstant::TextBytes(key_bytes))
                    if !matches!(find_text_key(key_bytes), ArrayKey::TextKey(_)) =>
                {
                    return None;
                }
                ScriptExpression::ConstantValue(
                    ScriptConstant::IntegerNumber(_) | ScriptConstant::TextBytes(_),
                ) => (0..=last_index).find(|&element_index| read_key(element_index) == **key_value),
                _ => None,
            }?;
            return Some(element_items[read_index].element_value.clone());
        }
    };
    Some(match function_number {
        COUNT_FUNCTION | SIZE_FUNCTION => create_number(element_items.len()),
        FIRST_VALUE_FUNCTION => element_items[0].element_value.clone(),
        LAST_VALUE_FUNCTION => element_items[last_index].element_value.clone(),
        FIRST_KEY_FUNCTION => read_key(0),
        LAST_KEY_FUNCTION => read_key(last_index),
        IS_LIST_FUNCTION => {
            let mut has_variable = false;
            let mut is_list = true;
            for element_index in 0..=last_index {
                match read_key(element_index) {
                    ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(key_number)) => {
                        is_list &= key_number == element_index as i64;
                    }
                    ScriptExpression::ConstantValue(_) => is_list = false,
                    _ => has_variable = true,
                }
            }
            if has_variable && is_list {
                return None;
            }
            ScriptExpression::ConstantValue(ScriptConstant::BooleanValue(is_list))
        }
        _ => return None,
    })
}
