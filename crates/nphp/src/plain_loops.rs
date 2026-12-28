//! The loops of a scope any of whose variables may get a reference by its
//! name (`shared_names.rs`; epic 19, story 4). Few of them ever do, and
//! never those that count, so that such a loop is there twice: once with
//! its variables as any other scope has them, and once with steps that look
//! for a reference in each. The first runs while none of its variables is a
//! reference: that is looked at where the loop starts, and after each
//! statement, or condition, that may give one a reference. From there it
//! goes on in the second, at the same place.
//!
//! A handler of errors (`set_error_handler`) may give the script's
//! variables references at any warning: with one set, the second runs.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

use crate::program_walk::{
    TreePart, visit_expression_parts, visit_statement_parts, visit_target_parts,
};
use crate::script_program::{
    AssignTarget, ConditionBranch, ScriptConstant, ScriptExpression, ScriptProgram, ScriptStatement,
};
use crate::shared_names::SharedNames;
use crate::shared_variables::{SharedScope, change_variable_uses};

/// The most parts of the tree a loop has that is there twice.
const MOST_LOOP_PARTS: usize = 2000;

/// The number of the first label made here, past those of any script.
pub const FIRST_OWN_LABEL: usize = usize::MAX / 2;

/// Which functions may give one of the script's own variables a reference
/// by its name, themselves or through those they call.
pub struct LinkingFunctions {
    /// By the functions' indexes.
    linking_items: Vec<bool>,
    links_any: bool,
    /// Whether a warning may run a function of the script: a loop looks
    /// for one then.
    may_handle_errors: bool,
}

/// What a function does for [`LinkingFunctions`].
#[derive(Default)]
struct FunctionCalls {
    shared_names: SharedNames,
    called_items: Vec<usize>,
    /// Whether it calls what only the moment of the call tells.
    calls_unknown: bool,
    may_handle_errors: bool,
    /// Whether it runs code that is read only then, whose functions may
    /// link any name.
    runs_found_code: bool,
}

impl FunctionCalls {
    fn note_part(&mut self, tree_part: TreePart<'_>) {
        match tree_part {
            TreePart::WrittenTarget(assign_target) => {
                visit_target_parts(assign_target, &mut |inner_part| self.note_part(inner_part));
            }
            TreePart::ValueExpression(script_expression) => {
                match script_expression {
                    ScriptExpression::CallFunction { function_index, .. } => {
                        self.called_items.push(*function_index);
                    }
                    ScriptExpression::CallByName {
                        name_value,
                        is_named,
                        ..
                    } => match **name_value {
                        ScriptExpression::ConstantValue(ScriptConstant::TextBytes(
                            ref name_bytes,
                        )) if *is_named => {
                            let sets_handler = matches!(
                                name_bytes.as_slice(),
                                b"set_error_handler" | b"restore_error_handler"
                            );
                            self.calls_unknown |= sets_handler;
                            self.may_handle_errors |= sets_handler;
                        }
                        _ => {
                            self.calls_unknown = true;
                            self.may_handle_errors = true;
                        }
                    },
                    ScriptExpression::IncludeFile { .. } => self.calls_unknown = true,
                    ScriptExpression::EvalCode { .. } | ScriptExpression::IncludePath { .. } => {
                        self.calls_unknown = true;
                        self.runs_found_code = true;
                    }
                    _ => {}
                }
                visit_expression_parts(script_expression, &mut |inner_part| {
                    self.note_part(inner_part);
                });
            }
        }
    }

    fn read_statements(statement_list: &mut [ScriptStatement]) -> FunctionCalls {
        let mut function_calls = FunctionCalls::default();
        visit_statement_parts(statement_list, &mut |tree_part| {
            function_calls.note_part(tree_part);
        });
        function_calls.shared_names = SharedNames::read_statements(statement_list);
        function_calls
    }
}

