//! Calls of functions with parameters by reference (`&$name`, epic 19,
//! story 3): each such argument becomes the variable itself
//! ([`ScriptExpression::ShareVariable`]), not its value.

use crate::program_walk::{
    TreePart, visit_expression_parts, visit_statement_parts, visit_target_parts,
};
use crate::reference_blocks::SpreadSharing;
use crate::script_bytecode::find_changed_target;
use crate::script_error::{ErrorKind, ScriptError};
use crate::script_program::{
    ArgumentName, AssignTarget, FoundArgument, FunctionBody, NamedCall, ScriptConstant,
    ScriptExpression, ScriptFunction, ScriptProgram, ScriptStatement, SharedCall, SharedUse,
    SharingFunction, SpreadCall,
};
use crate::value_rules::FindKind;

/// What makes nphp refuse a script with `&` it can't run as PHP does yet.
struct ReferenceRefusal {
    refusal_text: &'static str,
    line_number: u32,
}

const REFUSED_SEARCH: &str =
    "a function of PHP's that calls one with a parameter by reference (\"&\")";
const REFUSED_SPREAD: &str =
    "\"...\" for a function of so many parameters, some by reference (\"&\")";
const REFUSED_PART: &str = "an argument by reference that is an element or a variable by its name";

/// Functions of PHP's that call one by its name.
const CALLING_NAMES: [&str; 4] = [
    "call_user_func",
    "call_user_func_array",
    "set_error_handler",
    "register_shutdown_function",
];

/// Gives a parameter `&$name` the variable of each call, not its value.
/// Refuses what isn't built yet (epic 19, story 3): a call that finds the
/// function while the script runs, and one that gives anything but a
/// variable.
pub fn share_call_arguments(script_program: &mut ScriptProgram) -> Result<(), ScriptError> {
    let called_items = list_sharing_calls(&script_program.function_items);
    let finds_script_names = script_program.finds_variables_by_name || script_program.uses_globals;
    let file_names: Vec<String> = script_program
        .file_items
        .iter()
        .map(|script_file| script_file.file_name.clone())
        .collect();
    let create_failure = |file_index: usize, reference_refusal: ReferenceRefusal| {
        ScriptError::create_error(
            ErrorKind::NotSupported,
            reference_refusal.refusal_text,
            &file_names[file_index],
            reference_refusal.line_number,
        )
    };
    let finds_names: Vec<bool> = script_program
        .function_items
        .iter()
        .map(|script_function| {
            script_function
                .function_body
                .as_ref()
                .is_some_and(|function_body| function_body.finds_variables_by_name)
        })
        .collect();
    for (file_index, script_file) in script_program.file_items.iter_mut().enumerate() {
        let is_reached = match script_file.frame_function {
            Some(function_index) => finds_names[function_index],
            None => finds_script_names,
        };
        share_list_arguments(&mut script_file.statement_list, &called_items, is_reached)
            .map_err(|reference_refusal| create_failure(file_index, reference_refusal))?;
    }
    for function_body in script_program
        .function_items
        .iter_mut()
        .filter_map(|script_function| script_function.function_body.as_mut())
    {
        share_list_arguments(
            &mut function_body.statement_list,
            &called_items,
            function_body.finds_variables_by_name,
        )
        .map_err(|reference_refusal| create_failure(function_body.file_index, reference_refusal))?;
    }
    Ok(())
}

/// The names of a function's parameters, and whether each is `&$name`.
#[derive(Debug, Clone, Default, PartialEq)]
struct SharedParameters {
    parameter_items: Vec<(String, bool)>,
    /// Whether it has `&...$rest`.
    is_rest_shared: bool,
}

impl SharedParameters {
    fn has_shared(&self) -> bool {
        self.is_rest_shared || self.parameter_items.iter().any(|(_, is_shared)| *is_shared)
    }

    fn is_shared(&self, argument_index: usize) -> bool {
        match self.parameter_items.get(argument_index) {
            Some((_, is_shared)) => *is_shared,
            None => self.is_rest_shared,
        }
    }

