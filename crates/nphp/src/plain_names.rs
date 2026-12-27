//! `global $$name;` with no table of the names a scope makes (epic 19,
//! story 4). Where every `$$name` of a function comes after that statement,
//! with the same `$name`, they are all one variable: a hidden one of the
//! function has its reference then, and each `$$name` is that one. Only for
//! a name that is a string and no variable the function has already, which
//! is looked at when the statement runs: the statements after it are there
//! twice, once for such a name and once as they were written.

use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;

use crate::program_walk::{
    TreePart, visit_expression_parts, visit_statement_parts, visit_target_parts,
};
use crate::script_program::{
    AssignTarget, ConditionBranch, FunctionBody, ScriptExpression, ScriptProgram, ScriptStatement,
};

/// The most parts of the tree the statements after a `global $$name;` have:
/// more are not worth having twice.
const MOST_COPIED_PARTS: usize = 400;

/// What the code does with the names of variables.
#[derive(Default)]
struct NameSurvey {
    /// Where `$name` is, of the names that are only such a variable.
    name_slots: Vec<usize>,
    /// How many `$$name` there are, but for those of `global`.
    use_count: usize,
    /// How many `global $$name;` there are.
    link_count: usize,
    /// Whether anything else may find a variable by its name, or needs
    /// `$$name` to be one the scope has by its name.
    has_other_names: bool,
    /// The variables something writes, those it takes the value of away
    /// and those it gives a reference.
    written_slots: Vec<usize>,
    unset_slots: Vec<usize>,
    shared_slots: Vec<usize>,
    makes_closures: bool,
    part_count: usize,
}

impl NameSurvey {
    fn note_name(&mut self, name_value: &ScriptExpression) {
        match name_value {
            ScriptExpression::VariableRead { variable_slot, .. } => {
                self.use_count += 1;
                self.name_slots.push(*variable_slot);
            }
            ScriptExpression::GlobalName { .. } => {}
            _ => self.has_other_names = true,
        }
    }

    fn note_part(&mut self, tree_part: TreePart<'_>) {
        self.part_count += 1;
        match tree_part {
            TreePart::WrittenTarget(assign_target) => {
                self.note_target(assign_target);
                visit_target_parts(assign_target, &mut |inner_part| self.note_part(inner_part));
            }
            TreePart::ValueExpression(script_expression) => {
                self.note_expression(script_expression);
                visit_expression_parts(script_expression, &mut |inner_part| {
                    self.note_part(inner_part);
                });
            }
        }
    }

    fn note_target(&mut self, assign_target: &AssignTarget) {
        match assign_target {
            AssignTarget::VariableSlot(variable_slot) => self.written_slots.push(*variable_slot),
            AssignTarget::NamedVariable { name_value, .. } => self.note_name(name_value),
            AssignTarget::SharedTarget(inner_target) => self.note_shared(inner_target),
            AssignTarget::TextOffset { .. } | AssignTarget::ElementList { .. } => {}
        }
    }

    /// What `&` is written before, or what gets the reference.
    fn note_shared(&mut self, shared_target: &AssignTarget) {
        if let AssignTarget::VariableSlot(variable_slot) = shared_target {
            self.shared_slots.push(*variable_slot);
        }
    }

    fn note_expression(&mut self, script_expression: &ScriptExpression) {
        match script_expression {
            ScriptExpression::VariableByName { name_value, .. }
            | ScriptExpression::AssignByName { name_value, .. } => self.note_name(name_value),
            ScriptExpression::LinkNames { name_value, .. } => {
                self.link_count += 1;
                match **name_value {
                    ScriptExpression::VariableRead { variable_slot, .. } => {
                        self.name_slots.push(variable_slot);
                    }
                    _ => self.has_other_names = true,
                }
            }
            ScriptExpression::AssignVariable { variable_slot, .. } => {
                self.written_slots.push(*variable_slot);
            }
            ScriptExpression::ShareVariable { variable_slot }
            | ScriptExpression::WalkVariable { variable_slot } => {
                self.shared_slots.push(*variable_slot);
            }
            ScriptExpression::ShareElement { element_target, .. } => {
                self.note_shared(element_target);
            }
            ScriptExpression::AssignReference {
                assign_target,
                source_target,
                ..
            } => {
                self.note_shared(assign_target);
                self.note_shared(source_target);
            }
            ScriptExpression::AssignShared(assign_shared) => {
                self.note_shared(&assign_shared.assign_target);
            }
            ScriptExpression::CreateClosure(_) => self.makes_closures = true,
            ScriptExpression::UseScope { .. }
            | ScriptExpression::CompactNames { .. }
            | ScriptExpression::EvalCode { .. }
            | ScriptExpression::IncludeFile { .. }
            | ScriptExpression::IncludePath { .. } => self.has_other_names = true,
            _ => {}
        }
    }
}

