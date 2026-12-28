//! Visits the parts of a script's syntax tree, to change them: which
//! variables are used with `&` is known only once the whole program is
//! read (epic 19, story 3). No arm takes "anything else": a new kind of
//! expression or statement says here what it holds.

use crate::script_program::{
    AssignTarget, CapturedValue, PatternElement, ScriptExpression, ScriptStatement,
};

/// Something in the tree that names a variable, or holds what does.
pub enum TreePart<'tree> {
    ValueExpression(&'tree mut ScriptExpression),
    WrittenTarget(&'tree mut AssignTarget),
}

type PartVisitor<'visit> = dyn FnMut(TreePart<'_>) + 'visit;

fn visit_each(value_items: &mut [ScriptExpression], visit_part: &mut PartVisitor<'_>) {
    for script_value in value_items {
        visit_part(TreePart::ValueExpression(script_value));
    }
}

fn visit_pattern(pattern_items: &mut [Option<PatternElement>], visit_part: &mut PartVisitor<'_>) {
    for pattern_element in pattern_items.iter_mut().flatten() {
        if let Some(key_value) = &mut pattern_element.key_value {
            visit_part(TreePart::ValueExpression(key_value));
        }
        visit_part(TreePart::WrittenTarget(&mut pattern_element.element_target));
    }
}

/// Shows `visit_part` what a target holds, not the target itself.
pub fn visit_target_parts(assign_target: &mut AssignTarget, visit_part: &mut PartVisitor<'_>) {
    match assign_target {
        AssignTarget::VariableSlot(_) => {}
        AssignTarget::NamedVariable { name_value, .. } => {
            visit_part(TreePart::ValueExpression(name_value));
        }
        AssignTarget::TextOffset {
            base_target,
            key_items,
            ..
        } => {
            visit_part(TreePart::WrittenTarget(base_target));
            for key_value in key_items.iter_mut().flatten() {
                visit_part(TreePart::ValueExpression(key_value));
            }
        }
        AssignTarget::ElementList { pattern_items } => visit_pattern(pattern_items, visit_part),
        AssignTarget::SharedTarget(inner_target) => {
            visit_part(TreePart::WrittenTarget(inner_target));
        }
    }
}

