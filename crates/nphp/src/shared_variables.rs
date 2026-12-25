//! Which variables of a scope are used with `&` (epic 19, story 3). Every
//! use of one becomes that of a variable found by its name, whose name is
//! its slot ([`ScriptExpression::SharedName`]): it is read into a temporary
//! value and written back, by steps that look for a reference. All the
//! others stay as they are, and no step on them looks for one.

use alloc::boxed::Box;
use alloc::collections::BTreeSet;

use crate::program_walk::{
    TreePart, visit_expression_parts, visit_statement_parts, visit_target_parts,
};
use crate::script_error::{ErrorKind, ScriptError};
use crate::script_program::{AssignTarget, ScriptExpression, ScriptProgram, ScriptStatement};
use crate::value_rules::FindKind;

/// Gives the parameters `&$name` the variables of their calls. The code of
/// `eval` can't have one yet, nor can a script beside it, so the program's
/// runtime has only the refusal.
pub fn share_arguments(script_program: &mut ScriptProgram) -> Result<(), ScriptError> {
    let sharing_function = script_program
        .function_items
        .iter()
        .filter_map(|script_function| script_function.function_body.as_ref())
        .find(|function_body| function_body.has_references() || function_body.gives_reference);
    let Some(sharing_function) = sharing_function else {
        return refuse_new_elements(script_program);
    };
    if script_program.uses_eval || script_program.is_arriving_code {
        return Err(ScriptError::create_error(
            ErrorKind::NotSupported,
            "a function with \"&\" beside eval, or a file whose name is worked out",
            &script_program.file_items[sharing_function.file_index].file_name,
            sharing_function.declared_line,
        ));
    }
    #[cfg(not(nphp_runtime))]
    {
        crate::shared_arguments::share_call_arguments(script_program)?;
        crate::shared_arguments::settle_call_results(script_program);
    }
    refuse_new_elements(script_program)
}

/// Refuses `add($list[])` where `add` takes a value, as PHP does.
fn refuse_new_elements(script_program: &mut ScriptProgram) -> Result<(), ScriptError> {
    if !script_program.gives_new_elements {
        return Ok(());
    }
    let ScriptProgram {
        file_items,
        function_items,
        ..
    } = script_program;
    let mut refused_place = None;
    for (file_index, script_file) in file_items.iter_mut().enumerate() {
        visit_statement_parts(&mut script_file.statement_list, &mut |tree_part| {
            find_new_element(tree_part, file_index, &mut refused_place);
        });
    }
    for function_body in function_items
        .iter_mut()
        .filter_map(|script_function| script_function.function_body.as_mut())
    {
        let file_index = function_body.file_index;
        visit_statement_parts(&mut function_body.statement_list, &mut |tree_part| {
            find_new_element(tree_part, file_index, &mut refused_place);
        });
    }
    match refused_place {
        Some((file_index, line_number)) => Err(ScriptError::create_error(
            ErrorKind::DeclarationMistake,
            "Cannot use [] for reading",
            &file_items[file_index].file_name,
            line_number,
        )),
        None => Ok(()),
    }
}

fn find_new_element(
    tree_part: TreePart<'_>,
    file_index: usize,
    refused_place: &mut Option<(usize, u32)>,
) {
    let mut visit_inner =
        |inner_part: TreePart<'_>| find_new_element(inner_part, file_index, refused_place);
    match tree_part {
        TreePart::WrittenTarget(assign_target) => {
            visit_target_parts(assign_target, &mut visit_inner);
        }
        TreePart::ValueExpression(script_expression) => {
            visit_expression_parts(script_expression, &mut visit_inner);
            if let ScriptExpression::ShareElement {
                element_target: AssignTarget::TextOffset { line_number, .. },
                is_argument: true,
            } = script_expression
            {
                refused_place.get_or_insert((file_index, *line_number));
            }
        }
    }
}