fn survey_statements(statement_list: &mut [ScriptStatement]) -> NameSurvey {
    let mut name_survey = NameSurvey::default();
    visit_statement_parts(statement_list, &mut |tree_part| {
        name_survey.note_part(tree_part);
    });
    note_statements(statement_list, &mut name_survey);
    name_survey
}

/// What the statements themselves do, which holds no part of the tree.
fn note_statements(statement_list: &[ScriptStatement], name_survey: &mut NameSurvey) {
    for script_statement in statement_list {
        match script_statement {
            ScriptStatement::UnsetVariable { assign_target, .. } => match assign_target {
                AssignTarget::VariableSlot(variable_slot) => {
                    name_survey.unset_slots.push(*variable_slot);
                }
                AssignTarget::NamedVariable { name_value, .. }
                    if !matches!(**name_value, ScriptExpression::GlobalName { .. }) =>
                {
                    name_survey.has_other_names = true;
                }
                _ => {}
            },
            ScriptStatement::LinkVariable(linked_variable) => {
                name_survey.shared_slots.push(linked_variable.variable_slot);
            }
            // The place `goto` goes to would be there twice.
            ScriptStatement::PlaceLabel(_)
            | ScriptStatement::JumpToLabel { .. }
            | ScriptStatement::DeclareFunction { .. } => name_survey.has_other_names = true,
            _ => {}
        }
        for inner_list in list_inner_statements(script_statement) {
            note_statements(inner_list, name_survey);
        }
    }
}

/// The lists of statements inside one.
fn list_inner_statements(script_statement: &ScriptStatement) -> Vec<&[ScriptStatement]> {
    match script_statement {
        ScriptStatement::IfBranch {
            branch_items,
            else_list,
        } => branch_items
            .iter()
            .map(|condition_branch| &condition_branch.body_list[..])
            .chain([&else_list[..]])
            .collect(),
        ScriptStatement::WhileLoop { body_list, .. }
        | ScriptStatement::DoLoop { body_list, .. }
        | ScriptStatement::ForLoop { body_list, .. }
        | ScriptStatement::WalkArray { body_list, .. } => vec![&body_list[..]],
        ScriptStatement::SwitchBranch { case_items, .. } => case_items
            .iter()
            .map(|switch_case| &switch_case.body_list[..])
            .collect(),
        _ => Vec::new(),
    }
}

/// The list that has the `global $$name;` of `name_slot`, and its place
/// there. `has_value`: whether the variable surely has a value there, as a
/// parameter has, and the variable of a `foreach` in its body.
fn find_link_list(
    statement_list: &mut Vec<ScriptStatement>,
    name_slot: usize,
    has_value: bool,
) -> Option<(&mut Vec<ScriptStatement>, usize)> {
    let link_index = statement_list.iter().position(|script_statement| {
        matches!(
            script_statement,
            ScriptStatement::EvaluateExpression(ScriptExpression::LinkNames { .. })
        )
    });
    if let Some(link_index) = link_index {
        return has_value.then_some((statement_list, link_index));
    }
    for script_statement in statement_list {
        let found_place = match script_statement {
            ScriptStatement::WalkArray {
                value_target,
                key_target,
                body_list,
                ..
            } => {
                let is_walked = [Some(&*value_target), key_target.as_ref()]
                    .into_iter()
                    .flatten()
                    .any(|walked_target| {
                        matches!(walked_target, AssignTarget::VariableSlot(walked_slot)
                            if *walked_slot == name_slot)
                    });
                find_link_list(body_list, name_slot, has_value || is_walked)
            }
            ScriptStatement::ForLoop { body_list, .. }
            | ScriptStatement::WhileLoop { body_list, .. }
            | ScriptStatement::DoLoop { body_list, .. } => {
                find_link_list(body_list, name_slot, has_value)
            }
            ScriptStatement::IfBranch {
                branch_items,
                else_list,
            } => branch_items
                .iter_mut()
                .map(|condition_branch| &mut condition_branch.body_list)
                .chain([else_list])
                .find_map(|body_list| find_link_list(body_list, name_slot, has_value)),
            _ => None,
        };
        if found_place.is_some() {
            return found_place;
        }
    }
    None
}