impl LinkingFunctions {
    pub fn read_program(script_program: &mut ScriptProgram) -> LinkingFunctions {
        let mut may_handle_errors = false;
        let mut runs_found_code = false;
        for script_file in &mut script_program.file_items {
            let file_calls = FunctionCalls::read_statements(&mut script_file.statement_list);
            may_handle_errors |= file_calls.may_handle_errors;
            runs_found_code |= file_calls.runs_found_code;
        }
        let call_items: Vec<FunctionCalls> = script_program
            .function_items
            .iter_mut()
            .map(|script_function| match &mut script_function.function_body {
                Some(function_body) => {
                    FunctionCalls::read_statements(&mut function_body.statement_list)
                }
                None => FunctionCalls::default(),
            })
            .collect();
        let mut linking_items: Vec<bool> = call_items
            .iter()
            .map(|function_calls| function_calls.shared_names.may_link(true))
            .collect();
        runs_found_code |= call_items
            .iter()
            .any(|function_calls| function_calls.runs_found_code);
        // Code found while the script runs may have a function that links a
        // name, and may set a handler of errors.
        let links_any = runs_found_code || linking_items.contains(&true);
        may_handle_errors |= runs_found_code
            || call_items
                .iter()
                .any(|function_calls| function_calls.may_handle_errors);
        let mut linking_functions = LinkingFunctions {
            linking_items: linking_items.clone(),
            links_any,
            may_handle_errors,
        };
        // A name several declarations have may be any of them.
        for (is_linking, script_function) in
            linking_items.iter_mut().zip(&script_program.function_items)
        {
            *is_linking |= links_any && script_function.is_contested;
        }
        loop {
            linking_functions.linking_items.clone_from(&linking_items);
            for (function_index, function_calls) in call_items.iter().enumerate() {
                linking_items[function_index] |= linking_functions.may_link_through(function_calls);
            }
            if linking_items == linking_functions.linking_items {
                return linking_functions;
            }
        }
    }

    fn may_link_through(&self, function_calls: &FunctionCalls) -> bool {
        self.links_any
            && (function_calls.calls_unknown
                || function_calls
                    .called_items
                    .iter()
                    .any(|&called_index| self.linking_items[called_index]))
    }
}

/// Marks the uses of the variables of one scope: those of
/// [`SharedScope::is_shared`], but in the first of a loop's two forms only
/// those of [`SharedScope::is_surely_shared`].
pub struct LoopMarker<'program> {
    pub shared_scope: &'program SharedScope,
    pub linking_functions: &'program LinkingFunctions,
    /// Whether it is the script's own scope, whose variables functions
    /// reach.
    pub is_script_scope: bool,
    /// The number of the next label, past those of the script.
    pub next_label: usize,
}

/// The two forms of a loop, while they are made.
struct LoopForms {
    /// The variables the first form uses as they are.
    plain_slots: RefCell<Vec<usize>>,
    first_label: usize,
    next_label: usize,
}

