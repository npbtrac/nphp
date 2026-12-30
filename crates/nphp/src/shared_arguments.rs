//! Calls of functions with parameters by reference (`&$name`, epic 19,
//! story 3): each such argument becomes the variable itself
//! ([`ScriptExpression::ShareVariable`]), not its value.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

#[cfg(not(nphp_runtime))]
use crate::known_functions::KnownFunctions;
use crate::program_walk::{
    TreePart, visit_expression_parts, visit_statement_parts, visit_target_parts,
};
use crate::reference_blocks::SpreadSharing;
use crate::script_bytecode::find_changed_target;
use crate::script_error::{ErrorKind, ScriptError};
use crate::script_program::{
    ArgumentName, AskedParameter, AssignTarget, FoundArgument, FunctionBody, NamedCall,
    PlainFinder, ScriptConstant, ScriptExpression, ScriptFunction, ScriptProgram, ScriptStatement,
    SharedCall, SharedUse, SharingFunction, SpreadCall,
};
use crate::script_reader::is_php_function;
use crate::value_rules::{FindKind, gives_results};

/// What makes nphp refuse a script with `&` it can't run as PHP does yet.
struct ReferenceRefusal {
    refusal_text: &'static str,
    line_number: u32,
}

const REFUSED_SEARCH: &str =
    "a function of PHP's that calls one with a parameter by reference (\"&\")";
const REFUSED_SPREAD: &str =
    "\"...\" for a function of so many parameters, some by reference (\"&\")";
const REFUSED_COUNT: &str =
    "a function of so many parameters with \"&\" beside eval, or a file whose name is worked out";
const REFUSED_PART: &str = "an argument by reference that is an element of what a call gives";

/// Functions of PHP's that call one by its name.
pub const CALLING_NAMES: [&str; 4] = [
    "call_user_func",
    "call_user_func_array",
    "set_error_handler",
    "register_shutdown_function",
];

/// Gives a parameter `&$name` the variable of each call, not its value.
/// Refuses what isn't built yet (epic 19, story 3): a call that finds the
/// function while the script runs, and one that gives anything but a
/// variable.
pub fn share_call_arguments(
    script_program: &mut ScriptProgram,
    #[cfg(not(nphp_runtime))] known_functions: Option<&KnownFunctions>,
    plain_finder: PlainFinder<'_>,
) -> Result<(), ScriptError> {
    let mut called_items = list_sharing_calls(&script_program.function_items, plain_finder);
    called_items.asks_outside = script_program.finds_outside_functions();
    #[cfg(not(nphp_runtime))]
    {
        called_items.known_functions = known_functions;
    }
    if called_items.asks_outside {
        refuse_many_parameters(script_program)?;
    }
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
    let mut linking_scopes = Vec::new();
    for (file_index, script_file) in script_program.file_items.iter_mut().enumerate() {
        called_items.calling_scope = script_file.frame_function;
        called_items.links_name.set(false);
        share_list_arguments(&mut script_file.statement_list, &called_items)
            .map_err(|reference_refusal| create_failure(file_index, reference_refusal))?;
        if called_items.links_name.take() {
            linking_scopes.push(script_file.frame_function);
        }
    }
    for (function_index, script_function) in script_program.function_items.iter_mut().enumerate() {
        let Some(function_body) = &mut script_function.function_body else {
            continue;
        };
        called_items.calling_scope = Some(function_index);
        share_list_arguments(&mut function_body.statement_list, &called_items).map_err(
            |reference_refusal| create_failure(function_body.file_index, reference_refusal),
        )?;
        if called_items.links_name.take() {
            linking_scopes.push(Some(function_index));
        }
    }
    // The script itself has a pass for them, which knows the names.
    if script_program.is_arriving_code && !linking_scopes.is_empty() {
        script_program.shares_names = true;
        if script_program.uses_globals {
            script_program.links_globals = true;
            linking_scopes.push(None);
        }
        script_program.sharing_scopes.extend(
            linking_scopes
                .iter()
                .map(|linking_scope| linking_scope.map(|function_index| function_index as u32)),
        );
    }
    settle_call_results(script_program, &mut called_items);
    Ok(())
}

/// Other code can't be told what such a function takes by reference.
fn refuse_many_parameters(script_program: &ScriptProgram) -> Result<(), ScriptError> {
    for script_function in &script_program.function_items {
        if let Some(function_body) = &script_function.function_body
            && (function_body.has_references() || function_body.gives_reference)
            && function_body.parameter_items.len() > SpreadSharing::PLACE_COUNT
        {
            return Err(ScriptError::create_error(
                ErrorKind::NotSupported,
                REFUSED_COUNT,
                &script_program.file_items[function_body.file_index].file_name,
                function_body.parameter_items[0].line_number,
            ));
        }
    }
    Ok(())
}