/// Makes each `$$name` the variable in `kept_slot`.
fn keep_names(tree_part: TreePart<'_>, kept_slot: usize) {
    match tree_part {
        TreePart::WrittenTarget(assign_target) => {
            if matches!(assign_target, AssignTarget::NamedVariable { name_value, .. }
                if matches!(**name_value, ScriptExpression::VariableRead { .. }))
            {
                *assign_target = AssignTarget::VariableSlot(kept_slot);
            }
            visit_target_parts(assign_target, &mut |inner_part| {
                keep_names(inner_part, kept_slot);
            });
        }
        TreePart::ValueExpression(script_expression) => {
            keep_expression_names(script_expression, kept_slot);
            visit_expression_parts(script_expression, &mut |inner_part| {
                keep_names(inner_part, kept_slot);
            });
        }
    }
}

fn keep_expression_names(script_expression: &mut ScriptExpression, kept_slot: usize) {
    let is_kept =
        |name_value: &ScriptExpression| matches!(name_value, ScriptExpression::VariableRead { .. });
    match script_expression {
        ScriptExpression::VariableByName {
            name_value,
            line_number,
        } if is_kept(name_value) => {
            *script_expression = ScriptExpression::VariableRead {
                variable_slot: kept_slot,
                line_number: *line_number,
            };
        }
        ScriptExpression::AssignByName {
            name_value,
            assigned_value,
            line_number,
        } if is_kept(name_value) => {
            *script_expression = ScriptExpression::AssignVariable {
                variable_slot: kept_slot,
                assigned_value: core::mem::replace(
                    assigned_value,
                    Box::new(ScriptExpression::PipedValue),
                ),
                line_number: *line_number,
            };
        }
        ScriptExpression::ShareElement { element_target, .. }
            if matches!(&*element_target,
            AssignTarget::NamedVariable { name_value, .. } if is_kept(name_value)) =>
        {
            *script_expression = ScriptExpression::ShareVariable {
                variable_slot: kept_slot,
            };
        }
        _ => {}
    }
}

fn keep_function_names(function_body: &mut FunctionBody) {
    let whole_survey = survey_statements(&mut function_body.statement_list);
    let Some(&name_slot) = whole_survey.name_slots.first() else {
        return;
    };
    if whole_survey.has_other_names
        || whole_survey.link_count != 1
        || whole_survey.use_count == 0
        || whole_survey
            .name_slots
            .iter()
            .any(|used_slot| *used_slot != name_slot)
        || whole_survey.shared_slots.contains(&name_slot)
        || whole_survey.unset_slots.contains(&name_slot)
    {
        return;
    }
    let is_given = match function_body.parameter_items.get(name_slot) {
        Some(function_parameter) if function_parameter.is_reference => return,
        function_parameter => function_parameter.is_some(),
    };
    let Some((link_list, link_index)) =
        find_link_list(&mut function_body.statement_list, name_slot, is_given)
    else {
        return;
    };
    let later_survey = survey_statements(&mut link_list[link_index + 1..]);
    if later_survey.use_count != whole_survey.use_count
        || later_survey.written_slots.contains(&name_slot)
        || later_survey.makes_closures
        || later_survey.part_count > MOST_COPIED_PARTS
    {
        return;
    }
    let ScriptStatement::EvaluateExpression(ScriptExpression::LinkNames {
        name_value,
        line_number,
    }) = link_list[link_index].clone()
    else {
        return;
    };
    // Its own name is one no script writes; a `$$name` that is that text
    // finds it as it finds any variable the function has.
    let scope_names = Rc::make_mut(&mut function_body.variable_names);
    let hidden_name = format!("${}", scope_names.find_name(name_slot).unwrap_or_default());
    if scope_names.find_slot(&hidden_name).is_some() {
        return;
    }
    let kept_slot = scope_names.add_name(&hidden_name);
    let else_list = link_list.split_off(link_index);
    let mut kept_list = else_list[1..].to_vec();
    visit_statement_parts(&mut kept_list, &mut |tree_part| {
        keep_names(tree_part, kept_slot);
    });
    link_list.push(ScriptStatement::IfBranch {
        branch_items: vec![ConditionBranch {
            condition_value: ScriptExpression::LinkPlainName {
                name_value,
                linked_slot: kept_slot,
                line_number,
            },
            body_list: kept_list,
        }],
        else_list,
    });
}

/// Gives every function whose `$$name`s are all one variable a hidden
/// variable for it.
pub fn keep_plain_names(script_program: &mut ScriptProgram) {
    if !script_program.shares_names {
        return;
    }
    for script_function in &mut script_program.function_items {
        if let Some(function_body) = &mut script_function.function_body
            && function_body.finds_variables_by_name
        {
            keep_function_names(function_body);
        }
    }
}
