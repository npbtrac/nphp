//! Which functions a value that is called surely is one of (epic 19, story
//! 5). A call that finds its function while the script runs may find one
//! with a parameter `&$name`, and the variables it gives would all need a
//! reference for that. Most often it can't: `$add = function ($size) { ... };`
//! is the only thing the script gives `$add`. What is said here holds
//! always, unlike what [`crate::closure_sources`] finds.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use crate::plain_loops::{give_inner_lists, take_inner_lists};
use crate::program_walk::{
    TreePart, visit_expression_parts, visit_statement_parts, visit_target_parts,
};
use crate::scope_names::ScopeNames;
use crate::script_program::{
    AssignTarget, ScriptConstant, ScriptExpression, ScriptProgram, ScriptStatement,
};
use crate::shared_arguments::CALLING_NAMES;
use crate::value_rules::ScopeUse;

/// How often the program is read at most. When there is more to find then,
/// nothing is known.
const MAX_READ_ROUNDS: usize = 10;

/// How many levels of an expression are looked at.
const MAX_VALUE_DEPTH: usize = 16;

/// How many strings a value is known to be one of.
const MAX_TEXT_ITEMS: usize = 32;

/// Something that holds values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum KnownHolder {
    /// A variable, by its slot, with the function it is in: `None` for one
    /// of the script's own.
    ScopeVariable(Option<usize>, usize),
    /// Any variable of a scope: what is written by a name that is worked
    /// out (`$$name = <value>`).
    AnyVariable(Option<usize>),
    /// What a function gives.
    ReturnedValue(usize),
}

/// Every function a call of a value, or of an element of it, can run.
#[derive(Debug, Clone, Default, PartialEq)]
struct CalledFunctions {
    function_items: BTreeSet<usize>,
    /// The strings it may be.
    text_items: BTreeSet<Vec<u8>>,
    /// Whether it may be a string that isn't there: there are too many.
    has_other_text: bool,
    /// Whether it may be any function.
    is_any: bool,
}

impl CalledFunctions {
    const ANY_FUNCTION: CalledFunctions = CalledFunctions {
        function_items: BTreeSet::new(),
        text_items: BTreeSet::new(),
        has_other_text: true,
        is_any: true,
    };

    /// Gives whether it adds something.
    fn add_items(&mut self, other_functions: &CalledFunctions) -> bool {
        if self.is_any {
            return false;
        }
        if other_functions.is_any {
            *self = CalledFunctions::ANY_FUNCTION;
            return true;
        }
        let list_state = |called_functions: &CalledFunctions| {
            (
                called_functions.function_items.len(),
                called_functions.text_items.len(),
                called_functions.has_other_text,
            )
        };
        let known_state = list_state(self);
        self.function_items.extend(&other_functions.function_items);
        self.has_other_text |= other_functions.has_other_text;
        if !self.has_other_text {
            self.text_items
                .extend(other_functions.text_items.iter().cloned());
            self.has_other_text = self.text_items.len() > MAX_TEXT_ITEMS;
        }
        if self.has_other_text {
            self.text_items.clear();
        }
        list_state(self) != known_state
    }
}

/// What each variable and each function's result can be.
#[derive(Debug, Default)]
pub struct KnownFunctions {
    /// What isn't here is given nothing.
    holder_items: BTreeMap<KnownHolder, CalledFunctions>,
    /// The functions of each name, in small letters: there is more than one
    /// where declarations are in branches.
    function_names: BTreeMap<Vec<u8>, Vec<usize>>,
    /// The name of each function, in small letters; none for one without a
    /// body, whose result nothing is known of.
    body_names: Vec<Option<Vec<u8>>>,
    /// Which parameters of each function are `&$name`: the last answer
    /// stands for every value past its parameters.
    shared_places: Vec<Vec<bool>>,
    /// Whether what the calls give the parameters is followed, for the
    /// names in them ([`Self::find_named_slots`]); they may have any value
    /// otherwise.
    follows_parameters: bool,
    /// The default value of each parameter that is followed, by function.
    default_functions: Vec<Vec<CalledFunctions>>,
    /// The names of the variables of each scope.
    scope_names: BTreeMap<Option<usize>, Rc<ScopeNames>>,
    has_changed: bool,
    /// Whether code that isn't here may run beside the program's: it may
    /// call any function with any value, change any variable of a scope it
    /// runs in and the script's own, and have functions of its own.
    has_other_code: bool,
    /// Whether nothing is known.
    is_unknown: bool,
}