/// Shows `visit_part` what an expression holds, one level down, in the
/// order it is written.
pub fn visit_expression_parts(
    script_expression: &mut ScriptExpression,
    visit_part: &mut PartVisitor<'_>,
) {
    use ScriptExpression as Expression;
    match script_expression {
        #[cfg(not(nphp_runtime))]
        Expression::ArePlain { .. } => {}
        Expression::ConstantValue(_)
        | Expression::PlacePath { .. }
        | Expression::VariableRead { .. }
        | Expression::ListGlobals { .. }
        | Expression::CompactNames { .. }
        | Expression::CountArguments { .. }
        | Expression::ListArguments { .. }
        | Expression::ReadConstant { .. }
        | Expression::SharedName { .. }
        | Expression::LinkedName { .. }
        | Expression::ShareVariable { .. }
        | Expression::WalkVariable { .. }
        | Expression::PipedValue
        | Expression::IncludeFile { .. } => {}
        Expression::CreateClosure(closure_creation) => {
            for captured_value in &mut closure_creation.value_items {
                let (CapturedValue::GivenValue(given_value)
                | CapturedValue::ValueIfSet(given_value)
                | CapturedValue::NewReference(given_value)) = captured_value;
                visit_part(TreePart::ValueExpression(given_value));
            }
        }
        Expression::ShareElement { element_target, .. } => {
            visit_part(TreePart::WrittenTarget(element_target));
        }
        Expression::ShareResult { shared_value, .. } => {
            visit_part(TreePart::ValueExpression(shared_value));
        }
        Expression::ShareFound(found_argument) => {
            visit_part(TreePart::ValueExpression(
                &mut found_argument.argument_value,
            ));
        }
        Expression::ArrayLiteral { element_items, .. } => {
            for array_element in element_items {
                if let Some(key_value) = &mut array_element.key_value {
                    visit_part(TreePart::ValueExpression(key_value));
                }
                visit_part(TreePart::ValueExpression(&mut array_element.element_value));
            }
        }
        Expression::VariableByName {
            name_value: inner_value,
            ..
        }
        | Expression::GlobalName {
            name_value: inner_value,
            ..
        }
        | Expression::LinkNames {
            name_value: inner_value,
            ..
        }
        | Expression::LinkPlainName {
            name_value: inner_value,
            ..
        }
        | Expression::CheckFunction {
            checked_value: inner_value,
            ..
        }
        | Expression::FunctionValue {
            name_value: inner_value,
            ..
        }
        | Expression::SpreadValue {
            spread_value: inner_value,
            ..
        }
        | Expression::ReadArgument {
            position_value: inner_value,
            ..
        }
        | Expression::AssignVariable {
            assigned_value: inner_value,
            ..
        }
        | Expression::NotValue(inner_value)
        | Expression::SilencedValue(inner_value)
        | Expression::CheckEmpty(inner_value)
        | Expression::CastValue { inner_value, .. }
        | Expression::PrintValue {
            printed_value: inner_value,
            ..
        }
        | Expression::IncludePath {
            path_value: inner_value,
            ..
        }
        | Expression::EvalCode {
            code_value: inner_value,
            ..
        } => visit_part(TreePart::ValueExpression(inner_value)),
        Expression::UseScope { argument_items, .. }
        | Expression::CallFunction { argument_items, .. } => visit_each(argument_items, visit_part),
        Expression::CheckPresent { checked_items } => visit_each(checked_items, visit_part),
        Expression::CallByName {
            name_value,
            argument_items,
            ..
        } => {
            visit_part(TreePart::ValueExpression(name_value));
            visit_each(argument_items, visit_part);
        }
        Expression::NamedCall(named_call) => {
            visit_part(TreePart::ValueExpression(&mut named_call.call_expression));
        }
        Expression::SharedCall(shared_call) => {
            visit_part(TreePart::ValueExpression(&mut shared_call.call_expression));
        }
        Expression::AssignShared(assign_shared) => {
            visit_part(TreePart::WrittenTarget(&mut assign_shared.assign_target));
            visit_part(TreePart::ValueExpression(&mut assign_shared.source_value));
        }
        Expression::SpreadCall(spread_call) => {
            visit_part(TreePart::ValueExpression(&mut spread_call.call_expression));
        }
        Expression::TakeApart {
            pattern_items,
            source_value,
            ..
        } => {
            visit_pattern(pattern_items, visit_part);
            visit_part(TreePart::ValueExpression(source_value));
        }
        Expression::ChooseValue {
            condition_value,
            chosen_value,
            other_value,
            ..
        } => {
            visit_part(TreePart::ValueExpression(condition_value));
            if let Some(chosen_value) = chosen_value {
                visit_part(TreePart::ValueExpression(chosen_value));
            }
            visit_part(TreePart::ValueExpression(other_value));
        }
        Expression::JoinParts { part_items } => {
            for template_part in part_items {
                visit_part(TreePart::ValueExpression(&mut template_part.part_value));
            }
        }
        Expression::AssignOffset {
            assign_target,
            assigned_value: given_value,
        }
        | Expression::CombineAssign {
            assign_target,
            right_value: given_value,
            ..
        }
        | Expression::FillAssign {
            assign_target,
            filling_value: given_value,
            ..
        } => {
            visit_part(TreePart::WrittenTarget(assign_target));
            visit_part(TreePart::ValueExpression(given_value));
        }
        Expression::AssignReference {
            assign_target,
            source_target,
            ..
        } => {
            visit_part(TreePart::WrittenTarget(assign_target));
            visit_part(TreePart::WrittenTarget(source_target));
        }
        Expression::StepVariable { assign_target, .. } => {
            visit_part(TreePart::WrittenTarget(assign_target));
        }
        Expression::AssignByName {
            name_value: first_value,
            assigned_value: second_value,
            ..
        }
        | Expression::ReadOffset {
            container_value: first_value,
            key_value: second_value,
            ..
        }
        | Expression::FallbackValue {
            checked_value: first_value,
            other_value: second_value,
        }
        | Expression::PipeValue {
            left_value: first_value,
            piped_call: second_value,
        }
        | Expression::ArithmeticValue {
            left_value: first_value,
            right_value: second_value,
            ..
        }
        | Expression::JoinValues {
            left_value: first_value,
            right_value: second_value,
            ..
        }
        | Expression::CompareValues {
            left_value: first_value,
            right_value: second_value,
            ..
        }
        | Expression::LogicValue {
            left_value: first_value,
            right_value: second_value,
            ..
        }
        | Expression::RandomNumber {
            minimum_value: first_value,
            maximum_value: second_value,
            ..
        } => {
            visit_part(TreePart::ValueExpression(first_value));
            visit_part(TreePart::ValueExpression(second_value));
        }
        Expression::MatchValue {
            subject_value,
            arm_items,
            ..
        } => {
            visit_part(TreePart::ValueExpression(subject_value));
            for match_arm in arm_items {
                for (condition_value, _) in &mut match_arm.condition_items {
                    visit_part(TreePart::ValueExpression(condition_value));
                }
                visit_part(TreePart::ValueExpression(&mut match_arm.arm_value));
            }
        }
    }
}