    /// The bytes [`SpreadSharing`] reads; `None` for a function with too
    /// many parameters for them.
    fn write_sharing(&self, function_name: &str, sharing_way: u8) -> Option<Vec<u8>> {
        if self.parameter_items.len() > SpreadSharing::PLACE_COUNT {
            return None;
        }
        let shared_places = (0..=SpreadSharing::PLACE_COUNT)
            .filter(|&argument_index| self.is_shared(argument_index))
            .fold(0_u64, |shared_places, argument_index| {
                shared_places | 1 << argument_index
            });
        let mut sharing_bytes = shared_places.to_le_bytes().to_vec();
        sharing_bytes.push(sharing_way);
        sharing_bytes.extend_from_slice(function_name.as_bytes());
        for (parameter_name, _) in &self.parameter_items {
            sharing_bytes.push(0);
            sharing_bytes.extend_from_slice(parameter_name.as_bytes());
        }
        Some(sharing_bytes)
    }
}

/// Reads the value of each call that may give a reference
/// (`function &name()`), where nothing takes the reference itself.
pub fn settle_call_results(script_program: &mut ScriptProgram) {
    let giving_names: Vec<String> = script_program
        .function_items
        .iter()
        .filter(|script_function| {
            script_function
                .function_body
                .as_ref()
                .is_some_and(|function_body| function_body.gives_reference)
        })
        .map(|script_function| script_function.function_name.clone())
        .collect();
    if giving_names.is_empty() {
        return;
    }
    let giving_items: Vec<bool> = script_program
        .function_items
        .iter()
        .map(|script_function| {
            giving_names
                .iter()
                .any(|giving_name| giving_name.eq_ignore_ascii_case(&script_function.function_name))
        })
        .collect();
    let function_lists = script_program
        .function_items
        .iter_mut()
        .filter_map(|script_function| script_function.function_body.as_mut())
        .map(|function_body| &mut function_body.statement_list);
    let file_lists = script_program
        .file_items
        .iter_mut()
        .map(|script_file| &mut script_file.statement_list);
    for statement_list in file_lists.chain(function_lists) {
        visit_statement_parts(statement_list, &mut |tree_part| {
            settle_part_result(tree_part, &giving_items);
        });
    }
}

fn settle_part_result(tree_part: TreePart<'_>, giving_items: &[bool]) {
    let mut visit_inner = |inner_part: TreePart<'_>| settle_part_result(inner_part, giving_items);
    let script_expression = match tree_part {
        TreePart::WrittenTarget(assign_target) => {
            visit_target_parts(assign_target, &mut visit_inner);
            return;
        }
        TreePart::ValueExpression(script_expression) => script_expression,
    };
    // What takes the call as it is.
    let held_call = match script_expression {
        ScriptExpression::SharedCall(shared_call) => Some(&mut shared_call.call_expression),
        ScriptExpression::ShareResult { shared_value, .. } => Some(&mut **shared_value),
        _ => None,
    };
    if let Some(held_call) = held_call {
        settle_inner_results(held_call, giving_items);
        return;
    }
    settle_inner_results(script_expression, giving_items);
    if let Some(line_number) = find_giving_call(script_expression, giving_items) {
        *script_expression = ScriptExpression::SharedCall(Box::new(SharedCall {
            call_expression: take_expression(script_expression),
            shared_use: SharedUse::ReadValue,
            line_number,
        }));
    }
}

/// [`settle_part_result`] of the parts of an expression: those of the call
/// itself, for one with names or `...`.
fn settle_inner_results(script_expression: &mut ScriptExpression, giving_items: &[bool]) {
    let call_expression = match script_expression {
        ScriptExpression::NamedCall(named_call) => &mut named_call.call_expression,
        ScriptExpression::SpreadCall(spread_call) => &mut spread_call.call_expression,
        _ => script_expression,
    };
    visit_expression_parts(call_expression, &mut |inner_part| {
        settle_part_result(inner_part, giving_items);
    });
}

/// The line of a call that may be one of a function that gives a reference.
fn find_giving_call(script_expression: &ScriptExpression, giving_items: &[bool]) -> Option<u32> {
    match script_expression {
        ScriptExpression::CallFunction {
            function_index,
            line_number,
            ..
        } => giving_items[*function_index].then_some(*line_number),
        // `call_user_func` gives values, but the step that makes its call is
        // the function's own.
        ScriptExpression::CallByName { line_number, .. } => Some(*line_number),
        ScriptExpression::NamedCall(named_call) => {
            find_giving_call(&named_call.call_expression, giving_items)
        }
        ScriptExpression::SpreadCall(spread_call) => {
            find_giving_call(&spread_call.call_expression, giving_items)
        }
        _ => None,
    }
}