/// What a function declares by reference, for the code of another program
/// that calls it: the bytes [`SpreadSharing`] reads. `None` when it takes
/// and gives values only.
pub fn describe_sharing(script_function: &ScriptFunction) -> Option<Box<[u8]>> {
    let function_body = script_function.function_body.as_ref()?;
    let gives_reference = function_body.gives_reference;
    if !function_body.has_references() && !gives_reference {
        return None;
    }
    let mut sharing_bytes = SharedParameters::list_body(function_body)
        .write_sharing(&script_function.function_name, SpreadSharing::ELEMENT_WAY)
        .expect("a function of more parameters is refused");
    SpreadSharing::mark_result(&mut sharing_bytes, gives_reference);
    Some(sharing_bytes.into())
}

/// The names of a function's parameters, and whether each is `&$name`.
#[derive(Debug, Clone, Default, PartialEq)]
struct SharedParameters {
    parameter_items: Vec<(String, bool)>,
    /// Whether it has `&...$rest`.
    is_rest_shared: bool,
}

impl SharedParameters {
    fn list_body(function_body: &FunctionBody) -> SharedParameters {
        SharedParameters {
            parameter_items: function_body
                .list_parameter_names()
                .zip(&function_body.parameter_items)
                .map(|(parameter_name, function_parameter)| {
                    (parameter_name.to_string(), function_parameter.is_reference)
                })
                .collect(),
            is_rest_shared: function_body.is_rest_reference,
        }
    }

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
        let mut parameter_items = self
            .parameter_items
            .iter()
            .map(|(parameter_name, is_shared)| (parameter_name.as_bytes(), *is_shared));
        write_sharing_bytes(
            function_name.as_bytes(),
            &mut parameter_items,
            (self.is_rest_shared, sharing_way),
        )
    }
}

/// The bytes [`SpreadSharing`] reads, of a function with these parameters;
/// `None` for one with too many for them.
pub fn write_sharing_bytes(
    function_name: &[u8],
    parameter_items: &mut dyn ExactSizeIterator<Item = (&[u8], bool)>,
    (is_rest_shared, sharing_way): (bool, u8),
) -> Option<Vec<u8>> {
    let parameter_count = parameter_items.len();
    if parameter_count > SpreadSharing::PLACE_COUNT {
        return None;
    }
    let mut shared_places = 0_u64;
    let mut sharing_bytes = vec![0; 8];
    sharing_bytes.push(sharing_way);
    sharing_bytes.extend_from_slice(function_name);
    for (parameter_index, (parameter_name, is_shared)) in parameter_items.enumerate() {
        shared_places |= u64::from(is_shared) << parameter_index;
        sharing_bytes.push(0);
        sharing_bytes.extend_from_slice(parameter_name);
    }
    if is_rest_shared {
        shared_places |= u64::MAX << parameter_count;
    }
    sharing_bytes[..8].copy_from_slice(&shared_places.to_le_bytes());
    Some(sharing_bytes)
}

/// Reads the value of each call that may give a reference
/// (`function &name()`), where nothing takes the reference itself.
fn settle_call_results(script_program: &mut ScriptProgram, sharing_calls: &mut SharingCalls<'_>) {
    let function_items = &script_program.function_items;
    let giving_names: Vec<&str> = function_items
        .iter()
        .filter(|script_function| {
            script_function
                .function_body
                .as_ref()
                .is_some_and(|function_body| function_body.gives_reference)
        })
        .map(|script_function| script_function.function_name.as_str())
        .collect();
    if giving_names.is_empty()
        && !(sharing_calls.asks_outside && sharing_calls.has_named_call.get())
    {
        return;
    }
    let giving_calls = GivingCalls {
        has_giving: !giving_names.is_empty(),
        giving_items: function_items
            .iter()
            .map(|script_function| {
                giving_names.iter().any(|giving_name| {
                    giving_name.eq_ignore_ascii_case(&script_function.function_name)
                })
            })
            .collect(),
        sharing_calls,
    };
    let function_lists = script_program
        .function_items
        .iter_mut()
        .enumerate()
        .filter_map(|(function_index, script_function)| {
            let function_body = script_function.function_body.as_mut()?;
            Some((Some(function_index), &mut function_body.statement_list))
        });
    let file_lists = script_program
        .file_items
        .iter_mut()
        .map(|script_file| (script_file.frame_function, &mut script_file.statement_list));
    for (calling_scope, statement_list) in file_lists.chain(function_lists) {
        giving_calls.sharing_calls.calling_scope = calling_scope;
        visit_statement_parts(statement_list, &mut |tree_part| {
            settle_part_result(tree_part, &giving_calls);
        });
    }
}

