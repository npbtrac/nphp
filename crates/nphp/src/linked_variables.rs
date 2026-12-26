//! `global $name;` and `static $name = <value>;` (epic 19, story 4). Both
//! link a variable of a scope with one of the script's own frame: the
//! script's variable of that name, or a slot after its variables that no
//! name finds, which keeps what a `static` variable has between calls.
//!
//! A declaration that comes before every other use of the variable makes
//! the variable that slot for the whole function: each use reads or writes
//! it there ([`ScriptExpression::LinkedName`]), with no reference made. Any
//! other links them when it runs, as PHP does: both have one reference.

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::program_walk::{
    TreePart, visit_expression_parts, visit_statement_parts, visit_target_parts,
};
use crate::script_program::{
    AssignTarget, FunctionBody, LinkedPlace, ScriptConstant, ScriptExpression, ScriptProgram,
    ScriptStatement, StaticStart,
};
use crate::shared_variables::{SharedSlotMap, change_variable_uses, list_shared_variables};
use crate::value_rules::ArithmeticOperator;

/// How a scope uses its variables, in the order the code is written.
struct UseCounter {
    /// How often each is used so far, by slot.
    use_items: Vec<u32>,
    /// Those used in a way only a variable of the scope itself can be.
    kept_items: Vec<bool>,
    /// The declarations, in order.
    found_items: Vec<FoundDeclaration>,
    /// What each is linked with, by slot.
    place_items: Vec<Option<LinkedPlace>>,
}

struct FoundDeclaration {
    variable_slot: usize,
    /// The uses from the declaration to the end of the list it is in.
    use_count: u32,
}

impl UseCounter {
    fn create_counter(variable_count: usize) -> UseCounter {
        UseCounter {
            use_items: vec![0; variable_count],
            kept_items: vec![false; variable_count],
            found_items: Vec::new(),
            place_items: vec![None; variable_count],
        }
    }