/// Makes `$GLOBALS['name']` in the script's own code the variable itself,
/// where that is one used with `&`. `false` when a function names one so:
/// its steps don't look for a reference yet.
pub fn settle_global_names(script_program: &mut ScriptProgram) -> bool {
    let mut shared_slots = BTreeSet::new();
    for script_file in &mut script_program.file_items {
        if script_file.frame_function.is_none() {
            visit_statement_parts(&mut script_file.statement_list, &mut |tree_part| {
                collect_shared_slots(tree_part, &mut shared_slots);
            });
        }
    }
    let global_slots = &script_program.global_slot_items;
    let mut is_settled = true;
    let function_lists = script_program
        .function_items
        .iter_mut()
        .filter_map(|script_function| script_function.function_body.as_mut())
        .map(|function_body| (true, &mut function_body.statement_list));
    let file_lists = script_program.file_items.iter_mut().map(|script_file| {
        (
            script_file.frame_function.is_some(),
            &mut script_file.statement_list,
        )
    });
    for (is_inside, statement_list) in file_lists.chain(function_lists) {
        visit_statement_parts(statement_list, &mut |tree_part| {
            settle_global_name(
                tree_part,
                (global_slots, &shared_slots),
                &mut |name_value, slot| {
                    if is_inside {
                        is_settled = false;
                    } else {
                        *name_value = ScriptExpression::SharedName {
                            variable_slot: slot,
                        };
                    }
                },
            );
        });
    }
    is_settled
}

/// Gives `settle_name` each `$GLOBALS['name']` of one of the slots.
fn settle_global_name(
    tree_part: TreePart<'_>,
    (global_slots, shared_slots): (&[u32], &BTreeSet<usize>),
    settle_name: &mut dyn FnMut(&mut ScriptExpression, usize),
) {
    let mut visit_inner = |inner_part: TreePart<'_>| {
        settle_global_name(inner_part, (global_slots, shared_slots), settle_name);
    };
    match tree_part {
        TreePart::WrittenTarget(assign_target) => {
            visit_target_parts(assign_target, &mut visit_inner);
        }
        TreePart::ValueExpression(script_expression) => {
            visit_expression_parts(script_expression, &mut visit_inner);
            if let ScriptExpression::GlobalName {
                global_index: Some(global_index),
                ..
            } = script_expression
                && let variable_slot = global_slots[*global_index] as usize
                && shared_slots.contains(&variable_slot)
            {
                settle_name(script_expression, variable_slot);
            }
        }
    }
}

/// Changes the uses of the variables used with `&`, in every scope. Files
/// share the variables of the scope that includes them.
pub fn mark_shared_variables(script_program: &mut ScriptProgram) {
    let ScriptProgram {
        file_items,
        function_items,
        changes_named_items,
        ..
    } = script_program;
    for scope_function in (0..function_items.len()).map(Some).chain([None]) {
        let mut shared_slots = BTreeSet::new();
        // Its parameters are its first variables.
        if let Some(function_index) = scope_function
            && let Some(function_body) = &function_items[function_index].function_body
        {
            shared_slots.extend(
                function_body
                    .parameter_items
                    .iter()
                    .enumerate()
                    .filter(|(_, function_parameter)| function_parameter.is_reference)
                    .map(|(parameter_slot, _)| parameter_slot),
            );
        }
        let mut scope_lists: alloc::vec::Vec<&mut [ScriptStatement]> = file_items
            .iter_mut()
            .filter(|script_file| script_file.frame_function == scope_function)
            .map(|script_file| script_file.statement_list.as_mut_slice())
            .collect();
        if let Some(function_index) = scope_function
            && let Some(function_body) = &mut function_items[function_index].function_body
        {
            scope_lists.push(&mut function_body.statement_list);
        }
        for statement_list in &mut scope_lists {
            visit_statement_parts(statement_list, &mut |tree_part| {
                collect_shared_slots(tree_part, &mut shared_slots);
            });
        }
        if shared_slots.is_empty() {
            continue;
        }
        // What is read of one is let go of as soon as it is used, or an
        // array would be copied when it is written.
        *changes_named_items = true;
        for statement_list in scope_lists {
            visit_statement_parts(statement_list, &mut |tree_part| {
                change_shared_uses(tree_part, &shared_slots);
            });
        }
    }
}