/// Which calls may give a reference.
struct GivingCalls<'calls, 'finder> {
    /// Whether each function of the program does, by its index.
    giving_items: Vec<bool>,
    has_giving: bool,
    sharing_calls: &'calls mut SharingCalls<'finder>,
}

fn settle_part_result(tree_part: TreePart<'_>, giving_calls: &GivingCalls<'_, '_>) {
    let mut visit_inner = |inner_part: TreePart<'_>| settle_part_result(inner_part, giving_calls);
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
        settle_held_call(held_call, giving_calls);
        return;
    }
    let giving_line = find_giving_call(script_expression, giving_calls);
    match giving_line {
        Some(_) => settle_held_call(script_expression, giving_calls),
        None => settle_inner_results(script_expression, giving_calls),
    }
    if let Some(line_number) = giving_line {
        *script_expression = ScriptExpression::SharedCall(Box::new(SharedCall {
            call_expression: take_expression(script_expression),
            shared_use: SharedUse::ReadValue,
            line_number,
        }));
    }
}

/// [`settle_part_result`] of the parts of a call that is taken as it is.
/// What a pipe gives is what its call gives.
fn settle_held_call(mut held_call: &mut ScriptExpression, giving_calls: &GivingCalls<'_, '_>) {
    while let ScriptExpression::PipeValue {
        left_value,
        piped_call,
    } = held_call
    {
        settle_part_result(TreePart::ValueExpression(left_value), giving_calls);
        held_call = piped_call;
    }
    settle_inner_results(held_call, giving_calls);
}

/// [`settle_part_result`] of the parts of an expression: those of the call
/// itself, for one with names or `...`.
fn settle_inner_results(
    script_expression: &mut ScriptExpression,
    giving_calls: &GivingCalls<'_, '_>,
) {
    let call_expression = match script_expression {
        ScriptExpression::NamedCall(named_call) => &mut named_call.call_expression,
        ScriptExpression::SpreadCall(spread_call) => &mut spread_call.call_expression,
        _ => script_expression,
    };
    visit_expression_parts(call_expression, &mut |inner_part| {
        settle_part_result(inner_part, giving_calls);
    });
}

/// The line of a call that may be one of a function that gives a reference.
fn find_giving_call(
    script_expression: &ScriptExpression,
    giving_calls: &GivingCalls<'_, '_>,
) -> Option<u32> {
    match script_expression {
        ScriptExpression::CallFunction {
            function_index,
            line_number,
            ..
        } => giving_calls.giving_items[*function_index].then_some(*line_number),
        // `call_user_func` gives values, but the step that makes its call is
        // the function's own.
        ScriptExpression::CallByName {
            name_value,
            line_number,
            ..
        } => (giving_calls.has_giving
            || is_calling_name(name_value) && giving_calls.sharing_calls.asks_outside
            || giving_calls.sharing_calls.may_call_outside(name_value))
        .then_some(*line_number),
        ScriptExpression::NamedCall(named_call) => {
            find_giving_call(&named_call.call_expression, giving_calls)
        }
        ScriptExpression::SpreadCall(spread_call) => {
            find_giving_call(&spread_call.call_expression, giving_calls)
        }
        ScriptExpression::PipeValue { piped_call, .. } => {
            find_giving_call(piped_call, giving_calls)
        }
        _ => None,
    }
}

/// What a call of each function gives variables to.
struct SharingCalls<'finder> {
    /// By the function's index: the first function of that name with a
    /// body, and the name of each of its parameters, with whether it is
    /// `&$name`; `None` when two functions of that name differ in those.
    parameter_items: Vec<Option<(usize, SharedParameters)>>,
    /// Those with one: the index, the name and the parameters of each.
    sharing_functions: Vec<(usize, String, SharedParameters)>,
    /// What a value that is called can be, when there is one of those.
    #[cfg(not(nphp_runtime))]
    known_functions: Option<&'finder KnownFunctions>,
    /// The function whose code is read now; none for the script's own.
    calling_scope: Option<usize>,
    /// Whether a call may find a function of other code: the script's, or
    /// code from `eval` or an include with a worked-out path.
    asks_outside: bool,
    /// The functions no other code can declare, for this program has them
    /// from its start.
    steady_names: Vec<String>,
    plain_finder: RefCell<PlainFinder<'finder>>,
    /// Whether the scope read last may give a variable a reference by its
    /// name.
    links_name: Cell<bool>,
    /// Whether a call by name was read: only one can give a reference of
    /// other code.
    has_named_call: Cell<bool>,
    /// The name each function is found by when no code of the program
    /// declares one of that name.
    outside_names: Vec<Option<String>>,
}