/// What a call of each function gives variables to.
struct SharingCalls {
    /// By the function's index: the first function of that name with a
    /// body, and the name of each of its parameters, with whether it is
    /// `&$name`; `None` when two functions of that name differ in those.
    parameter_items: Vec<Option<(usize, SharedParameters)>>,
    /// Those with one: the index, the name and the parameters of each.
    sharing_functions: Vec<(usize, String, SharedParameters)>,
}

fn list_sharing_calls(function_items: &[ScriptFunction]) -> SharingCalls {
    let list_shared = |function_body: &FunctionBody| SharedParameters {
        parameter_items: function_body
            .list_parameter_names()
            .zip(&function_body.parameter_items)
            .map(|(parameter_name, function_parameter)| {
                (parameter_name.to_string(), function_parameter.is_reference)
            })
            .collect(),
        is_rest_shared: function_body.is_rest_reference,
    };
    let parameter_items = function_items
        .iter()
        .map(|called_function| {
            let mut same_named = function_items
                .iter()
                .enumerate()
                .filter(|(_, script_function)| {
                    script_function
                        .function_name
                        .eq_ignore_ascii_case(&called_function.function_name)
                })
                .filter_map(|(function_index, script_function)| {
                    Some((function_index, script_function.function_body.as_ref()?))
                });
            let Some((first_index, first_body)) = same_named.next() else {
                return Some((0, SharedParameters::default()));
            };
            let is_same = same_named.all(|(_, other_body)| {
                !first_body.has_references() && !other_body.has_references()
                    || list_shared(first_body) == list_shared(other_body)
            });
            is_same.then(|| (first_index, list_shared(first_body)))
        })
        .collect();
    let sharing_functions = function_items
        .iter()
        .enumerate()
        .filter_map(|(function_index, script_function)| {
            let function_body = script_function.function_body.as_ref()?;
            function_body.has_references().then(|| {
                (
                    function_index,
                    script_function.function_name.clone(),
                    list_shared(function_body),
                )
            })
        })
        .collect();
    SharingCalls {
        parameter_items,
        sharing_functions,
    }
}

/// [`share_arguments`] in one list of statements. `is_reached`: something
/// finds the scope's variables by their names.
fn share_list_arguments(
    statement_list: &mut [ScriptStatement],
    sharing_calls: &SharingCalls,
    is_reached: bool,
) -> Result<(), ReferenceRefusal> {
    let mut first_refusal = None;
    let mut share_scope = ShareScope {
        first_shared: None,
        collects_names: is_reached,
    };
    visit_statement_parts(statement_list, &mut |tree_part| {
        share_part_arguments(
            tree_part,
            sharing_calls,
            &mut share_scope,
            &mut first_refusal,
        );
    });
    match (first_refusal, share_scope.first_shared) {
        (Some(first_refusal), _) => Err(first_refusal),
        (None, Some(line_number)) if share_scope.collects_names => Err(ReferenceRefusal {
            refusal_text: "an argument by reference beside what finds variables by name \
                           (\"$$name\", $GLOBALS, compact and the like)",
            line_number,
        }),
        _ => Ok(()),
    }
}

/// What a list of statements does with its scope's variables.
struct ShareScope {
    /// The line of the first call that is given one.
    first_shared: Option<u32>,
    /// Whether something finds them by their names.
    collects_names: bool,
}