impl LoopMarker<'_> {
    /// Marks the statements of a scope. `is_first_run`: they run once, as
    /// soon as the function starts, so that nothing before them gave one of
    /// its variables a reference but what the code names.
    pub fn mark_statements(&mut self, statement_list: &mut [ScriptStatement], is_first_run: bool) {
        for script_statement in statement_list {
            if let ScriptStatement::IfBranch {
                branch_items,
                else_list,
            } = script_statement
                && let [condition_branch] = &mut branch_items[..]
                && let ScriptExpression::LinkPlainName { name_value, .. } =
                    &mut condition_branch.condition_value
                && is_first_run
            {
                self.mark_part(TreePart::ValueExpression(name_value), None);
                visit_statement_parts(&mut condition_branch.body_list, &mut |tree_part| {
                    self.mark_part(tree_part, Some(&RefCell::default()));
                });
                self.mark_statements(else_list, false);
                continue;
            }
            if self.has_loop(script_statement) {
                self.mark_loop(script_statement);
                continue;
            }
            let inner_lists = take_inner_lists(script_statement);
            visit_statement_parts(core::slice::from_mut(script_statement), &mut |tree_part| {
                self.mark_part(tree_part, None);
            });
            let mut inner_lists = inner_lists.into_iter();
            for inner_list in script_statement.list_inner_lists() {
                *inner_list = inner_lists.next().unwrap_or_default();
                self.mark_statements(inner_list, false);
            }
        }
    }

    /// Changes the variables' uses; with `plain_slots`, only those that
    /// surely are references somewhere, and the others are noted there.
    fn mark_part(&self, tree_part: TreePart<'_>, plain_slots: Option<&RefCell<Vec<usize>>>) {
        change_variable_uses(tree_part, &|variable_slot| {
            let is_marked = match plain_slots {
                Some(plain_slots) if !self.shared_scope.is_surely_shared(variable_slot) => {
                    let mut plain_slots = plain_slots.borrow_mut();
                    if !plain_slots.contains(&variable_slot) {
                        plain_slots.push(variable_slot);
                    }
                    false
                }
                _ => self.shared_scope.is_shared(variable_slot),
            };
            is_marked.then_some(ScriptExpression::SharedName {
                variable_slot,
                is_global: false,
            })
        });
    }

    fn has_loop(&self, script_statement: &ScriptStatement) -> bool {
        matches!(
            script_statement,
            ScriptStatement::ForLoop { .. }
                | ScriptStatement::WhileLoop { .. }
                | ScriptStatement::DoLoop { .. }
                | ScriptStatement::WalkArray { .. }
        )
    }

    /// Whether a part of a statement, without the statements inside it, may
    /// give any variable of the scope a reference.
    fn may_link(&self, statement_head: &mut ScriptStatement) -> bool {
        let function_calls = FunctionCalls::read_statements(core::slice::from_mut(statement_head));
        // Another file's code may do it in this scope.
        let mut includes_file = false;
        visit_statement_parts(core::slice::from_mut(statement_head), &mut |tree_part| {
            includes_file |= has_include(tree_part);
        });
        includes_file
            || function_calls.shared_names.may_link(false)
            || self.is_script_scope
                && (function_calls.shared_names.may_link(true)
                    || self.linking_functions.may_link_through(&function_calls))
    }

    /// Whether a loop can have two forms: every statement that may link a
    /// name is at a place both forms can go on from.
    fn can_split(&self, script_statement: &mut ScriptStatement, is_walk_shared: bool) -> bool {
        match script_statement {
            ScriptStatement::PlaceLabel(_)
            | ScriptStatement::JumpToLabel { .. }
            | ScriptStatement::DeclareFunction { .. } => return false,
            _ => {}
        }
        let is_shared_walk = is_walk_shared
            || matches!(script_statement, ScriptStatement::WalkArray { value_target, .. }
                if value_target.has_shared_target())
            || matches!(script_statement, ScriptStatement::SwitchBranch { .. });
        let mut inner_lists = take_inner_lists(script_statement);
        let may_link = self.may_link(script_statement);
        let has_place = !is_shared_walk
            && (looks_inside(script_statement)
                || matches!(
                    script_statement,
                    ScriptStatement::EvaluateExpression(_)
                        | ScriptStatement::EchoValue { .. }
                        | ScriptStatement::ReturnValue { .. }
                ));
        let can_split = (!may_link || has_place)
            && inner_lists
                .iter_mut()
                .flatten()
                .all(|inner_statement| self.can_split(inner_statement, is_shared_walk));
        give_inner_lists(script_statement, inner_lists);
        can_split
    }

    fn mark_loop(&mut self, script_statement: &mut ScriptStatement) {
        let mut part_count = 0;
        visit_statement_parts(core::slice::from_mut(script_statement), &mut |tree_part| {
            count_parts(tree_part, &mut part_count);
        });
        let can_split = part_count <= MOST_LOOP_PARTS && self.can_split(script_statement, false);
        if !can_split {
            visit_statement_parts(core::slice::from_mut(script_statement), &mut |tree_part| {
                self.mark_part(tree_part, None);
            });
            return;
        }
        let mut loop_forms = LoopForms {
            plain_slots: RefCell::default(),
            first_label: self.next_label,
            next_label: self.next_label,
        };
        let mut plain_list = vec![script_statement.clone()];
        self.mark_plain_form(&mut plain_list, &mut loop_forms);
        self.next_label = loop_forms.next_label;
        loop_forms.next_label = loop_forms.first_label;
        let null_statement = ScriptStatement::PrintText(Vec::new());
        let mut linked_list = vec![core::mem::replace(script_statement, null_statement)];
        self.mark_linked_form(&mut linked_list, &mut loop_forms);
        let mut slot_items: Vec<u32> = loop_forms
            .plain_slots
            .into_inner()
            .into_iter()
            .map(|variable_slot| variable_slot as u32)
            .collect();
        slot_items.sort_unstable();
        let looks_for_handler = self.is_script_scope
            && self.linking_functions.links_any
            && self.linking_functions.may_handle_errors;
        set_plain_slots(&mut plain_list, &slot_items, looks_for_handler);
        *script_statement = ScriptStatement::IfBranch {
            branch_items: vec![ConditionBranch {
                condition_value: ScriptExpression::ArePlain {
                    slot_items: slot_items.into(),
                    looks_for_handler,
                },
                body_list: plain_list,
            }],
            else_list: linked_list,
        };
    }

    /// The form that runs while no variable of it is a reference.
    fn mark_plain_form(
        &self,
        statement_list: &mut Vec<ScriptStatement>,
        loop_forms: &mut LoopForms,
    ) {
        for mut script_statement in core::mem::take(statement_list) {
            let mut inner_lists = take_inner_lists(&mut script_statement);
            let may_link = self.may_link(&mut script_statement);
            match &mut script_statement {
                ScriptStatement::EvaluateExpression(linking_value) if may_link => {
                    self.mark_linking_value(linking_value, &loop_forms.plain_slots);
                }
                script_statement => {
                    let plain_slots = (!may_link).then_some(&loop_forms.plain_slots);
                    visit_statement_parts(
                        core::slice::from_mut(script_statement),
                        &mut |tree_part| self.mark_part(tree_part, plain_slots),
                    );
                }
            }
            if matches!(script_statement, ScriptStatement::WalkArray { .. }) {
                statement_list.push(ScriptStatement::ShareWalk(loop_forms.take_label()));
            }
            let looks_inside = may_link && looks_inside(&script_statement);
            for inner_list in &mut inner_lists {
                let start_label = looks_inside.then(|| loop_forms.take_label());
                self.mark_plain_form(inner_list, loop_forms);
                if let Some(start_label) = start_label {
                    inner_list.insert(0, create_leave(start_label));
                }
            }
            give_inner_lists(&mut script_statement, inner_lists);
            statement_list.push(script_statement);
            if may_link {
                statement_list.push(create_leave(loop_forms.take_label()));
            }
        }
    }

    /// A value that may link a name, in the first form: what is surely
    /// used before that uses the variables as they are.
    fn mark_linking_value(
        &self,
        linking_value: &mut ScriptExpression,
        plain_slots: &RefCell<Vec<usize>>,
    ) {
        match linking_value {
            ScriptExpression::CallFunction { argument_items, .. } => {
                let mut is_linked = false;
                for argument_value in argument_items {
                    if is_linked {
                        self.mark_part(TreePart::ValueExpression(argument_value), None);
                        continue;
                    }
                    is_linked = self.may_link_in(argument_value);
                    if is_linked {
                        self.mark_linking_value(argument_value, plain_slots);
                    } else {
                        self.mark_part(
                            TreePart::ValueExpression(argument_value),
                            Some(plain_slots),
                        );
                    }
                }
            }
            ScriptExpression::ShareElement {
                element_target: AssignTarget::NamedVariable { name_value, .. },
                ..
            } => {
                let used_slots = (!self.may_link_in(name_value)).then_some(plain_slots);
                self.mark_part(TreePart::ValueExpression(name_value), used_slots);
            }
            ScriptExpression::AssignReference {
                assign_target: assign_target @ AssignTarget::VariableSlot(_),
                source_target: AssignTarget::NamedVariable { name_value, .. },
                ..
            } => {
                let used_slots = (!self.may_link_in(name_value)).then_some(plain_slots);
                self.mark_part(TreePart::ValueExpression(name_value), used_slots);
                self.mark_part(TreePart::WrittenTarget(assign_target), None);
            }
            // The text or the path is worked out before the code runs.
            ScriptExpression::EvalCode { code_value, .. }
            | ScriptExpression::IncludePath {
                path_value: code_value,
                ..
            } => self.mark_early_value(code_value, plain_slots),
            // The variable is written once the value is there.
            ScriptExpression::AssignVariable { assigned_value, .. } => {
                let null_value = ScriptExpression::ConstantValue(ScriptConstant::NullValue);
                let mut early_value = core::mem::replace(&mut **assigned_value, null_value);
                self.mark_early_value(&mut early_value, plain_slots);
                self.mark_part(TreePart::ValueExpression(linking_value), None);
                if let ScriptExpression::AssignVariable { assigned_value, .. }
                | ScriptExpression::AssignByName { assigned_value, .. } = linking_value
                {
                    **assigned_value = early_value;
                }
            }
            _ => self.mark_part(TreePart::ValueExpression(linking_value), None),
        }
    }

    /// Marks a value nothing before which links a name.
    fn mark_early_value(
        &self,
        early_value: &mut ScriptExpression,
        plain_slots: &RefCell<Vec<usize>>,
    ) {
        if self.may_link_in(early_value) {
            self.mark_linking_value(early_value, plain_slots);
        } else {
            self.mark_part(TreePart::ValueExpression(early_value), Some(plain_slots));
        }
    }

    /// [`Self::may_link`] of a value.
    fn may_link_in(&self, script_value: &mut ScriptExpression) -> bool {
        let null_value = ScriptExpression::ConstantValue(ScriptConstant::NullValue);
        let mut value_statement =
            ScriptStatement::EvaluateExpression(core::mem::replace(script_value, null_value));
        let may_link = self.may_link(&mut value_statement);
        if let ScriptStatement::EvaluateExpression(taken_value) = value_statement {
            *script_value = taken_value;
        }
        may_link
    }

    /// The other form, with the places the first goes on at.
    fn mark_linked_form(
        &self,
        statement_list: &mut Vec<ScriptStatement>,
        loop_forms: &mut LoopForms,
    ) {
        for mut script_statement in core::mem::take(statement_list) {
            let mut inner_lists = take_inner_lists(&mut script_statement);
            let may_link = self.may_link(&mut script_statement);
            visit_statement_parts(
                core::slice::from_mut(&mut script_statement),
                &mut |tree_part| self.mark_part(tree_part, None),
            );
            if matches!(script_statement, ScriptStatement::WalkArray { .. }) {
                statement_list.push(ScriptStatement::ShareWalk(loop_forms.take_label()));
            }
            let looks_inside = may_link && looks_inside(&script_statement);
            for inner_list in &mut inner_lists {
                let start_label = looks_inside.then(|| loop_forms.take_label());
                self.mark_linked_form(inner_list, loop_forms);
                if let Some(start_label) = start_label {
                    inner_list.insert(0, ScriptStatement::PlaceLabel(start_label));
                }
            }
            give_inner_lists(&mut script_statement, inner_lists);
            statement_list.push(script_statement);
            if may_link {
                statement_list.push(ScriptStatement::PlaceLabel(loop_forms.take_label()));
            }
        }
    }
}

