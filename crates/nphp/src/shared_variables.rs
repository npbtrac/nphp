//! Which variables of a scope are used with `&` (epic 19, story 3). Every
//! use of one becomes that of a variable found by its name, whose name is
//! its slot ([`ScriptExpression::SharedName`]): it is read into a temporary
//! value and written back, by steps that look for a reference. All the
//! others stay as they are, and no step on them looks for one.

use alloc::boxed::Box;
use alloc::vec::Vec;

#[cfg(not(nphp_runtime))]
use crate::known_functions::KnownFunctions;
#[cfg(not(nphp_runtime))]
use crate::plain_loops::{FIRST_OWN_LABEL, LinkingFunctions, LoopMarker};
use crate::program_walk::{
    TreePart, visit_expression_parts, visit_statement_parts, visit_target_parts,
};
use crate::script_error::{ErrorKind, ScriptError};
#[cfg(not(nphp_runtime))]
use crate::script_program::FunctionBody;
use crate::script_program::{
    AssignTarget, FunctionParameter, PlainFinder, ScriptExpression, ScriptProgram, ScriptStatement,
};
use crate::value_rules::FindKind;

/// Whether a call of the program may take or give a reference.
pub fn may_share_values(script_program: &ScriptProgram) -> bool {
    script_program.finds_outside_functions()
        || script_program
            .function_items
            .iter()
            .filter_map(|script_function| script_function.function_body.as_ref())
            .any(|function_body| function_body.has_references() || function_body.gives_reference)
}