impl KnownFunctions {
    /// Reads the program.
    pub fn read_program(script_program: &mut ScriptProgram) -> KnownFunctions {
        let has_other_code = script_program.finds_outside_functions();
        let mut known_functions = KnownFunctions {
            follows_parameters: script_program.shares_names && !has_other_code,
            has_other_code,
            ..KnownFunctions::default()
        };
        if has_other_code {
            known_functions.open_scope(None);
        }
        known_functions
            .scope_names
            .insert(None, Rc::clone(&script_program.variable_names));
        // What `global` and `$GLOBALS['name']` name.
        for &global_slot in &script_program.global_slot_items {
            known_functions.open_variable(None, global_slot as usize);
        }
        for (function_index, script_function) in script_program.function_items.iter().enumerate() {
            let lower_name = script_function
                .function_name
                .to_ascii_lowercase()
                .into_bytes();
            if !script_function.is_unnamed {
                known_functions
                    .function_names
                    .entry(lower_name.clone())
                    .or_default()
                    .push(function_index);
            }
            let function_body = script_function.function_body.as_ref();
            known_functions
                .shared_places
                .push(function_body.map_or(Vec::new(), |function_body| {
                    let parameter_items = function_body.parameter_items.iter();
                    parameter_items
                        .map(|function_parameter| function_parameter.is_reference)
                        .chain([function_body.is_rest_reference])
                        .collect()
                }));
            known_functions
                .body_names
                .push(function_body.map(|_| lower_name));
            let Some(function_body) = function_body else {
                continue;
            };
            known_functions.scope_names.insert(
                Some(function_index),
                Rc::clone(&function_body.variable_names),
            );
            let captured_slots = function_body
                .captured_items
                .iter()
                .map(|captured_variable| captured_variable.variable_slot);
            let given_count = function_body.parameter_items.len()
                + usize::from(function_body.rest_line.is_some());
            // Any closure may be called from anywhere.
            let follows_values = known_functions.follows_parameters && !script_function.is_unnamed;
            for given_slot in (0..given_count).chain(captured_slots) {
                let is_followed = follows_values
                    && function_body
                        .parameter_items
                        .get(given_slot)
                        .is_some_and(|function_parameter| !function_parameter.is_reference);
                if !is_followed {
                    known_functions.open_variable(Some(function_index), given_slot);
                }
            }
        }
        // Once every function has its name.
        for script_function in &script_program.function_items {
            let function_body = script_function.function_body.as_ref();
            let parameter_items =
                function_body.map_or(&[][..], |function_body| &function_body.parameter_items);
            let default_items = parameter_items
                .iter()
                .map(
                    |function_parameter| match &function_parameter.default_value {
                        Some(default_value) => {
                            known_functions.find_functions(None, default_value, MAX_VALUE_DEPTH)
                        }
                        None => CalledFunctions::default(),
                    },
                )
                .collect();
            known_functions.default_functions.push(default_items);
        }
        for _ in 0..MAX_READ_ROUNDS {
            known_functions.has_changed = false;
            for script_file in &mut script_program.file_items {
                known_functions
                    .read_statements(script_file.frame_function, &mut script_file.statement_list);
            }
            for (function_index, script_function) in
                script_program.function_items.iter_mut().enumerate()
            {
                if let Some(function_body) = &mut script_function.function_body {
                    known_functions
                        .read_statements(Some(function_index), &mut function_body.statement_list);
                }
            }
            if !known_functions.has_changed {
                return known_functions;
            }
        }
        known_functions.is_unknown = true;
        known_functions
    }

    /// Whether a call of this value in this scope can run the function.
    pub fn may_call(
        &self,
        scope_function: Option<usize>,
        name_value: &ScriptExpression,
        function_index: usize,
    ) -> bool {
        if self.is_unknown {
            return true;
        }
        let called_functions = self.find_functions(scope_function, name_value, MAX_VALUE_DEPTH);
        called_functions.is_any || called_functions.function_items.contains(&function_index)
    }

    /// Whether a call of this value in this scope can run a function the
    /// program doesn't have: one of code that arrives while it runs.
    /// `is_outside_name`: whether such code may declare one of the name.
    pub fn may_call_outside(
        &self,
        scope_function: Option<usize>,
        name_value: &ScriptExpression,
        is_outside_name: &dyn Fn(&[u8]) -> bool,
    ) -> bool {
        if self.is_unknown {
            return true;
        }
        let called_functions = self.find_functions(scope_function, name_value, MAX_VALUE_DEPTH);
        called_functions.is_any
            || called_functions.has_other_text
            || called_functions
                .text_items
                .iter()
                .any(|name_bytes| is_outside_name(name_bytes))
    }