fn share_part_arguments(
    tree_part: TreePart<'_>,
    sharing_calls: &SharingCalls,
    share_scope: &mut ShareScope,
    first_refusal: &mut Option<ReferenceRefusal>,
) {
    let mut visit_inner = |inner_part: TreePart<'_>| {
        share_part_arguments(inner_part, sharing_calls, share_scope, first_refusal);
    };
    let script_expression = match tree_part {
        TreePart::WrittenTarget(assign_target) => {
            visit_target_parts(assign_target, &mut visit_inner);
            return;
        }
        TreePart::ValueExpression(script_expression) => script_expression,
    };
    match script_expression {
        // The call in it is part of it: its values have places by name.
        ScriptExpression::NamedCall(named_call) => {
            visit_expression_parts(&mut named_call.call_expression, &mut visit_inner);
        }
        _ => visit_expression_parts(script_expression, &mut visit_inner),
    }
    match script_expression {
        ScriptExpression::CompactNames { .. } => share_scope.collects_names = true,
        ScriptExpression::NamedCall(named_call) => {
            let NamedCall {
                call_expression,
                name_items,
            } = &mut **named_call;
            share_found_values(
                call_expression,
                name_items,
                sharing_calls,
                share_scope,
                first_refusal,
            );
            share_values(
                call_expression,
                name_items,
                sharing_calls,
                share_scope,
                first_refusal,
            );
        }
        ScriptExpression::CallByName { .. } => {
            share_found_values(
                script_expression,
                &[],
                sharing_calls,
                share_scope,
                first_refusal,
            );
        }
        ScriptExpression::CallFunction { .. } => {
            share_values(
                script_expression,
                &[],
                sharing_calls,
                share_scope,
                first_refusal,
            );
        }
        _ => {}
    }
}

/// Gives the parameters `&$name` of a call their variables. `name_items`:
/// the names of its last values.
fn share_values(
    call_expression: &mut ScriptExpression,
    name_items: &[ArgumentName],
    sharing_calls: &SharingCalls,
    share_scope: &mut ShareScope,
    first_refusal: &mut Option<ReferenceRefusal>,
) {
    let ScriptExpression::CallFunction {
        function_index,
        argument_items,
        argument_lines,
        line_number,
        ..
    } = call_expression
    else {
        return;
    };
    let Some((body_index, parameter_items)) = &sharing_calls.parameter_items[*function_index]
    else {
        first_refusal.get_or_insert(ReferenceRefusal {
            refusal_text: "functions of one name with other parameters by reference",
            line_number: *line_number,
        });
        return;
    };
    if !parameter_items.has_shared() {
        return;
    }
    let has_spread = argument_items
        .iter()
        .any(|argument_value| matches!(argument_value, ScriptExpression::SpreadValue { .. }));
    let first_named = argument_items.len() - name_items.len();
    let find_argument_line = |argument_index: usize| {
        argument_lines
            .get(argument_index)
            .copied()
            .unwrap_or(*line_number)
    };
    for (argument_index, argument_value) in argument_items.iter_mut().enumerate() {
        let parameter_index = match argument_index.checked_sub(first_named) {
            None => Some(argument_index),
            Some(name_index) => find_named_parameter(parameter_items, &name_items[name_index]),
        };
        let Some(parameter_index) =
            parameter_index.filter(|&parameter_index| parameter_items.is_shared(parameter_index))
        else {
            continue;
        };
        if matches!(argument_value, ScriptExpression::SpreadValue { .. }) {
            continue;
        }
        if let ScriptExpression::ShareElement { is_argument, .. } = argument_value {
            *is_argument = false;
            continue;
        }
        if let Some(element_target) = find_shared_element(argument_value) {
            *argument_value = ScriptExpression::ShareElement {
                element_target,
                is_argument: false,
            };
            continue;
        }
        if is_variable_part(argument_value) {
            first_refusal.get_or_insert(ReferenceRefusal {
                refusal_text: REFUSED_PART,
                line_number: *line_number,
            });
        } else if let ScriptExpression::VariableRead { variable_slot, .. } = *argument_value {
            *argument_value = ScriptExpression::ShareVariable { variable_slot };
            share_scope.first_shared.get_or_insert(*line_number);
        } else {
            let held_value = take_expression(argument_value);
            *argument_value = ScriptExpression::ShareResult {
                shared_value: Box::new(held_value),
                function_index: *body_index,
                parameter_index,
                line_number: find_argument_line(argument_index),
            };
        }
    }
    if has_spread {
        share_scope.first_shared.get_or_insert(*line_number);
        let call_line = *line_number;
        let function_name = find_function_name(sharing_calls, *body_index);
        let sharing_items = parameter_items
            .write_sharing(function_name, SpreadSharing::ELEMENT_WAY)
            .map(|sharing_bytes| vec![(*body_index, sharing_bytes)]);
        wrap_spread_call(
            call_expression,
            sharing_items,
            false,
            (call_line, first_refusal),
        );
    }
}