impl SharingCalls<'_> {
    /// Whether a call of the value may run the function.
    #[cfg(not(nphp_runtime))]
    fn may_call(&self, name_value: &ScriptExpression, function_index: usize) -> bool {
        self.known_functions.is_none_or(|known_functions| {
            known_functions.may_call(self.calling_scope, name_value, function_index)
        })
    }

    #[cfg(nphp_runtime)]
    fn may_call(&self, _name_value: &ScriptExpression, _function_index: usize) -> bool {
        true
    }

    /// Whether a call of the value may run a function of other code than
    /// the program's.
    fn may_call_outside(&self, name_value: &ScriptExpression) -> bool {
        if !self.asks_outside {
            return false;
        }
        if let Some(name_bytes) = find_written_name(name_value) {
            return self.is_outside_name(name_bytes);
        }
        #[cfg(not(nphp_runtime))]
        if let Some(known_functions) = self.known_functions {
            return known_functions.may_call_outside(
                self.calling_scope,
                name_value,
                &|name_bytes| self.is_outside_name(name_bytes),
            );
        }
        true
    }

    /// The element of a variable an argument is, or the variable found by
    /// its name.
    fn find_shared_element(&self, argument_value: &ScriptExpression) -> Option<AssignTarget> {
        let changed_target = find_changed_target(argument_value)?;
        let is_shared = match &changed_target {
            AssignTarget::TextOffset { base_target, .. } => matches!(
                **base_target,
                AssignTarget::VariableSlot(_) | AssignTarget::NamedVariable { .. }
            ),
            AssignTarget::NamedVariable { .. } => {
                self.links_name.set(true);
                true
            }
            _ => false,
        };
        is_shared.then_some(changed_target)
    }

    fn is_outside_name(&self, name_bytes: &[u8]) -> bool {
        let bare_name = name_bytes.strip_prefix(b"\\").unwrap_or(name_bytes);
        let is_steady = self
            .steady_names
            .iter()
            .any(|steady_name| is_same_name(bare_name, steady_name));
        !is_steady
            && !core::str::from_utf8(bare_name).is_ok_and(|function_name| {
                is_php_function(function_name) || (self.plain_finder.borrow_mut())(function_name)
            })
    }

    /// Makes a call of a function only other code can declare one that
    /// finds it by its name.
    fn find_outside_call(&self, script_expression: &mut ScriptExpression) {
        let call_expression = match script_expression {
            ScriptExpression::NamedCall(named_call) => &mut named_call.call_expression,
            _ => script_expression,
        };
        let ScriptExpression::CallFunction {
            function_index,
            written_name,
            argument_items,
            argument_lines,
            line_number,
        } = call_expression
        else {
            return;
        };
        if !self.asks_outside {
            return;
        }
        let Some(Some(outside_name)) = self.outside_names.get(*function_index) else {
            return;
        };
        let called_name = written_name.as_deref().unwrap_or(outside_name);
        *call_expression = ScriptExpression::CallByName {
            name_value: Box::new(ScriptExpression::ConstantValue(ScriptConstant::TextBytes(
                called_name.as_bytes().to_vec(),
            ))),
            argument_items: core::mem::take(argument_items),
            argument_lines: core::mem::take(argument_lines),
            find_kind: FindKind::VariableCall,
            is_named: false,
            line_number: *line_number,
        };
    }
}