    /// The script's own variables, or those of the scope
    /// (`is_script_variable`), that a name worked out in the scope may be:
    /// `None` when that may be any.
    pub fn find_named_slots(
        &self,
        scope_function: Option<usize>,
        name_value: &ScriptExpression,
        is_script_variable: bool,
    ) -> Option<Vec<usize>> {
        if self.is_unknown {
            return None;
        }
        let name_functions = self.find_functions(scope_function, name_value, MAX_VALUE_DEPTH);
        self.list_named_slots(
            scope_function.filter(|_| !is_script_variable),
            &name_functions,
        )
    }

    /// The parts of the statements; what `return` gives, what `foreach`
    /// walks, and the variables `global` and `static` link.
    fn read_statements(
        &mut self,
        scope_function: Option<usize>,
        statement_list: &mut [ScriptStatement],
    ) {
        for script_statement in statement_list {
            // The elements of what is walked are its variable's values.
            let mut walked_target = None;
            match script_statement {
                ScriptStatement::ReturnValue {
                    return_value: Some(return_value),
                    ..
                } => {
                    if let Some(function_index) = scope_function {
                        let given_functions =
                            self.find_functions(scope_function, return_value, MAX_VALUE_DEPTH);
                        self.add_functions(
                            KnownHolder::ReturnedValue(function_index),
                            &given_functions,
                        );
                    }
                }
                ScriptStatement::LinkVariable(linked_variable) => {
                    self.open_variable(scope_function, linked_variable.variable_slot);
                }
                ScriptStatement::WalkArray {
                    walked_value,
                    value_target,
                    ..
                } => {
                    if let AssignTarget::VariableSlot(variable_slot) = value_target {
                        let given_functions =
                            self.find_functions(scope_function, walked_value, MAX_VALUE_DEPTH);
                        self.add_functions(
                            KnownHolder::ScopeVariable(scope_function, *variable_slot),
                            &given_functions,
                        );
                        let no_target = AssignTarget::ElementList {
                            pattern_items: Vec::new(),
                        };
                        walked_target = Some(core::mem::replace(value_target, no_target));
                    }
                }
                _ => {}
            }
            let mut inner_lists = take_inner_lists(script_statement);
            visit_statement_parts(core::slice::from_mut(script_statement), &mut |tree_part| {
                self.read_part(scope_function, tree_part);
            });
            if let ScriptStatement::WalkArray { value_target, .. } = script_statement
                && let Some(walked_target) = walked_target
            {
                *value_target = walked_target;
            }
            for inner_list in &mut inner_lists {
                self.read_statements(scope_function, inner_list);
            }
            give_inner_lists(script_statement, inner_lists);
        }
    }