    fn note_part(&mut self, tree_part: TreePart<'_>) {
        match tree_part {
            TreePart::WrittenTarget(assign_target) => {
                visit_target_parts(assign_target, &mut |inner_part| self.note_part(inner_part));
                if let AssignTarget::VariableSlot(variable_slot) = *assign_target {
                    self.use_items[variable_slot] += 1;
                }
            }
            TreePart::ValueExpression(script_expression) => {
                visit_expression_parts(script_expression, &mut |inner_part| {
                    self.note_part(inner_part);
                });
                match script_expression {
                    ScriptExpression::VariableRead { variable_slot, .. }
                    | ScriptExpression::AssignVariable { variable_slot, .. } => {
                        self.use_items[*variable_slot] += 1;
                    }
                    ScriptExpression::ShareVariable { variable_slot }
                    | ScriptExpression::WalkVariable { variable_slot } => {
                        self.kept_items[*variable_slot] = true;
                    }
                    ScriptExpression::CompactNames { name_items, .. } => {
                        for (_, variable_slot) in name_items {
                            self.kept_items[*variable_slot] = true;
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn note_statements(&mut self, statement_list: &mut [ScriptStatement]) {
        let mut own_indexes = Vec::new();
        for script_statement in statement_list {
            if let ScriptStatement::LinkVariable(linked_variable) = script_statement {
                let variable_slot = linked_variable.variable_slot;
                let use_count = self.use_items[variable_slot];
                own_indexes.push(self.found_items.len());
                self.found_items.push(FoundDeclaration {
                    variable_slot,
                    use_count,
                });
                let linked_place = linked_variable.linked_place;
                if *self.place_items[variable_slot].get_or_insert(linked_place) != linked_place {
                    self.kept_items[variable_slot] = true;
                }
                if let Some(initial_value) = &mut linked_variable.initial_value {
                    self.note_part(TreePart::ValueExpression(initial_value));
                }
                // The value it starts with is that of the variable before.
                if self.use_items[variable_slot] != use_count {
                    self.kept_items[variable_slot] = true;
                }
                self.use_items[variable_slot] += 1;
                continue;
            }
            let mut inner_lists = script_statement.take_inner_lists();
            visit_statement_parts(core::slice::from_mut(script_statement), &mut |tree_part| {
                self.note_part(tree_part);
            });
            for inner_list in &mut inner_lists {
                self.note_statements(inner_list);
            }
            script_statement.give_inner_lists(inner_lists);
        }
        for own_index in own_indexes {
            let found_declaration = &mut self.found_items[own_index];
            found_declaration.use_count =
                self.use_items[found_declaration.variable_slot] - found_declaration.use_count;
        }
    }

    /// The variables that are their linked slots for the whole scope, by
    /// slot; none for a variable that isn't.
    fn list_linked(
        self,
        may_link: impl Fn(usize, LinkedPlace) -> bool,
    ) -> Vec<Option<LinkedPlace>> {
        let mut linked_items = vec![None; self.place_items.len()];
        for found_declaration in &self.found_items {
            let variable_slot = found_declaration.variable_slot;
            linked_items[variable_slot] = linked_items[variable_slot].or(self.place_items
                [variable_slot]
                .filter(|&linked_place| {
                    found_declaration.use_count == self.use_items[variable_slot]
                        && !self.kept_items[variable_slot]
                        && may_link(variable_slot, linked_place)
                }));
        }
        linked_items
    }
}

/// Settles every `global` and `static` of the program.
pub fn link_variables(script_program: &mut ScriptProgram) {
    if !script_program.links_variables {
        return;
    }
    let mut shared_slot_map = list_shared_variables(script_program);
    let mut included_functions: Vec<usize> = Vec::new();
    for script_file in &script_program.file_items {
        included_functions.extend(script_file.frame_function);
    }
    let ScriptProgram {
        file_items,
        function_items,
        unset_scope,
        global_slot_items,
        linked_global_slots,
        static_start_items,
        ..
    } = script_program;
    let is_unset_outside = |linked_place: LinkedPlace| match linked_place {
        LinkedPlace::GlobalVariable(global_index) => {
            unset_scope.is_reached_outside(global_slot_items[global_index] as usize)
        }
        LinkedPlace::StaticVariable(_) => false,
    };
    let mut note_global = |linked_place: LinkedPlace| {
        if let LinkedPlace::GlobalVariable(global_index) = linked_place {
            linked_global_slots.push(global_slot_items[global_index]);
        }
    };
    for (function_index, script_function) in function_items.iter_mut().enumerate() {
        let Some(function_body) = &mut script_function.function_body else {
            continue;
        };
        let mut settler = LinkSettler {
            linked_items: Vec::new(),
            is_script_scope: false,
            start_file: 0,
            is_file_code: false,
            static_start_items,
            note_global: &mut note_global,
        };
        if !function_body.finds_variables_by_name
            && !function_body.unset_scope.has_labels
            && !function_body.unset_scope.reaches_any_variable
            && !included_functions.contains(&function_index)
        {
            settler.linked_items = find_linked_items(
                function_body,
                (&mut shared_slot_map, function_index),
                &is_unset_outside,
            );
        }
        settler.settle_statements(&mut function_body.statement_list);
        let linked_items = settler.linked_items;
        if linked_items.iter().any(Option::is_some) {
            function_body.unset_scope.changes_in_place = true;
            visit_statement_parts(&mut function_body.statement_list, &mut |tree_part| {
                change_variable_uses(tree_part, &|variable_slot| {
                    linked_items[variable_slot]
                        .map(|linked_place| ScriptExpression::LinkedName { linked_place })
                });
            });
            script_program.changes_named_items = true;
        }
    }
    for (file_index, script_file) in file_items.iter_mut().enumerate() {
        LinkSettler {
            linked_items: Vec::new(),
            is_script_scope: script_file.frame_function.is_none(),
            start_file: file_index,
            is_file_code: true,
            static_start_items,
            note_global: &mut note_global,
        }
        .settle_statements(&mut script_file.statement_list);
    }
}

fn find_linked_items(
    function_body: &mut FunctionBody,
    (shared_slot_map, function_index): (&mut SharedSlotMap, usize),
    is_unset_outside: &dyn Fn(LinkedPlace) -> bool,
) -> Vec<Option<LinkedPlace>> {
    let mut use_counter = UseCounter::create_counter(function_body.variable_names.count_names());
    use_counter.note_statements(&mut function_body.statement_list);
    if use_counter.found_items.is_empty() {
        return Vec::new();
    }
    let shared_scope = shared_slot_map.find_scope(Some(function_index as u32));
    let given_count =
        function_body.parameter_items.len() + usize::from(function_body.rest_line.is_some());
    let captured_items = &function_body.captured_items;
    use_counter.list_linked(|variable_slot, linked_place| {
        variable_slot >= given_count
            && !captured_items
                .iter()
                .any(|captured_variable| captured_variable.variable_slot == variable_slot)
            && !function_body.unset_scope.may_unset(variable_slot)
            && !shared_scope.is_some_and(|shared_scope| shared_scope.may_share(variable_slot))
            && !is_unset_outside(linked_place)
    })
}

/// Says of each declaration of one scope what it does when it runs.
struct LinkSettler<'settled> {
    /// The scope's variables that are their linked slots, by slot.
    linked_items: Vec<Option<LinkedPlace>>,
    /// Whether the scope is the script's own.
    is_script_scope: bool,
    /// The file whose start gives the scope's `static` variables their
    /// first values.
    start_file: usize,
    /// Whether the code is a file's own, which has new `static` variables
    /// each time it runs.
    is_file_code: bool,
    static_start_items: &'settled mut Vec<StaticStart>,
    note_global: &'settled mut dyn FnMut(LinkedPlace),
}

impl LinkSettler<'_> {
    fn settle_statements(&mut self, statement_list: &mut Vec<ScriptStatement>) {
        for script_statement in statement_list.iter_mut() {
            if let ScriptStatement::LinkVariable(linked_variable) = script_statement {
                let linked_place = linked_variable.linked_place;
                let is_linked = self
                    .linked_items
                    .get(linked_variable.variable_slot)
                    .is_some_and(Option::is_some);
                let is_own_global =
                    self.is_script_scope && matches!(linked_place, LinkedPlace::GlobalVariable(_));
                if !is_linked && !is_own_global {
                    linked_variable.shared_target = Some(AssignTarget::SharedTarget(Box::new(
                        AssignTarget::VariableSlot(linked_variable.variable_slot),
                    )));
                    (self.note_global)(linked_place);
                }
                if let LinkedPlace::StaticVariable(static_index) = linked_place {
                    let start_value = linked_variable
                        .initial_value
                        .take_if(|initial_value| is_written_value(initial_value));
                    if start_value.is_some() || self.is_file_code && self.start_file != 0 {
                        self.static_start_items.push(StaticStart {
                            file_index: self.start_file,
                            static_index,
                            start_value,
                            is_fresh: self.is_file_code,
                        });
                    }
                }
                continue;
            }
            let mut inner_lists = script_statement.take_inner_lists();
            for inner_list in &mut inner_lists {
                self.settle_statements(inner_list);
            }
            script_statement.give_inner_lists(inner_lists);
        }
        // Nothing is left of one whose value is there from the start.
        statement_list.retain(|script_statement| {
            !matches!(script_statement, ScriptStatement::LinkVariable(linked_variable)
                if linked_variable.shared_target.is_none()
                    && linked_variable.initial_value.is_none()
                    && matches!(linked_variable.linked_place, LinkedPlace::StaticVariable(_)))
        });
    }
}

/// Whether the value is written in the script, and working it out does
/// nothing else: it is the same whenever that happens.
pub fn is_written_value(script_expression: &ScriptExpression) -> bool {
    match script_expression {
        ScriptExpression::ConstantValue(_) => true,
        // `-1`.
        ScriptExpression::ArithmeticValue {
            arithmetic_operator: ArithmeticOperator::MultiplyOperator,
            left_value,
            right_value,
            ..
        } => [left_value, right_value].iter().all(|side_value| {
            matches!(
                ***side_value,
                ScriptExpression::ConstantValue(
                    ScriptConstant::IntegerNumber(_) | ScriptConstant::FloatNumber(_)
                )
            )
        }),
        ScriptExpression::ArrayLiteral { element_items, .. } => {
            element_items.iter().all(|array_element| {
                !array_element.is_spread
                    && array_element.key_value.as_ref().is_none_or(|key_value| {
                        matches!(
                            key_value,
                            ScriptExpression::ConstantValue(
                                ScriptConstant::IntegerNumber(_) | ScriptConstant::TextBytes(_)
                            )
                        )
                    })
                    && is_written_value(&array_element.element_value)
            })
        }
        _ => false,
    }
}
