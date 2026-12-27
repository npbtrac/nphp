//! References of variables found by their names (epic 19, story 4):
//! `global $$name;`, `&$$name`, `$$name = &$other;` and
//! `&$GLOBALS['name']`. Where the name is worked out while the script runs,
//! any variable of the scope may be the one, so that every use of each looks
//! for a reference there; the variables of all other scopes stay as they
//! are. Where all the names it can be are known (`known_functions.rs`),
//! only the variables of those names are.

use alloc::vec::Vec;

use crate::known_functions::KnownFunctions;
use crate::program_walk::{
    TreePart, visit_expression_parts, visit_statement_parts, visit_target_parts,
};
use crate::script_program::{AssignTarget, ScriptExpression, ScriptProgram, ScriptStatement};

/// The names one scope gives references to.
#[derive(Default)]
pub struct SharedNames {
    /// Any variable of the scope.
    shares_own: bool,
    /// Any of the script's own.
    shares_globals: bool,
    /// Those of the script's own whose names are written in the code, by
    /// their places in [`ScriptProgram::global_slot_items`].
    global_items: Vec<usize>,
    /// Those of the scope, and those of the script's own, that a name
    /// worked out may be, where all are known.
    named_slots: Vec<usize>,
    named_globals: Vec<usize>,
    /// Whether `$GLOBALS[<name>]` is there, with a name worked out.
    finds_globals: bool,
    /// Whether an element of a variable found by its name becomes one.
    changes_items: bool,
}

impl SharedNames {
    /// With nothing known of any name.
    pub fn read_statements(statement_list: &mut [ScriptStatement]) -> SharedNames {
        SharedNames::read_scope(statement_list, None)
    }

    /// `known_names`: what is known of the names, and the function whose
    /// scope it is.
    fn read_scope(
        statement_list: &mut [ScriptStatement],
        known_names: KnownNames<'_>,
    ) -> SharedNames {
        let mut shared_names = SharedNames::default();
        visit_statement_parts(statement_list, &mut |tree_part| {
            shared_names.note_part(tree_part, known_names);
        });
        shared_names
    }

    /// Whether any variable of the scope may be the one, or any of the
    /// script's own (`is_script_variable`).
    pub fn may_link(&self, is_script_variable: bool) -> bool {
        if is_script_variable {
            self.shares_globals
        } else {
            self.shares_own
        }
    }

    fn note_name(&mut self, name_value: &ScriptExpression, known_names: KnownNames<'_>) {
        match name_value {
            ScriptExpression::GlobalName {
                global_index: Some(global_index),
                ..
            } => self.global_items.push(*global_index),
            ScriptExpression::GlobalName { name_value, .. } => {
                self.note_worked_name(name_value, true, known_names);
            }
            _ => self.note_worked_name(name_value, false, known_names),
        }
    }

    /// A name worked out while the script runs, of one of the script's own
    /// variables (`is_script_variable`) or of the scope.
    fn note_worked_name(
        &mut self,
        name_value: &ScriptExpression,
        is_script_variable: bool,
        known_names: KnownNames<'_>,
    ) {
        let found_slots = known_names.and_then(|(known_functions, scope_function)| {
            known_functions.find_named_slots(scope_function, name_value, is_script_variable)
        });
        match found_slots {
            Some(found_slots) if is_script_variable => self.named_globals.extend(found_slots),
            Some(found_slots) => self.named_slots.extend(found_slots),
            None if is_script_variable => self.shares_globals = true,
            None => self.shares_own = true,
        }
    }

    /// What `&` is written before, or what gets the reference.
    fn note_target(&mut self, shared_target: &AssignTarget, known_names: KnownNames<'_>) {
        match shared_target {
            AssignTarget::NamedVariable { name_value, .. } => {
                self.note_name(name_value, known_names);
            }
            AssignTarget::TextOffset { base_target, .. } => {
                self.changes_items |= matches!(**base_target, AssignTarget::NamedVariable { .. });
            }
            _ => {}
        }
    }