    fn read_part(&mut self, scope_function: Option<usize>, tree_part: TreePart<'_>) {
        match tree_part {
            TreePart::ValueExpression(script_expression) => {
                match script_expression {
                    ScriptExpression::AssignVariable {
                        variable_slot,
                        assigned_value,
                        ..
                    } => {
                        let given_functions =
                            self.find_functions(scope_function, assigned_value, MAX_VALUE_DEPTH);
                        self.add_functions(
                            KnownHolder::ScopeVariable(scope_function, *variable_slot),
                            &given_functions,
                        );
                    }
                    ScriptExpression::ShareVariable { variable_slot }
                    | ScriptExpression::WalkVariable { variable_slot }
                    | ScriptExpression::SharedName { variable_slot, .. } => {
                        self.open_variable(scope_function, *variable_slot);
                    }
                    ScriptExpression::AssignByName {
                        name_value,
                        assigned_value,
                        ..
                    } => {
                        let given_functions =
                            self.find_functions(scope_function, assigned_value, MAX_VALUE_DEPTH);
                        self.add_named(scope_function, name_value, &given_functions);
                    }
                    // `global $$name;`: both variables of the name.
                    ScriptExpression::LinkNames { name_value, .. } => {
                        let name_functions =
                            self.find_functions(scope_function, name_value, MAX_VALUE_DEPTH);
                        for named_scope in [scope_function, None] {
                            match self.list_named_slots(named_scope, &name_functions) {
                                Some(named_slots) => {
                                    for named_slot in named_slots {
                                        self.open_variable(named_scope, named_slot);
                                    }
                                }
                                None => self.open_scope(named_scope),
                            }
                        }
                    }
                    ScriptExpression::FunctionValue { name_value, .. } => {
                        let called_functions =
                            self.find_functions(scope_function, name_value, MAX_VALUE_DEPTH);
                        self.open_parameters(&called_functions);
                    }
                    ScriptExpression::UseScope {
                        scope_use: ScopeUse::ExtractArray,
                        ..
                    }
                    | ScriptExpression::EvalCode { .. }
                    | ScriptExpression::IncludePath { .. } => self.open_scope(scope_function),
                    // Its call was read before (`shared_arguments.rs`).
                    ScriptExpression::ShareFound(found_argument) => {
                        self.open_shared(scope_function, &found_argument.argument_value);
                    }
                    ScriptExpression::CallFunction { .. } | ScriptExpression::CallByName { .. } => {
                        self.read_call(scope_function, script_expression, true);
                    }
                    // What such a call gives isn't followed.
                    ScriptExpression::SpreadCall(_) => {
                        self.open_parameters(&CalledFunctions::ANY_FUNCTION);
                    }
                    ScriptExpression::NamedCall(named_call) => {
                        self.read_call(scope_function, &named_call.call_expression, false);
                    }
                    _ => {}
                }
                visit_expression_parts(script_expression, &mut |inner_part| {
                    self.read_part(scope_function, inner_part);
                });
            }
            // Any other way to write it than `$name = <value>`.
            TreePart::WrittenTarget(assign_target) => {
                match assign_target {
                    AssignTarget::VariableSlot(variable_slot) => {
                        self.open_variable(scope_function, *variable_slot);
                    }
                    AssignTarget::NamedVariable { name_value, .. } => {
                        self.add_named(scope_function, name_value, &CalledFunctions::ANY_FUNCTION);
                    }
                    _ => {}
                }
                visit_target_parts(assign_target, &mut |inner_part| {
                    self.read_part(scope_function, inner_part);
                });
            }
        }
    }

    /// What a call does with its values: a parameter gets each, and what is
    /// given to a parameter `&$name` may have any value after it.
    /// `has_places`: each value is for the parameter at its place.
    fn read_call(
        &mut self,
        scope_function: Option<usize>,
        call_expression: &ScriptExpression,
        has_places: bool,
    ) {
        let argument_items = match call_expression {
            ScriptExpression::CallFunction { argument_items, .. }
            | ScriptExpression::CallByName { argument_items, .. } => argument_items,
            _ => return,
        };
        let has_places = has_places
            && !argument_items.iter().any(|argument_value| {
                matches!(argument_value, ScriptExpression::SpreadValue { .. })
            });
        let called_functions = match call_expression {
            ScriptExpression::CallFunction { function_index, .. } => {
                let Some(Some(body_name)) = self.body_names.get(*function_index) else {
                    self.open_given(scope_function, argument_items);
                    return;
                };
                let called_functions = self.find_named(body_name);
                if has_places {
                    self.give_parameters(scope_function, &called_functions, argument_items);
                } else {
                    self.open_parameters(&called_functions);
                }
                called_functions
            }
            ScriptExpression::CallByName { name_value, .. } => {
                let called_functions =
                    self.find_functions(scope_function, name_value, MAX_VALUE_DEPTH);
                self.open_parameters(&called_functions);
                if self.may_call_outside(scope_function, name_value, &|_| true) {
                    self.open_given(scope_function, argument_items);
                }
                // A function of PHP's that calls the one it gets.
                if called_functions.text_items.iter().any(|name_bytes| {
                    CALLING_NAMES.iter().any(|calling_name| {
                        crate::value_rules::is_same_name(name_bytes, calling_name.as_bytes())
                    })
                }) {
                    for argument_value in argument_items {
                        let given_functions =
                            self.find_functions(scope_function, argument_value, MAX_VALUE_DEPTH);
                        self.open_parameters(&given_functions);
                    }
                }
                called_functions
            }
            _ => return,
        };
        let takes_reference = |shared_places: &Vec<bool>, argument_index: usize| {
            let shared_place = shared_places.get(argument_index);
            !has_places && shared_places.contains(&true)
                || shared_place.or(shared_places.last()) == Some(&true)
        };
        for (argument_index, argument_value) in argument_items.iter().enumerate() {
            let is_shared = if called_functions.is_any {
                self.shared_places
                    .iter()
                    .any(|shared_places| takes_reference(shared_places, argument_index))
            } else {
                called_functions.function_items.iter().any(|&called_index| {
                    takes_reference(&self.shared_places[called_index], argument_index)
                })
            };
            if is_shared {
                self.open_shared(scope_function, argument_value);
            }
        }
    }