/// Shows `visit_part` what the statements hold, and those inside them; not
/// the body of a function one declares, whose variables are its own.
pub fn visit_statement_parts(
    statement_list: &mut [ScriptStatement],
    visit_part: &mut PartVisitor<'_>,
) {
    use ScriptStatement as Statement;
    for script_statement in statement_list {
        match script_statement {
            #[cfg(not(nphp_runtime))]
            Statement::LeavePlain { .. } | Statement::ShareWalk(_) => {}
            Statement::PrintText(_)
            | Statement::LeaveLoop { .. }
            | Statement::ContinueLoop { .. }
            | Statement::DeclareFunction { .. }
            | Statement::PlaceLabel(_)
            | Statement::JumpToLabel { .. } => {}
            Statement::EchoValue { echo_value, .. } => {
                visit_part(TreePart::ValueExpression(echo_value));
            }
            Statement::UnsetVariable { assign_target, .. } => {
                visit_part(TreePart::WrittenTarget(assign_target));
            }
            Statement::EvaluateExpression(script_value) => {
                visit_part(TreePart::ValueExpression(script_value));
            }
            Statement::IfBranch {
                branch_items,
                else_list,
            } => {
                for condition_branch in branch_items {
                    visit_part(TreePart::ValueExpression(
                        &mut condition_branch.condition_value,
                    ));
                    visit_statement_parts(&mut condition_branch.body_list, visit_part);
                }
                visit_statement_parts(else_list, visit_part);
            }
            Statement::WhileLoop {
                condition_value,
                body_list,
                ..
            } => {
                visit_part(TreePart::ValueExpression(condition_value));
                visit_statement_parts(body_list, visit_part);
            }
            Statement::DoLoop {
                body_list,
                condition_value,
                ..
            } => {
                visit_statement_parts(body_list, visit_part);
                visit_part(TreePart::ValueExpression(condition_value));
            }
            Statement::ForLoop {
                start_items,
                condition_items,
                step_items,
                body_list,
                ..
            } => {
                visit_each(start_items, visit_part);
                visit_each(condition_items, visit_part);
                visit_each(step_items, visit_part);
                visit_statement_parts(body_list, visit_part);
            }
            Statement::WalkArray {
                walked_value,
                value_target,
                key_target,
                body_list,
                ..
            } => {
                visit_part(TreePart::ValueExpression(walked_value));
                visit_part(TreePart::WrittenTarget(value_target));
                if let Some(key_target) = key_target {
                    visit_part(TreePart::WrittenTarget(key_target));
                }
                visit_statement_parts(body_list, visit_part);
            }
            Statement::SwitchBranch {
                subject_value,
                case_items,
                ..
            } => {
                visit_part(TreePart::ValueExpression(subject_value));
                for switch_case in case_items {
                    if let Some(case_value) = &mut switch_case.case_value {
                        visit_part(TreePart::ValueExpression(case_value));
                    }
                    visit_statement_parts(&mut switch_case.body_list, visit_part);
                }
            }
            Statement::LinkVariable(linked_variable) => {
                if let Some(initial_value) = &mut linked_variable.initial_value {
                    visit_part(TreePart::ValueExpression(initial_value));
                }
                if let Some(shared_target) = &mut linked_variable.shared_target {
                    visit_part(TreePart::WrittenTarget(shared_target));
                }
            }
            Statement::ReturnValue { return_value, .. } => {
                if let Some(return_value) = return_value {
                    visit_part(TreePart::ValueExpression(return_value));
                }
            }
        }
    }
}