fn list_sharing_calls<'finder>(
    function_items: &[ScriptFunction],
    plain_finder: PlainFinder<'finder>,
) -> SharingCalls<'finder> {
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
                    || SharedParameters::list_body(first_body)
                        == SharedParameters::list_body(other_body)
            });
            is_same.then(|| (first_index, SharedParameters::list_body(first_body)))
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
                    SharedParameters::list_body(function_body),
                )
            })
        })
        .collect();
    SharingCalls {
        parameter_items,
        sharing_functions,
        #[cfg(not(nphp_runtime))]
        known_functions: None,
        calling_scope: None,
        asks_outside: false,
        plain_finder: RefCell::new(plain_finder),
        links_name: Cell::new(false),
        has_named_call: Cell::new(false),
        steady_names: function_items
            .iter()
            .filter(|script_function| {
                script_function.function_body.is_some() && script_function.is_on_from_start()
            })
            .map(|script_function| script_function.function_name.clone())
            .collect(),
        outside_names: function_items
            .iter()
            .map(|called_function| {
                let has_body = function_items.iter().any(|script_function| {
                    script_function.function_body.is_some()
                        && script_function
                            .function_name
                            .eq_ignore_ascii_case(&called_function.function_name)
                });
                (!has_body && !is_php_function(&called_function.function_name))
                    .then(|| called_function.find_first_name().to_string())
            })
            .collect(),
    }
}

/// [`share_arguments`] in one list of statements.
fn share_list_arguments(
    statement_list: &mut [ScriptStatement],
    sharing_calls: &SharingCalls<'_>,
) -> Result<(), ReferenceRefusal> {
    let mut first_refusal = None;
    visit_statement_parts(statement_list, &mut |tree_part| {
        share_part_arguments(tree_part, sharing_calls, &mut first_refusal);
    });
    match first_refusal {
        Some(first_refusal) => Err(first_refusal),
        None => Ok(()),
    }
}

fn share_part_arguments(
    tree_part: TreePart<'_>,
    sharing_calls: &SharingCalls<'_>,
    first_refusal: &mut Option<ReferenceRefusal>,
) {
    let mut visit_inner = |inner_part: TreePart<'_>| {
        share_part_arguments(inner_part, sharing_calls, first_refusal);
    };
    let script_expression = match tree_part {
        TreePart::WrittenTarget(assign_target) => {
            visit_target_parts(assign_target, &mut visit_inner);
            return;
        }
        TreePart::ValueExpression(script_expression) => script_expression,
    };
    sharing_calls.find_outside_call(script_expression);
    if matches!(
        script_expression,
        ScriptExpression::CallByName { .. }
            | ScriptExpression::NamedCall(_)
            | ScriptExpression::SpreadCall(_)
            | ScriptExpression::PipeValue { .. }
    ) {
        sharing_calls.has_named_call.set(true);
    }
    match script_expression {
        // The call in it is part of it: its values have places by name.
        ScriptExpression::NamedCall(named_call) => {
            visit_expression_parts(&mut named_call.call_expression, &mut visit_inner);
        }
        _ => visit_expression_parts(script_expression, &mut visit_inner),
    }
    match script_expression {
        ScriptExpression::NamedCall(named_call) => {
            let NamedCall {
                call_expression,
                name_items,
            } = &mut **named_call;
            share_found_values(call_expression, name_items, sharing_calls, first_refusal);
            share_values(call_expression, name_items, sharing_calls, first_refusal);
        }
        ScriptExpression::CallByName { .. } => {
            share_found_values(script_expression, &[], sharing_calls, first_refusal);
        }
        ScriptExpression::CallFunction { .. } => {
            share_values(script_expression, &[], sharing_calls, first_refusal);
        }
        _ => {}
    }
}

/// Gives the parameters `&$name` of a call their variables. `name_items`:
/// the names of its last values.
fn share_values(
    call_expression: &mut ScriptExpression,
    name_items: &[ArgumentName],
    sharing_calls: &SharingCalls<'_>,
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
        if let Some(element_target) = sharing_calls.find_shared_element(argument_value) {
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
        let call_line = *line_number;
        let function_name = find_function_name(sharing_calls, *body_index);
        let sharing_items = parameter_items
            .write_sharing(function_name, SpreadSharing::ELEMENT_WAY)
            .map(|sharing_bytes| vec![(*body_index, sharing_bytes)]);
        wrap_spread_call(
            call_expression,
            sharing_items,
            (false, None),
            (call_line, first_refusal),
        );
    }
}

fn find_function_name<'calls>(
    sharing_calls: &'calls SharingCalls<'_>,
    function_index: usize,
) -> &'calls str {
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
    (is_found, asked_way): (bool, Option<u8>),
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
        asked_way,
    }));
}