    /// The variables a function of other code gets, which may take any by
    /// reference.
    fn open_given(&mut self, scope_function: Option<usize>, argument_items: &[ScriptExpression]) {
        if !self.has_other_code {
            return;
        }
        for argument_value in argument_items {
            let given_value = match argument_value {
                ScriptExpression::SpreadValue { spread_value, .. } => spread_value,
                _ => argument_value,
            };
            self.open_shared(scope_function, given_value);
        }
    }

    /// The variable a value is, or is an element of, may have any value.
    fn open_shared(&mut self, scope_function: Option<usize>, mut shared_value: &ScriptExpression) {
        while let ScriptExpression::ReadOffset {
            container_value, ..
        } = shared_value
        {
            shared_value = container_value;
        }
        match shared_value {
            ScriptExpression::VariableRead { variable_slot, .. } => {
                self.open_variable(scope_function, *variable_slot);
            }
            ScriptExpression::VariableByName { name_value, .. } => {
                self.add_named(scope_function, name_value, &CalledFunctions::ANY_FUNCTION);
            }
            _ => {}
        }
    }

    /// The values of a direct call, for the parameters at their places; a
    /// parameter with none has its default one.
    fn give_parameters(
        &mut self,
        scope_function: Option<usize>,
        called_functions: &CalledFunctions,
        argument_items: &[ScriptExpression],
    ) {
        if !self.follows_parameters {
            return;
        }
        for &called_index in &called_functions.function_items {
            for parameter_index in 0..self.default_functions[called_index].len() {
                let given_functions = match argument_items.get(parameter_index) {
                    Some(argument_value) => {
                        self.find_functions(scope_function, argument_value, MAX_VALUE_DEPTH)
                    }
                    None => self.default_functions[called_index][parameter_index].clone(),
                };
                self.add_functions(
                    KnownHolder::ScopeVariable(Some(called_index), parameter_index),
                    &given_functions,
                );
            }
        }
    }

    /// The functions may be called with any values.
    fn open_parameters(&mut self, called_functions: &CalledFunctions) {
        if !self.follows_parameters {
            return;
        }
        let opened_items: Vec<usize> = if called_functions.is_any {
            (0..self.default_functions.len()).collect()
        } else {
            called_functions.function_items.iter().copied().collect()
        };
        for called_index in opened_items {
            for parameter_index in 0..self.default_functions[called_index].len() {
                self.open_variable(Some(called_index), parameter_index);
            }
        }
    }

    /// What a variable found by its name may have: every variable the name
    /// may be, or any of the scope.
    fn add_named(
        &mut self,
        scope_function: Option<usize>,
        name_value: &ScriptExpression,
        given_functions: &CalledFunctions,
    ) {
        let (named_scope, inner_name) = match name_value {
            // It may have any value from the start.
            ScriptExpression::GlobalName {
                global_index: Some(_),
                ..
            } => return,
            ScriptExpression::GlobalName { name_value, .. } => (None, &**name_value),
            _ => (scope_function, name_value),
        };
        let name_functions = self.find_functions(scope_function, inner_name, MAX_VALUE_DEPTH);
        match self.list_named_slots(named_scope, &name_functions) {
            Some(named_slots) => {
                for named_slot in named_slots {
                    self.add_functions(
                        KnownHolder::ScopeVariable(named_scope, named_slot),
                        given_functions,
                    );
                }
            }
            None => self.add_functions(KnownHolder::AnyVariable(named_scope), given_functions),
        }
    }

    /// The variables of a scope whose names a value may be, as text;
    /// `None` when that may be any.
    fn list_named_slots(
        &self,
        named_scope: Option<usize>,
        name_functions: &CalledFunctions,
    ) -> Option<Vec<usize>> {
        if name_functions.is_any || name_functions.has_other_text {
            return None;
        }
        let Some(scope_names) = self.scope_names.get(&named_scope) else {
            return Some(Vec::new());
        };
        Some(
            scope_names
                .list_names()
                .enumerate()
                .filter(|(_, variable_name)| {
                    is_number_text(variable_name)
                        || name_functions.text_items.contains(variable_name.as_bytes())
                })
                .map(|(variable_slot, _)| variable_slot)
                .collect(),
        )
    }

