//! Calls of functions with parameters by reference (`&$name`, epic 19,
//! story 3): each such argument becomes the variable itself
//! ([`ScriptExpression::ShareVariable`]), not its value.

use crate::program_walk::{
    TreePart, visit_expression_parts, visit_statement_parts, visit_target_parts,
};
use crate::script_error::{ErrorKind, ScriptError};
use crate::script_program::{
    FunctionBody, NamedCall, ScriptConstant, ScriptExpression, ScriptFunction, ScriptProgram,
    ScriptStatement,
};

/// What makes nphp refuse a script with `&` it can't run as PHP does yet.
struct ReferenceRefusal {
    refusal_text: &'static str,
    line_number: u32,
}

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

/// What a call of each function gives variables to.
struct SharingCalls {
    /// By the function's index: which parameters are `&$name`; `None` when
    /// two functions of that name differ in it.
    parameter_items: Vec<Option<Vec<bool>>>,
    /// The names of those with one.
    sharing_names: Vec<String>,
}

fn list_sharing_calls(function_items: &[ScriptFunction]) -> SharingCalls {
    let list_shared = |function_body: &FunctionBody| -> Vec<bool> {
        function_body
            .parameter_items
            .iter()
            .map(|function_parameter| function_parameter.is_reference)
            .collect()
    };
    let parameter_items = function_items
        .iter()
        .map(|called_function| {
            let mut same_named = function_items
                .iter()
                .filter(|script_function| {
                    script_function
                        .function_name
                        .eq_ignore_ascii_case(&called_function.function_name)
                })
                .filter_map(|script_function| script_function.function_body.as_ref())
                .map(list_shared);
            let Some(first_shared) = same_named.next() else {
                return Some(Vec::new());
            };
            let is_same = same_named.all(|other_shared| {
                other_shared == first_shared
                    || !other_shared.contains(&true) && !first_shared.contains(&true)
            });
            is_same.then_some(first_shared)
        })
        .collect();
    let sharing_names = function_items
        .iter()
        .filter(|script_function| {
            script_function
                .function_body
                .as_ref()
                .is_some_and(FunctionBody::has_references)
        })
        .map(|script_function| script_function.function_name.clone())
        .collect();
    SharingCalls {
        parameter_items,
        sharing_names,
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
    visit_expression_parts(script_expression, &mut visit_inner);
    match script_expression {
        ScriptExpression::CompactNames { .. } => share_scope.collects_names = true,
        ScriptExpression::NamedCall(named_call) => {
            let NamedCall {
                call_expression, ..
            } = &**named_call;
            if let ScriptExpression::CallFunction {
                function_index,
                line_number,
                ..
            } = call_expression
                && has_shared(sharing_calls, *function_index)
            {
                first_refusal.get_or_insert(ReferenceRefusal {
                    refusal_text: "an argument by reference with a name",
                    line_number: *line_number,
                });
            }
        }
        ScriptExpression::CallByName {
            name_value,
            line_number,
            ..
        } => {
            let sharing_names = sharing_calls.sharing_names.iter().map(String::as_str);
            let is_other = match &**name_value {
                ScriptExpression::ConstantValue(ScriptConstant::TextBytes(name_bytes)) => {
                    !CALLING_NAMES
                        .into_iter()
                        .chain(sharing_names)
                        .any(|refused_name| {
                            name_bytes.eq_ignore_ascii_case(refused_name.as_bytes())
                        })
                }
                _ => false,
            };
            if !is_other {
                first_refusal.get_or_insert(ReferenceRefusal {
                    refusal_text: "a call that finds its function by name beside a parameter by \
                                   reference (\"&\")",
                    line_number: *line_number,
                });
            }
        }
        ScriptExpression::CallFunction {
            function_index,
            argument_items,
            line_number,
            ..
        } => {
            let Some(shared_items) = &sharing_calls.parameter_items[*function_index] else {
                first_refusal.get_or_insert(ReferenceRefusal {
                    refusal_text: "functions of one name with other parameters by reference",
                    line_number: *line_number,
                });
                return;
            };
            if !shared_items.contains(&true) {
                return;
            }
            let has_spread = argument_items.iter().any(|argument_value| {
                matches!(argument_value, ScriptExpression::SpreadValue { .. })
            });
            for (argument_value, _) in argument_items
                .iter_mut()
                .zip(shared_items)
                .filter(|(_, is_shared)| **is_shared)
            {
                match argument_value {
                    &mut ScriptExpression::VariableRead { variable_slot, .. } if !has_spread => {
                        *argument_value = ScriptExpression::ShareVariable { variable_slot };
                        share_scope.first_shared.get_or_insert(*line_number);
                    }
                    _ => {
                        first_refusal.get_or_insert(ReferenceRefusal {
                            refusal_text: "an argument by reference that isn't a variable",
                            line_number: *line_number,
                        });
                    }
                }
            }
        }
        _ => {}
    }
}

fn has_shared(sharing_calls: &SharingCalls, function_index: usize) -> bool {
    sharing_calls.parameter_items[function_index]
        .as_ref()
        .is_none_or(|shared_items| shared_items.contains(&true))
}