fn find_function_name(sharing_calls: &SharingCalls, function_index: usize) -> &str {
    sharing_calls
        .sharing_functions
        .iter()
        .find(|(sharing_index, _, _)| *sharing_index == function_index)
        .map_or("", |(_, function_name, _)| function_name)
}

/// Makes a call with `...` one that gives references too.
fn wrap_spread_call(
    call_expression: &mut ScriptExpression,
    sharing_items: Option<Vec<(usize, Vec<u8>)>>,
    is_found: bool,
    (line_number, first_refusal): (u32, &mut Option<ReferenceRefusal>),
) {
    let Some(sharing_items) = sharing_items else {
        first_refusal.get_or_insert(ReferenceRefusal {
            refusal_text: REFUSED_SPREAD,
            line_number,
        });
        return;
    };
    *call_expression = ScriptExpression::SpreadCall(Box::new(SpreadCall {
        call_expression: take_expression(call_expression),
        sharing_items,
        is_found,
    }));
}

/// Gives the variables of a call that finds its function while the script
/// runs, when it is one with parameters `&$name`.
fn share_found_values(
    call_expression: &mut ScriptExpression,
    name_items: &[ArgumentName],
    sharing_calls: &SharingCalls,
    share_scope: &mut ShareScope,
    first_refusal: &mut Option<ReferenceRefusal>,
) {
    let ScriptExpression::CallByName {
        name_value,
        argument_items,
        find_kind,
        line_number,
        ..
    } = call_expression
    else {
        return;
    };
    let mut refuse_call = |refusal_text: &'static str| {
        first_refusal.get_or_insert(ReferenceRefusal {
            refusal_text,
            line_number: *line_number,
        });
    };
    let call_line = *line_number;
    let called_name = find_written_name(name_value);
    if let Some(called_name) = called_name
        && CALLING_NAMES
            .iter()
            .any(|calling_name| called_name.eq_ignore_ascii_case(calling_name.as_bytes()))
    {
        // The function it calls gets values, with a warning for each.
        let calls_other = match argument_items.first() {
            Some(ScriptExpression::ConstantValue(ScriptConstant::NullValue)) => true,
            Some(callback_value) => find_written_name(callback_value).is_some_and(|name_bytes| {
                !sharing_calls
                    .sharing_functions
                    .iter()
                    .any(|(_, function_name, _)| is_same_name(name_bytes, function_name))
            }),
            None => true,
        };
        if !calls_other || !name_items.is_empty() {
            refuse_call(REFUSED_SEARCH);
        }
        return;
    }
    let found_functions: Vec<_> = sharing_calls
        .sharing_functions
        .iter()
        .filter(|(_, function_name, _)| {
            called_name.is_none_or(|name_bytes| is_same_name(name_bytes, function_name))
        })
        .collect();
    let has_spread = argument_items
        .iter()
        .any(|argument_value| matches!(argument_value, ScriptExpression::SpreadValue { .. }));
    if (has_spread || *find_kind == FindKind::ArrayCall) && !found_functions.is_empty() {
        share_scope.first_shared.get_or_insert(*line_number);
        let sharing_way = match find_kind {
            FindKind::ArrayCall => SpreadSharing::ARRAY_WAY,
            FindKind::UserCall => SpreadSharing::VALUE_WAY,
            _ => SpreadSharing::ELEMENT_WAY,
        };
        let sharing_items = found_functions
            .iter()
            .map(|(function_index, function_name, parameter_items)| {
                let sharing_bytes = parameter_items.write_sharing(function_name, sharing_way)?;
                Some((*function_index, sharing_bytes))
            })
            .collect();
        if sharing_way == SpreadSharing::ELEMENT_WAY {
            share_found_arguments(
                call_expression,
                name_items,
                &found_functions,
                share_scope,
                first_refusal,
            );
        }
        wrap_spread_call(
            call_expression,
            sharing_items,
            true,
            (call_line, first_refusal),
        );
        return;
    }
    share_found_arguments(
        call_expression,
        name_items,
        &found_functions,
        share_scope,
        first_refusal,
    );
}