    /// The variable may have any value.
    fn open_variable(&mut self, scope_function: Option<usize>, variable_slot: usize) {
        self.add_functions(
            KnownHolder::ScopeVariable(scope_function, variable_slot),
            &CalledFunctions::ANY_FUNCTION,
        );
    }

    /// Any variable of the scope may have any value.
    fn open_scope(&mut self, scope_function: Option<usize>) {
        self.add_functions(
            KnownHolder::AnyVariable(scope_function),
            &CalledFunctions::ANY_FUNCTION,
        );
    }

    fn add_functions(&mut self, known_holder: KnownHolder, given_functions: &CalledFunctions) {
        self.has_changed |= self
            .holder_items
            .entry(known_holder)
            .or_default()
            .add_items(given_functions);
    }

    /// The functions of this name: none when the program has none.
    fn find_named(&self, name_bytes: &[u8]) -> CalledFunctions {
        let lower_name = name_bytes
            .strip_prefix(b"\\")
            .unwrap_or(name_bytes)
            .to_ascii_lowercase();
        CalledFunctions {
            function_items: self
                .function_names
                .get(&lower_name)
                .into_iter()
                .flatten()
                .copied()
                .collect(),
            ..CalledFunctions::default()
        }
    }

    /// The functions of this name, and the name.
    fn find_text(&self, name_bytes: &[u8]) -> CalledFunctions {
        CalledFunctions {
            text_items: BTreeSet::from([name_bytes.to_vec()]),
            ..self.find_named(name_bytes)
        }
    }

    fn find_held(&self, known_holder: KnownHolder) -> CalledFunctions {
        self.holder_items
            .get(&known_holder)
            .cloned()
            .unwrap_or_default()
    }

    /// The functions a call of the value can run, `depth_left` levels of
    /// values deep at most.
    fn find_functions(
        &self,
        scope_function: Option<usize>,
        script_expression: &ScriptExpression,
        depth_left: usize,
    ) -> CalledFunctions {
        let Some(depth_left) = depth_left.checked_sub(1) else {
            return CalledFunctions::ANY_FUNCTION;
        };
        let find_all = |inner_items: &mut dyn Iterator<Item = &ScriptExpression>| {
            let mut found_functions = CalledFunctions::default();
            for inner_value in inner_items {
                found_functions.add_items(&self.find_functions(
                    scope_function,
                    inner_value,
                    depth_left,
                ));
            }
            found_functions
        };
        match script_expression {
            ScriptExpression::CreateClosure(closure_creation) => CalledFunctions {
                function_items: BTreeSet::from([closure_creation.function_index]),
                ..CalledFunctions::default()
            },
            ScriptExpression::FunctionValue { name_value, .. } => {
                let named_functions = self.find_functions(scope_function, name_value, depth_left);
                // Other code may have the function.
                if self.has_other_code && named_functions.function_items.is_empty() {
                    return CalledFunctions::ANY_FUNCTION;
                }
                CalledFunctions {
                    text_items: BTreeSet::new(),
                    has_other_text: false,
                    ..named_functions
                }
            }
            ScriptExpression::ConstantValue(script_constant) => match script_constant {
                ScriptConstant::TextBytes(name_bytes) => self.find_text(name_bytes),
                ScriptConstant::ArrayItems(_) => CalledFunctions::ANY_FUNCTION,
                ScriptConstant::NullValue
                | ScriptConstant::BooleanValue(_)
                | ScriptConstant::IntegerNumber(_)
                | ScriptConstant::FloatNumber(_) => CalledFunctions::default(),
            },
            ScriptExpression::VariableRead { variable_slot, .. } => {
                let mut found_functions =
                    self.find_held(KnownHolder::ScopeVariable(scope_function, *variable_slot));
                found_functions
                    .add_items(&self.find_held(KnownHolder::AnyVariable(scope_function)));
                found_functions
            }
            ScriptExpression::AssignVariable { assigned_value, .. } => {
                self.find_functions(scope_function, assigned_value, depth_left)
            }
            // A character of a string can be a name.
            ScriptExpression::ReadOffset {
                container_value, ..
            } => {
                let mut held_functions =
                    self.find_functions(scope_function, container_value, depth_left);
                if held_functions.has_other_text {
                    return CalledFunctions::ANY_FUNCTION;
                }
                let character_items: BTreeSet<u8> = held_functions
                    .text_items
                    .iter()
                    .flatten()
                    .copied()
                    .collect();
                for text_character in character_items {
                    held_functions.add_items(&self.find_text(&[text_character]));
                }
                held_functions
            }
            ScriptExpression::ArrayLiteral { element_items, .. } => find_all(
                &mut element_items
                    .iter()
                    .map(|array_element| &array_element.element_value),
            ),
            ScriptExpression::ChooseValue {
                condition_value,
                chosen_value,
                other_value,
                ..
            } => find_all(
                &mut [
                    chosen_value.as_deref().unwrap_or(condition_value),
                    &**other_value,
                ]
                .into_iter(),
            ),
            ScriptExpression::FallbackValue {
                checked_value,
                other_value,
            } => find_all(&mut [&**checked_value, &**other_value].into_iter()),
            ScriptExpression::MatchValue { arm_items, .. } => {
                find_all(&mut arm_items.iter().map(|match_arm| &match_arm.arm_value))
            }
            ScriptExpression::CallFunction { function_index, .. } => {
                let Some(Some(body_name)) = self.body_names.get(*function_index) else {
                    return CalledFunctions::ANY_FUNCTION;
                };
                let mut found_functions = CalledFunctions::default();
                for same_named in self.find_named(body_name).function_items {
                    found_functions
                        .add_items(&self.find_held(KnownHolder::ReturnedValue(same_named)));
                }
                found_functions
            }
            // Of two arrays, `+` gives an array of their elements.
            ScriptExpression::ArithmeticValue {
                left_value,
                right_value,
                ..
            } => find_all(&mut [&**left_value, &**right_value].into_iter()),
            // Numbers, `true` and `false`.
            ScriptExpression::RandomNumber { .. }
            | ScriptExpression::CompareValues { .. }
            | ScriptExpression::NotValue(_)
            | ScriptExpression::LogicValue { .. }
            | ScriptExpression::CheckPresent { .. }
            | ScriptExpression::CheckEmpty(_)
            | ScriptExpression::CheckFunction { .. }
            | ScriptExpression::CountArguments { .. } => CalledFunctions::default(),
            _ => CalledFunctions::ANY_FUNCTION,
        }
    }
}