    fn note_part(&mut self, tree_part: TreePart<'_>, known_names: KnownNames<'_>) {
        match tree_part {
            TreePart::WrittenTarget(assign_target) => {
                visit_target_parts(assign_target, &mut |inner_part| {
                    self.note_part(inner_part, known_names);
                });
                if let AssignTarget::SharedTarget(inner_target) = assign_target {
                    self.note_target(inner_target, known_names);
                }
            }
            TreePart::ValueExpression(script_expression) => {
                visit_expression_parts(script_expression, &mut |inner_part| {
                    self.note_part(inner_part, known_names);
                });
                match script_expression {
                    ScriptExpression::ShareElement { element_target, .. } => {
                        self.note_target(element_target, known_names);
                    }
                    ScriptExpression::AssignReference {
                        assign_target,
                        source_target,
                        ..
                    } => {
                        self.note_target(assign_target, known_names);
                        self.note_target(source_target, known_names);
                    }
                    ScriptExpression::AssignShared(assign_shared) => {
                        self.note_target(&assign_shared.assign_target, known_names);
                    }
                    ScriptExpression::ShareFound(found_argument)
                        if !found_argument.is_user_call() =>
                    {
                        let shared_target = crate::script_bytecode::find_changed_target(
                            &found_argument.argument_value,
                        );
                        if let Some(shared_target) = shared_target {
                            self.note_target(&shared_target, known_names);
                        }
                    }
                    ScriptExpression::LinkNames { name_value, .. } => {
                        self.note_worked_name(name_value, false, known_names);
                        self.note_worked_name(name_value, true, known_names);
                    }
                    ScriptExpression::GlobalName {
                        global_index: None, ..
                    } => self.finds_globals = true,
                    ScriptExpression::LinkPlainName { name_value, .. } => {
                        self.note_worked_name(name_value, true, known_names);
                    }
                    ScriptExpression::EvalCode { .. } | ScriptExpression::IncludePath { .. } => {
                        self.shares_own = true;
                        self.shares_globals = true;
                    }
                    _ => {}
                }
            }
        }
    }
}

/// What is known of the names, and the function whose scope is read.
type KnownNames<'known> = Option<(&'known KnownFunctions, Option<usize>)>;

/// Whether the script gives a reference to any variable whose name is
/// written for that or worked out.
pub fn has_worked_names(script_program: &mut ScriptProgram) -> bool {
    if !script_program.shares_names {
        return script_program.uses_eval && !script_program.is_arriving_code;
    }
    let file_lists = script_program
        .file_items
        .iter_mut()
        .map(|script_file| &mut script_file.statement_list);
    let function_lists = script_program
        .function_items
        .iter_mut()
        .filter_map(|script_function| script_function.function_body.as_mut())
        .map(|function_body| &mut function_body.statement_list);
    file_lists.chain(function_lists).any(|statement_list| {
        let shared_names = SharedNames::read_statements(statement_list);
        shared_names.shares_own
            || shared_names.shares_globals
            || shared_names.changes_items
            || !shared_names.global_items.is_empty()
    })
}

/// Finds the scopes any of whose variables may get a reference by its name
/// ([`ScriptProgram::sharing_scopes`]), and the script's own variables whose
/// names are written for that.
pub fn find_sharing_scopes(script_program: &mut ScriptProgram, known_functions: &KnownFunctions) {
    let ScriptProgram {
        file_items,
        function_items,
        global_slot_items,
        linked_global_slots,
        sharing_scopes,
        changes_named_items,
        links_known_names,
        ..
    } = script_program;
    let mut finds_globals = false;
    let mut note_names = |scope_function: Option<usize>, shared_names: SharedNames| {
        let scope_key = scope_function.map(|function_index| function_index as u32);
        // A function's variables all look for a reference, or none does.
        let shares_own =
            shared_names.shares_own || scope_key.is_some() && !shared_names.named_slots.is_empty();
        if shares_own && !sharing_scopes.contains(&scope_key) {
            sharing_scopes.push(scope_key);
        }
        if shared_names.shares_globals && !sharing_scopes.contains(&None) {
            sharing_scopes.push(None);
        }
        *changes_named_items |= shared_names.changes_items;
        finds_globals |= shared_names.finds_globals;
        linked_global_slots.extend(
            shared_names
                .global_items
                .iter()
                .map(|&global_index| global_slot_items[global_index]),
        );
        // Functions change them as those they name.
        for named_slot in shared_names.named_globals {
            if !global_slot_items.contains(&(named_slot as u32)) {
                global_slot_items.push(named_slot as u32);
            }
            linked_global_slots.push(named_slot as u32);
        }
        if scope_key.is_none() {
            linked_global_slots.extend(shared_names.named_slots.iter().map(|&slot| slot as u32));
        }
    };
    for script_file in file_items {
        let known_names = Some((known_functions, script_file.frame_function));
        let shared_names = SharedNames::read_scope(&mut script_file.statement_list, known_names);
        note_names(script_file.frame_function, shared_names);
    }
    for (function_index, script_function) in function_items.iter_mut().enumerate() {
        if let Some(function_body) = &mut script_function.function_body {
            let known_names = Some((known_functions, Some(function_index)));
            let shared_names =
                SharedNames::read_scope(&mut function_body.statement_list, known_names);
            note_names(Some(function_index), shared_names);
        }
    }
    *links_known_names = !finds_globals && !sharing_scopes.contains(&None);
}