/// [`share_found_values`] of the values that are no `...<value>`.
fn share_found_arguments(
    call_expression: &mut ScriptExpression,
    name_items: &[ArgumentName],
    found_functions: &[&(usize, String, SharedParameters)],
    share_scope: &mut ShareScope,
    first_refusal: &mut Option<ReferenceRefusal>,
) {
    let ScriptExpression::CallByName {
        argument_items,
        argument_lines,
        find_kind,
        line_number,
        ..
    } = call_expression
    else {
        return;
    };
    let mut refuse_call = |refusal_text: &'static str| {
        first_refusal.get_or_insert(ReferenceRefusal {
            refusal_text,
            line_number: *line_number,
        });
    };
    let first_named = argument_items.len() - name_items.len();
    let find_argument_line = |argument_index: usize| {
        argument_lines
            .get(argument_index)
            .copied()
            .unwrap_or(*line_number)
    };
    for (argument_index, argument_value) in argument_items.iter_mut().enumerate() {
        if matches!(argument_value, ScriptExpression::SpreadValue { .. }) {
            continue;
        }
        let mut sharing_items = Vec::new();
        for (function_index, function_name, parameter_items) in found_functions {
            let parameter_index = match argument_index.checked_sub(first_named) {
                None => Some(argument_index),
                Some(name_index) => find_named_parameter(parameter_items, &name_items[name_index]),
            };
            let Some(parameter_index) = parameter_index else {
                continue;
            };
            if !parameter_items.is_shared(parameter_index) {
                continue;
            }
            sharing_items.push(SharingFunction {
                function_index: *function_index,
                parameter_index,
                user_warning: (*find_kind == FindKind::UserCall).then(|| {
                    let shown_name = parameter_items
                        .parameter_items
                        .get(parameter_index)
                        .map(|(parameter_name, _)| format!(" (${parameter_name})"))
                        .unwrap_or_default();
                    format!(
                        "{function_name}(): Argument #{}{shown_name} must be passed by \
                         reference, value given",
                        parameter_index + 1
                    )
                }),
            });
        }
        if sharing_items.is_empty() {
            continue;
        }
        if *find_kind != FindKind::UserCall {
            if matches!(argument_value, ScriptExpression::ShareElement { .. })
                || is_variable_part(argument_value) && find_shared_element(argument_value).is_none()
            {
                refuse_call(REFUSED_PART);
                return;
            }
            if matches!(argument_value, ScriptExpression::VariableRead { .. }) {
                share_scope.first_shared.get_or_insert(*line_number);
            }
        }
        let held_value = take_expression(argument_value);
        *argument_value = ScriptExpression::ShareFound(Box::new(FoundArgument {
            argument_value: held_value,
            sharing_items,
            line_number: find_argument_line(argument_index),
        }));
    }
}

/// The name of a function, when it is written in the script.
fn find_written_name(name_value: &ScriptExpression) -> Option<&[u8]> {
    match name_value {
        ScriptExpression::ConstantValue(ScriptConstant::TextBytes(name_bytes)) => Some(name_bytes),
        _ => None,
    }
}

fn is_same_name(name_bytes: &[u8], function_name: &str) -> bool {
    name_bytes
        .strip_prefix(b"\\")
        .unwrap_or(name_bytes)
        .eq_ignore_ascii_case(function_name.as_bytes())
}

fn find_named_parameter(
    parameter_items: &SharedParameters,
    argument_name: &ArgumentName,
) -> Option<usize> {
    parameter_items
        .parameter_items
        .iter()
        .position(|(parameter_name, _)| *parameter_name == argument_name.argument_name)
}

/// The element of a variable an argument is.
fn find_shared_element(argument_value: &ScriptExpression) -> Option<AssignTarget> {
    find_changed_target(argument_value).filter(|changed_target| {
        matches!(changed_target, AssignTarget::TextOffset { base_target, .. }
            if matches!(**base_target, AssignTarget::VariableSlot(_)))
    })
}

/// Whether it is a variable nphp can't give to a parameter `&$name` yet: an
/// element of what a call gives, or one found by its name.
fn is_variable_part(argument_value: &ScriptExpression) -> bool {
    matches!(
        argument_value,
        ScriptExpression::ReadOffset { .. }
            | ScriptExpression::VariableByName { .. }
            | ScriptExpression::ListGlobals { .. }
    )
}

fn take_expression(script_expression: &mut ScriptExpression) -> ScriptExpression {
    core::mem::replace(
        script_expression,
        ScriptExpression::ConstantValue(ScriptConstant::NullValue),
    )
}