/// Whether a value that is no string may have this text: a number, `true`,
/// `null` or an array. A hidden variable (`plain_names.rs`) has no name.
fn is_number_text(variable_name: &str) -> bool {
    !variable_name.starts_with('$')
        && (matches!(variable_name, "INF" | "NAN" | "Array")
            || !variable_name.starts_with(|first_character: char| {
                first_character.is_ascii_alphabetic()
                    || first_character == '_'
                    || !first_character.is_ascii()
            }))
}

#[cfg(test)]
mod known_functions_test {
    use super::*;
    use crate::script_reader::read_script_source;

    /// Whether a call of each of the script's own variables named here can
    /// run its function 0.
    fn list_possible(script_source: &[u8], name_items: &[&str]) -> Vec<bool> {
        let mut script_program =
            read_script_source(script_source, "known_functions.php").expect("valid");
        let known_functions = KnownFunctions::read_program(&mut script_program);
        name_items
            .iter()
            .map(|variable_name| {
                let variable_slot = script_program
                    .variable_names
                    .find_slot(variable_name)
                    .expect("a variable of the script");
                known_functions.may_call(
                    None,
                    &ScriptExpression::VariableRead {
                        variable_slot,
                        line_number: 1,
                    },
                    0,
                )
            })
            .collect()
    }

    #[test]
    fn follow_every_value() {
        assert_eq!(
            list_possible(
                b"<?php
function set_word($word) { return $word; }
function choose_other($size) { return $size ? fn($size) => 1 : 'choose_other'; }
$own = fn($size) => $size;
$number = 5;
$other = 'choose_other';
$chosen = choose_other(1);
$named = set_word(...);
$text = 'SET_word';
$copied = $text;
$either = rand(0, 1) ? $own : $copied;
",
                &[
                    "own", "number", "other", "chosen", "named", "text", "copied", "either"
                ],
            ),
            [false, false, false, false, true, true, true, true]
        );
    }