fn collect_shared_slots(tree_part: TreePart<'_>, shared_slots: &mut BTreeSet<usize>) {
    let mut visit_inner = |inner_part: TreePart<'_>| collect_shared_slots(inner_part, shared_slots);
    match tree_part {
        TreePart::WrittenTarget(assign_target) => {
            visit_target_parts(assign_target, &mut visit_inner);
            if let AssignTarget::SharedTarget(inner_target) = assign_target
                && let AssignTarget::VariableSlot(variable_slot) = **inner_target
            {
                shared_slots.insert(variable_slot);
            }
        }
        TreePart::ValueExpression(script_expression) => {
            visit_expression_parts(script_expression, &mut visit_inner);
            if let ScriptExpression::ShareVariable { variable_slot } = script_expression {
                shared_slots.insert(*variable_slot);
            }
            if let ScriptExpression::ShareFound(found_argument) = script_expression
                && !found_argument.is_user_call()
                && let ScriptExpression::VariableRead { variable_slot, .. } =
                    found_argument.argument_value
            {
                shared_slots.insert(variable_slot);
            }
            // `name(...$list)` makes its elements references.
            if let ScriptExpression::SpreadCall(spread_call) = script_expression
                && let ScriptExpression::CallFunction { argument_items, .. }
                | ScriptExpression::CallByName {
                    argument_items,
                    find_kind: FindKind::VariableCall,
                    ..
                } = &spread_call.call_expression
            {
                shared_slots.extend(argument_items.iter().filter_map(|argument_value| {
                    match argument_value {
                        ScriptExpression::SpreadValue { spread_value, .. } => {
                            match **spread_value {
                                ScriptExpression::VariableRead { variable_slot, .. } => {
                                    Some(variable_slot)
                                }
                                _ => None,
                            }
                        }
                        _ => None,
                    }
                }));
            }
            if let ScriptExpression::AssignShared(assign_shared) = script_expression
                && let AssignTarget::VariableSlot(variable_slot) = assign_shared.assign_target
            {
                shared_slots.insert(variable_slot);
            }
            if let ScriptExpression::AssignReference {
                assign_target,
                source_target,
                ..
            } = script_expression
            {
                for shared_target in [assign_target, source_target] {
                    if let AssignTarget::VariableSlot(variable_slot) = shared_target {
                        shared_slots.insert(*variable_slot);
                    }
                }
            }
        }
    }
}

fn change_shared_uses(tree_part: TreePart<'_>, shared_slots: &BTreeSet<usize>) {
    let mut visit_inner = |inner_part: TreePart<'_>| change_shared_uses(inner_part, shared_slots);
    match tree_part {
        TreePart::WrittenTarget(assign_target) => {
            visit_target_parts(assign_target, &mut visit_inner);
            if let AssignTarget::VariableSlot(variable_slot) = *assign_target
                && shared_slots.contains(&variable_slot)
            {
                *assign_target = AssignTarget::NamedVariable {
                    name_value: Box::new(ScriptExpression::SharedName { variable_slot }),
                    line_number: 0,
                };
            }
        }
        TreePart::ValueExpression(script_expression) => {
            visit_expression_parts(script_expression, &mut visit_inner);
            match script_expression {
                &mut ScriptExpression::VariableRead {
                    variable_slot,
                    line_number,
                } if shared_slots.contains(&variable_slot) => {
                    *script_expression = ScriptExpression::VariableByName {
                        name_value: Box::new(ScriptExpression::SharedName { variable_slot }),
                        line_number,
                    };
                }
                ScriptExpression::AssignVariable {
                    variable_slot,
                    assigned_value,
                    line_number,
                } if shared_slots.contains(variable_slot) => {
                    let null_value = ScriptExpression::ConstantValue(
                        crate::script_program::ScriptConstant::NullValue,
                    );
                    *script_expression = ScriptExpression::AssignByName {
                        name_value: Box::new(ScriptExpression::SharedName {
                            variable_slot: *variable_slot,
                        }),
                        assigned_value: Box::new(core::mem::replace(
                            &mut **assigned_value,
                            null_value,
                        )),
                        line_number: *line_number,
                    };
                }
                _ => {}
            }
        }
    }
}