impl LoopForms {
    fn take_label(&mut self) -> usize {
        self.next_label += 1;
        self.next_label - 1
    }
}

/// The lists of statements inside a statement, which has empty ones then.
pub fn take_inner_lists(script_statement: &mut ScriptStatement) -> Vec<Vec<ScriptStatement>> {
    script_statement
        .list_inner_lists()
        .into_iter()
        .map(core::mem::take)
        .collect()
}

/// Gives a statement its lists back ([`take_inner_lists`]).
pub fn give_inner_lists(
    script_statement: &mut ScriptStatement,
    inner_lists: Vec<Vec<ScriptStatement>>,
) {
    for (list_place, inner_list) in script_statement
        .list_inner_lists()
        .into_iter()
        .zip(inner_lists)
    {
        *list_place = inner_list;
    }
}

/// Whether what a statement works out before the statements inside it (the
/// condition of an `if` or of a loop) may link a name: each list of them
/// starts with a look then.
fn looks_inside(script_statement: &ScriptStatement) -> bool {
    matches!(
        script_statement,
        ScriptStatement::IfBranch { .. }
            | ScriptStatement::ForLoop { .. }
            | ScriptStatement::WhileLoop { .. }
            | ScriptStatement::DoLoop { .. }
    )
}

/// A place that leaves the first form ([`set_plain_slots`] tells it more).
fn create_leave(label_index: usize) -> ScriptStatement {
    ScriptStatement::LeavePlain {
        slot_items: Box::default(),
        looks_for_handler: false,
        label_index,
    }
}