/// Gives the variables of a call that finds its function while the script
/// runs, when it is one with parameters `&$name`.
fn share_found_values(
    call_expression: &mut ScriptExpression,
    name_items: &[ArgumentName],
    sharing_calls: &SharingCalls<'_>,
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
    // One of nphp's own functions by its number, which takes no reference.
    if matches!(
        **name_value,
        ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(own_number))
            if gives_results(own_number)
    ) {
        return;
    }
    if is_calling_name(name_value) {
        // The function it calls gets values, with a warning for each.
        let calls_other = match argument_items.first() {
            Some(ScriptExpression::ConstantValue(ScriptConstant::NullValue)) => true,
            Some(ScriptExpression::CreateClosure(closure_creation)) => !sharing_calls
                .sharing_functions
                .iter()
                .any(|&(function_index, ..)| function_index == closure_creation.function_index),
            Some(callback_value) => find_written_name(callback_value).is_some_and(|name_bytes| {
                !sharing_calls
                    .sharing_functions
                    .iter()
                    .map(|(_, function_name, _)| function_name.as_str())
                    .chain(CALLING_NAMES)
                    .any(|function_name| is_same_name(name_bytes, function_name))
            }),
            None => true,
        };
        // `call_user_func(callback: 'name')` may give it anywhere. One of
        // other code is refused when the call finds it.
        let is_named = argument_items.len() == name_items.len() && !name_items.is_empty();
        if !sharing_calls.sharing_functions.is_empty() && (!calls_other || is_named) {
            refuse_call(REFUSED_SEARCH);
        }
        return;
    }
    let called_name = find_written_name(name_value);
    let asks_callee = sharing_calls.may_call_outside(name_value);
    let found_functions: Vec<_> = sharing_calls
        .sharing_functions
        .iter()
        .filter(|(function_index, function_name, _)| match called_name {
            Some(name_bytes) => is_same_name(name_bytes, function_name),
            None => sharing_calls.may_call(name_value, *function_index),
        })
        .collect();
    if found_functions.is_empty() && !asks_callee {
        return;
    }
    let has_spread = argument_items
        .iter()
        .any(|argument_value| matches!(argument_value, ScriptExpression::SpreadValue { .. }));
    if has_spread || *find_kind == FindKind::ArrayCall {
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
                (&found_functions, asks_callee),
                (sharing_calls, first_refusal),
            );
        }
        wrap_spread_call(
            call_expression,
            sharing_items,
            (true, asks_callee.then_some(sharing_way)),
            (call_line, first_refusal),
        );
        return;
    }
    share_found_arguments(
        call_expression,
        name_items,
        (&found_functions, asks_callee),
        (sharing_calls, first_refusal),
    );
}

/// [`share_found_values`] of the values that are no `...<value>`.
fn share_found_arguments(
    call_expression: &mut ScriptExpression,
    name_items: &[ArgumentName],
    (found_functions, asks_callee): (&[&(usize, String, SharedParameters)], bool),
    (sharing_calls, first_refusal): (&SharingCalls<'_>, &mut Option<ReferenceRefusal>),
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
        let asked_parameter = asks_callee.then(|| match argument_index.checked_sub(first_named) {
            None => AskedParameter::PlaceNumber(argument_index as u32),
            Some(name_index) => {
                AskedParameter::ParameterName(name_items[name_index].argument_name.clone())
            }
        });
        if sharing_items.is_empty() && asked_parameter.is_none() {
            continue;
        }
        let is_user_call = *find_kind == FindKind::UserCall;
        if !is_user_call && let ScriptExpression::ShareElement { is_argument, .. } = argument_value
        {
            if !sharing_items.is_empty() {
                refuse_call(REFUSED_PART);
                return;
            }
            // Whether it is one the function changes is known then.
            *is_argument = false;
        }
        let is_unbuilt = !is_user_call
            && is_variable_part(argument_value)
            && sharing_calls.find_shared_element(argument_value).is_none();
        let held_value = take_expression(argument_value);
        *argument_value = ScriptExpression::ShareFound(Box::new(FoundArgument {
            argument_value: held_value,
            sharing_items,
            asked_parameter,
            is_user_call,
            is_unbuilt,
            line_number: find_argument_line(argument_index),
        }));
    }
}

/// Whether it is one of [`CALLING_NAMES`], written in the script.
fn is_calling_name(name_value: &ScriptExpression) -> bool {
    find_written_name(name_value).is_some_and(|name_bytes| {
        CALLING_NAMES
            .iter()
            .any(|calling_name| name_bytes.eq_ignore_ascii_case(calling_name.as_bytes()))
    })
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

/// Whether it is a variable nphp can't give to a parameter `&$name` yet: an
/// element of what a call gives.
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