    #[test]
    fn know_nothing_of_other_values() {
        assert_eq!(
            list_possible(
                b"<?php
function set_word($word) { return $word; }
$joined = 'set' . '_word';
$character = 'abc'[0];
$changed = 'set'; $changed .= '_word';
$walked = 5; foreach (['x' . $number] as $walked) { }
$shared = 5; $second = &$shared;
$merged = [5] + ['', 'set_word'];
$linked = 5; function link_word() { global $linked; $linked = 'set_word'; }
",
                &[
                    "joined",
                    "character",
                    "changed",
                    "walked",
                    "shared",
                    "merged",
                    "linked"
                ],
            ),
            [true, false, true, true, true, true, true]
        );
        assert_eq!(
            list_possible(
                b"<?php
function set_word($word) { return $word; }
$found = 5; $name = 'found'; $$name = 'set_word';
",
                &["found"],
            ),
            [true]
        );
        for any_write in [
            "$$name .= '_word';",
            "[$$name] = ['set_word'];",
            "foreach (['set_word'] as $$name) { }",
            "extract(['found' => 'set_word']);",
            "$key = 'found'; $GLOBALS[$key] = 'set_word';",
            "function set_named($key) { $GLOBALS[$key] = 'set_word'; } set_named('found');",
        ] {
            assert_eq!(
                list_possible(
                    format!(
                        "<?php
function set_word($word) {{ return $word; }}
$found = 5; $name = 'found'; {any_write}
"
                    )
                    .as_bytes(),
                    &["found"],
                ),
                [true],
                "{any_write}"
            );
        }
    }

    #[test]
    fn follow_given_variables() {
        assert_eq!(
            list_possible(
                b"<?php
function set_word($word) { return $word; }
function change_word($size, &$word) { $word = 'set_word'; }
function change_every(&...$word_items) { }
$placed = 5; $named = 5; $found = 5; $gathered = 5; $kept = 5; $by_name = 'change_word';
change_word($kept, $placed); change_word(word: $named, size: 1);
$by_name(1, $found); change_every(1, 2, $gathered);
",
                &["placed", "named", "found", "gathered", "kept"],
            ),
            [true, true, true, true, false]
        );
    }

    /// The script's own variables a name worked out in its function 0,
    /// `global $$name;`, may be.
    fn list_linked(script_source: &str) -> Option<Vec<String>> {
        let mut script_program =
            read_script_source(script_source.as_bytes(), "known_functions.php").expect("valid");
        script_program.shares_names = true;
        let known_functions = KnownFunctions::read_program(&mut script_program);
        let name_value = ScriptExpression::VariableRead {
            variable_slot: 0,
            line_number: 1,
        };
        let named_slots = known_functions.find_named_slots(Some(0), &name_value, true)?;
        let find_name = |variable_slot| script_program.variable_names.find_name(variable_slot);
        Some(
            named_slots
                .into_iter()
                .map(|named_slot| find_name(named_slot).expect("a variable").to_string())
                .collect(),
        )
    }

    #[test]
    fn follow_given_names() {
        for (call_text, name_items) in [
            ("link_name('first');", &["first"][..]),
            (
                "link_name(rand(0, 1) ? 'first' : 'second');",
                &["first", "second"],
            ),
            (
                "foreach (['first', 'third'] as $one) { link_name($one); }",
                &["first", "third"],
            ),
            ("link_name();", &["second"]),
            ("link_name(5);", &[]),
            (
                "function link_both($one) { link_name($one); } link_both('third');",
                &["third"],
            ),
        ] {
            let script_text = format!(
                "<?php function link_name($name = 'second') {{ global $$name; }} \
                 $first = $second = $third = 1; {call_text}"
            );
            let linked_names = list_linked(&script_text).expect(call_text);
            assert_eq!(linked_names, name_items, "{call_text}");
        }
        for call_text in [
            "link_name('fi' . 'rst');",
            "link_name(...['first']);",
            "link_name(name: 'first');",
            "$found = 'link_name'; $found('first');",
            "call_user_func('link_name', 'first');",
            "$closure = link_name(...);",
            "function give_names($given) { link_name($given); } $found = 'x' . 'y'; $found('a');",
        ] {
            let script_text = format!(
                "<?php function link_name($name) {{ global $$name; }} $first = 1; {call_text}"
            );
            assert_eq!(list_linked(&script_text), None, "{call_text}");
        }
    }

    #[test]
    fn follow_written_names() {
        assert_eq!(
            list_possible(
                b"<?php
function set_word($word) { $own = 'word'; $$own = 'set_word'; return $word; }
$add = fn($size) => $size;
$name = 'other'; $$name = rand(0, 6); $GLOBALS['third'] = 5;
$GLOBALS['third'] += 5; $copied = $GLOBALS;
",
                &["add"],
            ),
            [false]
        );
    }
}