/// Gives the parameters `&$name` the variables of their calls.
pub fn share_arguments(
    script_program: &mut ScriptProgram,
    #[cfg(not(nphp_runtime))] known_functions: Option<&KnownFunctions>,
    plain_finder: PlainFinder<'_>,
) -> Result<(), ScriptError> {
    if may_share_values(script_program) {
        crate::shared_arguments::share_call_arguments(
            script_program,
            #[cfg(not(nphp_runtime))]
            known_functions,
            plain_finder,
        )?;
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

#[inline(never)]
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
/// where that is one used with `&`.
pub fn settle_global_names(script_program: &mut ScriptProgram) {
    let mut shared_scope = SharedScope::default();
    let linked_slots = script_program.linked_global_slots.iter();
    shared_scope
        .shared_slots
        .insert_items(linked_slots.map(|&global_slot| global_slot as usize));
    if script_program.sharing_scopes.contains(&None) {
        shared_scope
            .shared_slots
            .insert_items(0..script_program.variable_names.count_names());
    }
    for script_file in &mut script_program.file_items {
        if script_file.frame_function.is_none() {
            visit_statement_parts(&mut script_file.statement_list, &mut |tree_part| {
                collect_shared_slots(tree_part, false, &mut shared_scope);
            });
        }
    }
    let shared_slots = shared_scope.shared_slots;
    let global_slots = &script_program.global_slot_items;
    for script_file in &mut script_program.file_items {
        if script_file.frame_function.is_some() {
            continue;
        }
        let statement_list = &mut script_file.statement_list;
        visit_statement_parts(statement_list, &mut |tree_part| {
            settle_global_name(
                tree_part,
                (global_slots, &shared_slots),
                &mut |name_value, slot| {
                    *name_value = ScriptExpression::SharedName {
                        variable_slot: slot,
                        is_global: true,
                    };
                },
            );
        });
    }
}

/// Gives `settle_name` each `$GLOBALS['name']` of one of the slots.
fn settle_global_name(
    tree_part: TreePart<'_>,
    (global_slots, shared_slots): (&[u32], &VariableSet),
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

/// The variables used with `&`, by the function whose scope they are in
/// (`None` for the script's own).
#[derive(Default)]
pub struct SharedSlotMap {
    /// In the order of their functions, the script's own scope first.
    scope_items: Vec<(Option<u32>, SharedScope)>,
}

impl SharedSlotMap {
    pub const fn create_empty() -> SharedSlotMap {
        SharedSlotMap {
            scope_items: Vec::new(),
        }
    }

    pub fn find_scope(&self, scope_key: Option<u32>) -> Option<&SharedScope> {
        let scope_index = self.find_place(scope_key).ok()?;
        Some(&self.scope_items[scope_index].1)
    }

    #[cfg(not(nphp_runtime))]
    pub(crate) fn change_scope(&mut self, scope_key: Option<u32>) -> Option<&mut SharedScope> {
        let scope_index = self.find_place(scope_key).ok()?;
        Some(&mut self.scope_items[scope_index].1)
    }

    /// Any of the scope's variables may be one. Code that arrives while the
    /// script runs (`is_arriving_code`) looks for one in each use; a loop
    /// of the script's is there twice (`plain_loops.rs`).
    fn share_every(&mut self, scope_key: Option<u32>, name_count: usize, is_arriving_code: bool) {
        let scope_index = match self.find_place(scope_key) {
            Ok(scope_index) => scope_index,
            Err(scope_index) => {
                self.scope_items
                    .insert(scope_index, (scope_key, SharedScope::default()));
                scope_index
            }
        };
        let shared_scope = &mut self.scope_items[scope_index].1;
        let mut every_slot = VariableSet::default();
        every_slot.insert_items(0..name_count);
        let named_slots = core::mem::replace(&mut shared_scope.shared_slots, every_slot);
        #[cfg(not(nphp_runtime))]
        if !is_arriving_code {
            shared_scope.sure_slots = Some(named_slots);
        }
        #[cfg(nphp_runtime)]
        let _ = (named_slots, is_arriving_code);
    }

    /// Each scope with its function.
    pub fn list_scopes(&mut self) -> &mut [(Option<u32>, SharedScope)] {
        &mut self.scope_items
    }

    /// The scope's place, or that of a new one.
    fn find_place(&self, scope_key: Option<u32>) -> Result<usize, usize> {
        self.scope_items
            .binary_search_by_key(&scope_key, |&(known_key, _)| known_key)
    }
}

/// Some of a scope's variables, a bit for each.
#[derive(Default)]
struct VariableSet {
    word_items: Vec<u64>,
}

impl VariableSet {
    fn contains(&self, variable_slot: &usize) -> bool {
        self.word_items
            .get(variable_slot / 64)
            .is_some_and(|set_word| set_word >> (variable_slot % 64) & 1 != 0)
    }

    fn insert(&mut self, variable_slot: usize) {
        let word_index = variable_slot / 64;
        if word_index >= self.word_items.len() {
            self.word_items.resize(word_index + 1, 0);
        }
        self.word_items[word_index] |= 1 << (variable_slot % 64);
    }

    fn is_empty(&self) -> bool {
        // A word is there for a bit in it or in a later one.
        self.word_items.is_empty()
    }

    fn list_slots(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.word_items.len() * 64).filter(|variable_slot| self.contains(variable_slot))
    }

    fn insert_items(&mut self, variable_slots: impl Iterator<Item = usize>) {
        variable_slots.for_each(|variable_slot| self.insert(variable_slot));
    }
}

/// The variables of one scope that are used with `&`.
#[derive(Default)]
pub struct SharedScope {
    /// Their slots.
    shared_slots: VariableSet,
    /// The calls that may be copied where they are, with the variables
    /// they give by reference: those need no reference when they are.
    call_items: Vec<SharingCall>,
    /// Those a `foreach` by reference goes over.
    walked_slots: VariableSet,
    /// Whether the code links one to something other than a variable of the
    /// scope, as `$list[0] = &$given;` and `static $given;` do, or gives one
    /// to a function that is only known when the call runs: that one needs
    /// a reference of its own.
    links_others: bool,
    /// Where any of the scope's variables may become a reference by its
    /// name, those that others make one; `None` where that is all of them.
    #[cfg(not(nphp_runtime))]
    sure_slots: Option<VariableSet>,
}

/// A call of a function of the program that gives it variables by
/// reference, each once, and everything else it gives as plain values.
struct SharingCall {
    function_index: usize,
    argument_count: usize,
    given_slots: Vec<usize>,
}

impl SharedScope {
    pub fn is_shared(&self, variable_slot: usize) -> bool {
        self.shared_slots.contains(&variable_slot)
    }

    /// Whether it is one by more than its name being worked out.
    #[cfg(not(nphp_runtime))]
    pub fn is_surely_shared(&self, variable_slot: usize) -> bool {
        match &self.sure_slots {
            Some(sure_slots) => sure_slots.contains(&variable_slot),
            None => self.is_shared(variable_slot),
        }
    }

    /// Whether the variable is one, or may be once
    /// [`Self::settle_calls`] has settled the calls.
    pub fn may_share(&self, variable_slot: usize) -> bool {
        self.is_shared(variable_slot)
            || self
                .call_items
                .iter()
                .any(|sharing_call| sharing_call.given_slots.contains(&variable_slot))
    }

    /// Whether it gives variables to calls that may be copied.
    pub fn gives_variables(&self) -> bool {
        !self.call_items.is_empty()
    }

    /// Whether no variable but these is used with `&`, but for those that
    /// may get a reference by their names, and none is given to a call that
    /// is copied.
    #[cfg(not(nphp_runtime))]
    pub fn shares_only(&self, linked_slots: &[u32]) -> bool {
        self.call_items.is_empty()
            && self
                .sure_slots
                .as_ref()
                .unwrap_or(&self.shared_slots)
                .list_slots()
                .all(|shared_slot| linked_slots.contains(&(shared_slot as u32)))
    }

    /// Whether these parameters' variables are the only ones, and the
    /// scope gives none to a call, or only to calls that are copied
    /// (`copies_calls`, once [`Self::settle_calls`] has settled them).
    pub fn is_only_shared(
        &self,
        parameter_items: &[FunctionParameter],
        copies_calls: bool,
    ) -> bool {
        !self.links_others
            && (copies_calls || self.call_items.is_empty())
            && self.shared_slots.list_slots().all(|shared_slot| {
                parameter_items
                    .get(shared_slot)
                    .is_some_and(|function_parameter| function_parameter.is_reference)
            })
    }

    /// Settles which calls are copied: those of `is_copied` (a function,
    /// by index, and how many values it is given) whose variables are used
    /// with `&` nowhere else. Those of the others need references. Gives
    /// whether some call is copied.
    pub fn settle_calls(&mut self, is_copied: impl Fn(usize, usize) -> bool) -> bool {
        loop {
            let shared_slots = &mut self.shared_slots;
            #[cfg(not(nphp_runtime))]
            let sure_slots = &mut self.sure_slots;
            let call_count = self.call_items.len();
            self.call_items.retain(|sharing_call| {
                let is_kept = is_copied(sharing_call.function_index, sharing_call.argument_count)
                    && !sharing_call
                        .given_slots
                        .iter()
                        .any(|given_slot| shared_slots.contains(given_slot));
                if !is_kept {
                    #[cfg(not(nphp_runtime))]
                    if let Some(sure_slots) = sure_slots {
                        sure_slots.insert_items(sharing_call.given_slots.iter().copied());
                    }
                    shared_slots.insert_items(sharing_call.given_slots.iter().copied());
                }
                is_kept
            });
            if self.call_items.len() == call_count {
                return call_count != 0;
            }
        }
    }
}

/// The variables a call gives by reference, when the call may be copied.
fn find_sharing_call(script_expression: &ScriptExpression) -> Option<SharingCall> {
    let ScriptExpression::CallFunction {
        function_index,
        argument_items,
        ..
    } = script_expression
    else {
        return None;
    };
    Some(SharingCall {
        function_index: *function_index,
        argument_count: argument_items.len(),
        given_slots: list_given_slots(argument_items)?,
    })
}

/// The slots of the variables a call gives by reference; `None` when it
/// gives none, one twice, or a value that is neither one nor a plain value.
pub fn list_given_slots(argument_items: &[ScriptExpression]) -> Option<Vec<usize>> {
    let mut given_slots = Vec::new();
    for argument_value in argument_items {
        match argument_value {
            ScriptExpression::ShareVariable { variable_slot }
                if !given_slots.contains(variable_slot) =>
            {
                given_slots.push(*variable_slot);
            }
            ScriptExpression::ShareVariable { .. }
            | ScriptExpression::ShareElement { .. }
            | ScriptExpression::ShareFound(_)
            | ScriptExpression::ShareResult { .. }
            | ScriptExpression::SpreadValue { .. } => return None,
            _ => {}
        }
    }
    (!given_slots.is_empty()).then_some(given_slots)
}

/// The variables used with `&` in every scope that has some. Files share
/// the variables of the scope that includes them.
pub fn list_shared_variables(script_program: &mut ScriptProgram) -> SharedSlotMap {
    let ScriptProgram {
        file_items,
        function_items,
        unset_scope,
        linked_global_slots,
        sharing_scopes,
        variable_names,
        is_arriving_code,
        ..
    } = script_program;
    let mut shared_slot_map = SharedSlotMap::create_empty();
    // `global` gives the script's variable a reference.
    if !linked_global_slots.is_empty() {
        let mut shared_scope = SharedScope::default();
        shared_scope
            .shared_slots
            .insert_items(linked_global_slots.iter().map(|&slot| slot as usize));
        merge_shared_scope(&mut shared_slot_map, None, shared_scope);
    }
    let find_scope_key =
        |scope_function: Option<usize>| scope_function.map(|function_index| function_index as u32);
    for (file_index, script_file) in file_items.iter_mut().enumerate() {
        let mut shared_scope = SharedScope::default();
        visit_statement_parts(&mut script_file.statement_list, &mut |tree_part| {
            collect_shared_slots(tree_part, file_index == 0, &mut shared_scope);
        });
        merge_shared_scope(
            &mut shared_slot_map,
            find_scope_key(script_file.frame_function),
            shared_scope,
        );
    }
    for (function_index, script_function) in function_items.iter_mut().enumerate() {
        let Some(function_body) = &mut script_function.function_body else {
            continue;
        };
        let mut shared_scope = SharedScope::default();
        // Its parameters are its first variables.
        shared_scope.shared_slots.insert_items(
            function_body
                .parameter_items
                .iter()
                .enumerate()
                .filter(|(_, function_parameter)| function_parameter.is_reference)
                .map(|(parameter_slot, _)| parameter_slot),
        );
        shared_scope.shared_slots.insert_items(
            function_body
                .captured_items
                .iter()
                .filter(|captured_variable| captured_variable.is_reference)
                .map(|captured_variable| captured_variable.variable_slot),
        );
        let is_first_file = function_body.file_index == 0;
        visit_statement_parts(&mut function_body.statement_list, &mut |tree_part| {
            collect_shared_slots(tree_part, is_first_file, &mut shared_scope);
        });
        merge_shared_scope(
            &mut shared_slot_map,
            find_scope_key(Some(function_index)),
            shared_scope,
        );
    }
    // A loop goes on over the array of a variable that lost it: it has the
    // variable's reference where one may.
    for (scope_function, shared_scope) in shared_slot_map.list_scopes() {
        let unset_scope = match scope_function {
            Some(function_index) => function_items[*function_index as usize]
                .function_body
                .as_ref()
                .map(|function_body| &function_body.unset_scope),
            None => Some(&*unset_scope),
        };
        let walked_slots = core::mem::take(&mut shared_scope.walked_slots);
        if let Some(unset_scope) = unset_scope {
            shared_scope
                .shared_slots
                .insert_items(walked_slots.list_slots().filter(|&walked_slot| {
                    unset_scope.may_unset(walked_slot)
                        || unset_scope.is_reached_outside(walked_slot)
                }));
        }
    }
    for &scope_key in &*sharing_scopes {
        let scope_names = match scope_key {
            None => Some(&*variable_names),
            Some(function_index) => function_items[function_index as usize]
                .function_body
                .as_ref()
                .map(|function_body| &function_body.variable_names),
        };
        if let Some(scope_names) = scope_names {
            shared_slot_map.share_every(scope_key, scope_names.count_names(), *is_arriving_code);
        }
    }
    shared_slot_map
}

fn merge_shared_scope(
    shared_slot_map: &mut SharedSlotMap,
    scope_key: Option<u32>,
    shared_scope: SharedScope,
) {
    let SharedScope {
        shared_slots,
        call_items,
        walked_slots,
        links_others,
        ..
    } = shared_scope;
    if shared_slots.is_empty() && call_items.is_empty() && walked_slots.is_empty() {
        return;
    }
    match shared_slot_map.find_place(scope_key) {
        Ok(scope_index) => {
            let kept_scope = &mut shared_slot_map.scope_items[scope_index].1;
            kept_scope
                .shared_slots
                .insert_items(shared_slots.list_slots());
            kept_scope.call_items.extend(call_items);
            kept_scope.links_others |= links_others;
            kept_scope
                .walked_slots
                .insert_items(walked_slots.list_slots());
        }
        Err(scope_index) => shared_slot_map.scope_items.insert(
            scope_index,
            (
                scope_key,
                SharedScope {
                    shared_slots,
                    call_items,
                    walked_slots,
                    links_others,
                    #[cfg(not(nphp_runtime))]
                    sure_slots: None,
                },
            ),
        ),
    }
}

/// Changes the uses of the variables of `shared_slot_map`.
pub fn mark_shared_variables(script_program: &mut ScriptProgram, shared_slot_map: &SharedSlotMap) {
    #[cfg(not(nphp_runtime))]
    let linking_functions = (!script_program.sharing_scopes.is_empty())
        .then(|| LinkingFunctions::read_program(script_program));
    let ScriptProgram {
        file_items,
        function_items,
        changes_named_items,
        ..
    } = script_program;
    let mut change_uses =
        |scope_function: Option<usize>,
         statement_list: &mut [ScriptStatement],
         #[cfg_attr(nphp_runtime, allow(unused_variables))] is_function_body: bool| {
            let shared_scope = shared_slot_map
                .find_scope(scope_function.map(|function_index| function_index as u32));
            if let Some(shared_scope) = shared_scope
                && !shared_scope.shared_slots.is_empty()
            {
                // What is read of one is let go of as soon as it is used, or
                // an array would be copied when it is written.
                *changes_named_items = true;
                #[cfg(not(nphp_runtime))]
                if shared_scope.sure_slots.is_some()
                    && let Some(linking_functions) = &linking_functions
                {
                    let mut loop_marker = LoopMarker {
                        shared_scope,
                        linking_functions,
                        is_script_scope: scope_function.is_none(),
                        next_label: FIRST_OWN_LABEL,
                    };
                    loop_marker.mark_statements(statement_list, is_function_body);
                    return;
                }
                visit_statement_parts(statement_list, &mut |tree_part| {
                    change_variable_uses(tree_part, &|variable_slot| {
                        shared_scope
                            .shared_slots
                            .contains(&variable_slot)
                            .then_some(ScriptExpression::SharedName {
                                variable_slot,
                                is_global: false,
                            })
                    });
                });
            }
        };
    for script_file in file_items {
        change_uses(
            script_file.frame_function,
            &mut script_file.statement_list,
            false,
        );
    }
    for (function_index, script_function) in function_items.iter_mut().enumerate() {
        if let Some(function_body) = &mut script_function.function_body {
            change_uses(
                Some(function_index),
                &mut function_body.statement_list,
                true,
            );
        }
    }
}

/// The function's body with the uses of its variables that have a
/// reference changed, as [`mark_shared_variables`] does: for a copy of it.
#[cfg(not(nphp_runtime))]
pub(crate) fn mark_body_variables(
    function_body: &FunctionBody,
    shared_scope: &SharedScope,
) -> FunctionBody {
    let mut marked_body = function_body.clone();
    visit_statement_parts(&mut marked_body.statement_list, &mut |tree_part| {
        change_variable_uses(tree_part, &|variable_slot| {
            shared_scope
                .is_shared(variable_slot)
                .then_some(ScriptExpression::SharedName {
                    variable_slot,
                    is_global: false,
                })
        });
    });
    marked_body
}

/// Adds the variables used with `&`. `copies_calls`: the code is of a file
/// whose calls may be copied.
fn collect_shared_slots(
    tree_part: TreePart<'_>,
    copies_calls: bool,
    shared_scope: &mut SharedScope,
) {
    // The variables of such a call are its own to add.
    let mut skips_given = false;
    if let TreePart::ValueExpression(script_expression) = &tree_part
        && copies_calls
        && let Some(sharing_call) = find_sharing_call(script_expression)
    {
        shared_scope.call_items.push(sharing_call);
        skips_given = true;
    }
    let mut visit_inner = |inner_part: TreePart<'_>| {
        let is_given = matches!(
            &inner_part,
            TreePart::ValueExpression(ScriptExpression::ShareVariable { .. })
        );
        if !(skips_given && is_given) {
            collect_shared_slots(inner_part, copies_calls, shared_scope);
        }
    };
    // Whose values have names is no call that is copied.
    if let TreePart::ValueExpression(ScriptExpression::NamedCall(named_call)) = tree_part {
        visit_expression_parts(&mut named_call.call_expression, &mut visit_inner);
        return;
    }
    match tree_part {
        TreePart::WrittenTarget(assign_target) => {
            visit_target_parts(assign_target, &mut visit_inner);
            if let AssignTarget::SharedTarget(inner_target) = assign_target
                && let AssignTarget::VariableSlot(variable_slot) = **inner_target
            {
                shared_scope.shared_slots.insert(variable_slot);
                shared_scope.links_others = true;
            }
        }
        TreePart::ValueExpression(script_expression) => {
            visit_expression_parts(script_expression, &mut visit_inner);
            if let ScriptExpression::ShareVariable { variable_slot } = script_expression {
                shared_scope.shared_slots.insert(*variable_slot);
            }
            #[cfg(not(nphp_runtime))]
            if let ScriptExpression::LinkPlainName { linked_slot, .. } = script_expression {
                shared_scope.shared_slots.insert(*linked_slot);
            }
            if let ScriptExpression::WalkVariable { variable_slot } = script_expression {
                shared_scope.walked_slots.insert(*variable_slot);
            }
            if let ScriptExpression::ShareFound(found_argument) = script_expression
                && !found_argument.is_user_call
                && let ScriptExpression::VariableRead { variable_slot, .. } =
                    found_argument.argument_value
            {
                shared_scope.shared_slots.insert(variable_slot);
                shared_scope.links_others = true;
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
                shared_scope
                    .shared_slots
                    .insert_items(argument_items.iter().filter_map(|argument_value| {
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
                shared_scope.shared_slots.insert(variable_slot);
            }
            if let ScriptExpression::AssignReference {
                assign_target,
                source_target,
                ..
            } = script_expression
            {
                for shared_target in [assign_target, source_target] {
                    match shared_target {
                        AssignTarget::VariableSlot(variable_slot) => {
                            shared_scope.shared_slots.insert(*variable_slot);
                        }
                        _ => shared_scope.links_others = true,
                    }
                }
            }
        }
    }
}

/// Changes each use of a variable `find_name` has a name for into that of
/// a variable found by that name.
pub fn change_variable_uses(
    tree_part: TreePart<'_>,
    find_name: &dyn Fn(usize) -> Option<ScriptExpression>,
) {
    let mut visit_inner = |inner_part: TreePart<'_>| change_variable_uses(inner_part, find_name);
    match tree_part {
        TreePart::WrittenTarget(assign_target) => {
            visit_target_parts(assign_target, &mut visit_inner);
            if let AssignTarget::VariableSlot(variable_slot) = *assign_target
                && let Some(name_value) = find_name(variable_slot)
            {
                *assign_target = AssignTarget::NamedVariable {
                    name_value: Box::new(name_value),
                    line_number: 0,
                };
            }
        }
        TreePart::ValueExpression(script_expression) => {
            visit_expression_parts(script_expression, &mut visit_inner);
            match script_expression {
                &mut ScriptExpression::WalkVariable { variable_slot }
                    if find_name(variable_slot).is_some() =>
                {
                    *script_expression = ScriptExpression::ShareVariable { variable_slot };
                }
                &mut ScriptExpression::VariableRead {
                    variable_slot,
                    line_number,
                } => {
                    if let Some(name_value) = find_name(variable_slot) {
                        *script_expression = ScriptExpression::VariableByName {
                            name_value: Box::new(name_value),
                            line_number,
                        };
                    }
                }
                ScriptExpression::AssignVariable {
                    variable_slot,
                    assigned_value,
                    line_number,
                } => {
                    if let Some(name_value) = find_name(*variable_slot) {
                        let null_value = ScriptExpression::ConstantValue(
                            crate::script_program::ScriptConstant::NullValue,
                        );
                        *script_expression = ScriptExpression::AssignByName {
                            name_value: Box::new(name_value),
                            assigned_value: Box::new(core::mem::replace(
                                &mut **assigned_value,
                                null_value,
                            )),
                            line_number: *line_number,
                        };
                    }
                }
                _ => {}
            }
        }
    }
}