/// Tells every place that leaves the first form which variables it looks
/// at, and whether for a handler of errors too, once all are known.
fn set_plain_slots(
    statement_list: &mut [ScriptStatement],
    known_slots: &[u32],
    is_handler_known: bool,
) {
    for script_statement in statement_list {
        if let ScriptStatement::LeavePlain {
            slot_items,
            looks_for_handler,
            ..
        } = script_statement
        {
            *slot_items = known_slots.into();
            *looks_for_handler = is_handler_known;
        }
        for inner_list in script_statement.list_inner_lists() {
            set_plain_slots(inner_list, known_slots, is_handler_known);
        }
    }
}

fn count_parts(tree_part: TreePart<'_>, part_count: &mut usize) {
    *part_count += 1;
    let mut visit_inner = |inner_part: TreePart<'_>| count_parts(inner_part, part_count);
    match tree_part {
        TreePart::WrittenTarget(assign_target) => {
            visit_target_parts(assign_target, &mut visit_inner);
        }
        TreePart::ValueExpression(script_expression) => {
            visit_expression_parts(script_expression, &mut visit_inner);
        }
    }
}

fn has_include(tree_part: TreePart<'_>) -> bool {
    let mut is_found = matches!(
        &tree_part,
        TreePart::ValueExpression(
            ScriptExpression::IncludeFile { .. } | ScriptExpression::IncludePath { .. }
        )
    );
    let mut visit_inner = |inner_part: TreePart<'_>| is_found |= has_include(inner_part);
    match tree_part {
        TreePart::WrittenTarget(assign_target) => {
            visit_target_parts(assign_target, &mut visit_inner);
        }
        TreePart::ValueExpression(script_expression) => {
            visit_expression_parts(script_expression, &mut visit_inner);
        }
    }
    is_found
}
