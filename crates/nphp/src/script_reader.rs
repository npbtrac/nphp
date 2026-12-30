//! The front end both modes share: reads a script and every file it
//! includes, checks that they use only what nphp understands, and gives
//! the [`ScriptProgram`]. A script is refused here, before any of it
//! runs, with one message for both modes.
//!
//! What nphp understands (dev-docs/00-overview.md has the table):
//! text outside `<?php ... ?>`; whole numbers and floats as PHP writes
//! them; `true`, `false`, `null` and PHP's constants of numbers; `$name`
//! and `=`, `+=` and the other operators that give a variable a value;
//! `+`, `-`, `*`, `/`, `%`, `**`, `&`, `|`, `^`, `<<`, `>>`, and
//! `-`, `+` and `~` before a value; `++` and `--` before and after a
//! variable; every statement of PHP but `foreach`, `try` and those of
//! classes; and nphp's own functions.
//!
//! Hostile input: a file over 64 MiB is refused, nesting
//! deeper than [`MAX_NESTING_DEPTH`] (parentheses, `+` chains, loops,
//! `=` chains) is refused, and so is a file that includes itself, directly
//! or not, so no script can overflow the stack or loop while it is read.

use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;
#[cfg(not(nphp_runtime))]
use core::sync::atomic::{AtomicU64, Ordering};

use nphp_extension::ConstantValue;

use crate::array_blocks::ArrayKey;
#[cfg(nphp_runtime)]
use crate::eval_glue::take_static_number;
use crate::extension_registry::find_function_name;
use crate::name_lists;
use crate::path_store::FolderStore;
use crate::php_messages::NoticeList;
use crate::php_messages::{E_DEPRECATED, E_WARNING};
use crate::scope_names::ScopeNames;
use crate::script_bytecode::{
    find_changed_target, find_named_own, find_refused_key, find_refused_spread, find_scan_targets,
    fold_written_value, view_constant,
};
use crate::script_error::{ErrorKind, ScriptError};
use crate::script_program::{
    ArgumentName, ArrayElement, AssignShared, AssignTarget, CapturedValue, CapturedVariable,
    ClosureCreation, CombineOperator, ConditionBranch, FixedKind, FunctionBody, FunctionParameter,
    IncludeKind, LinkedPlace, LinkedVariable, LogicOperator, MatchArm, NameMap, NamedCall,
    PatternElement, PlainFinder, ScriptConstant, ScriptExpression, ScriptFile, ScriptFunction,
    ScriptProgram, ScriptStatement, SharedCall, SharedUse, SlotSet, SwitchCase, TemplatePart,
    UnsetScope, has_shared_pattern,
};
use crate::shared_variables::{may_share_values, settle_global_names, share_arguments};
use crate::source_files::{FileCheck, OpenedFile, read_file_second};
use crate::source_lexer::{
    SourceNotice, SourceToken, SourceTokens, TemplateKey, TokenKind, read_source_tokens,
};
use crate::source_words::{MarkKind, WordKind, mark, word};
use crate::type_functions::{find_type_cast, find_written_type};
use crate::value_rules::{
    ArithmeticOperator, CastKind, ComparisonOperator, FindKind, GLOBALS_NAME, NameFilter,
    OwnDefault, SCAN_VARIABLES_FUNCTION, SET_TYPE_FUNCTION, SUPERGLOBAL_NAMES, ScopeUse,
    StepDirection, ValueBuffer, ValueView, check_special_name, find_own_name, find_own_number,
    find_own_parameters, find_pair_number, find_text_key, find_type_name, format_value,
    has_php_function, is_changing_name,
};
use crate::value_types::TypeSet;

/// How deep expressions, loops and includes may nest.
pub const MAX_NESTING_DEPTH: u32 = 1000;

/// How deep includes may nest (each is also a level of
/// [`MAX_NESTING_DEPTH`]).
pub const MAX_INCLUDE_DEPTH: usize = 64;

/// When the files a script includes by a fixed name are read.
#[cfg(not(nphp_runtime))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileReading {
    /// Once, before anything runs: compiler mode fixes the site's code.
    ReadOnce,
    /// Before anything runs, and again at an include that finds the file
    /// changed: interpreter mode.
    CheckedAtIncludes,
}

/// Reads the script at `script_path` (named `file_name` in messages)
/// and every file it includes.
#[cfg(not(nphp_runtime))]
pub fn read_script_program(
    script_path: &std::path::Path,
    file_name: &str,
    file_reading: FileReading,
) -> Result<ScriptProgram, ScriptError> {
    let mut program_reader = ProgramReader::create_reader();
    program_reader.checks_files = file_reading == FileReading::CheckedAtIncludes;
    program_reader.fixes_place_paths = file_reading == FileReading::CheckedAtIncludes;
    let script_path = script_path.to_string_lossy();
    let source_bytes = read_file_bytes(&script_path).map_err(|error_text| {
        ScriptError::create_error(ErrorKind::FileProblem, error_text, file_name, 0)
    })?;
    program_reader.load_file(&script_path, file_name, &source_bytes, None)?;
    program_reader.finish_program(&mut |_| false)
}

/// Reads the script in `source_bytes` alone, for tests.
#[cfg(test)]
pub fn read_script_source(
    source_bytes: &[u8],
    file_name: &str,
) -> Result<ScriptProgram, ScriptError> {
    let mut program_reader = ProgramReader::create_reader();
    program_reader.load_file(file_name, file_name, source_bytes, None)?;
    program_reader.finish_program(&mut |_| false)
}

/// Reads the code `eval` runs (`code_bytes`, named `code_name` in
/// messages, as in `main.php(3) : eval()'d code`), which starts in PHP
/// mode. Its top level is the scope that runs `eval`, whose variables are
/// `variable_names`: they are its first ones, by slot, and it finds
/// variables by name. Its path, `code_path`, is its `__FILE__`, as in
/// `/site/main.php(3) : eval()'d code`: its folder is the file's, where an
/// `include` in it looks. `is_linked`: any of the scope's variables may be
/// a reference while it runs.
pub fn read_eval_code(
    code_bytes: &[u8],
    code_name: &str,
    code_path: &str,
    (variable_names, is_linked): (&Rc<ScopeNames>, bool),
    plain_finder: PlainFinder<'_>,
) -> Result<ScriptProgram, ScriptError> {
    let source_bytes = open_eval_code(code_bytes);
    let mut program_reader = ProgramReader::create_reader();
    // Its path names no file, and the file's part is already its real
    // path: nothing to look for on the disk.
    program_reader.first_real_path = Some(code_path.to_string());
    read_arriving_code(
        program_reader,
        &source_bytes,
        (code_name, code_path),
        (variable_names, is_linked),
        plain_finder,
    )
}

/// The code `eval` runs as a file has it: after a tag.
fn open_eval_code(code_bytes: &[u8]) -> Vec<u8> {
    const OPEN_TAG: &[u8] = b"<?php ";
    let mut source_bytes = Vec::with_capacity(OPEN_TAG.len() + code_bytes.len());
    source_bytes.extend_from_slice(OPEN_TAG);
    source_bytes.extend_from_slice(code_bytes);
    source_bytes
}

/// Reads a file an include with a worked-out path names (at
/// `file_path`, whose real path is `real_path`, named `file_name` in
/// messages), when the include runs:
/// as [`read_eval_code`], but the file starts outside the tags, as every
/// file does.
pub fn read_included_code(
    source_bytes: &[u8],
    file_name: &str,
    (file_path, real_path): (&str, &str),
    (variable_names, is_linked): (&Rc<ScopeNames>, bool),
    plain_finder: PlainFinder<'_>,
) -> Result<ScriptProgram, ScriptError> {
    let mut program_reader = ProgramReader::create_reader();
    program_reader.first_real_path = Some(real_path.to_string());
    read_arriving_code(
        program_reader,
        source_bytes,
        (file_name, file_path),
        (variable_names, is_linked),
        plain_finder,
    )
}

/// Code that arrives while the script runs, whose top level is the scope
/// that runs it (with `variable_names`, found by name too).
fn read_arriving_code(
    mut program_reader: ProgramReader,
    source_bytes: &[u8],
    (code_name, code_path): (&str, &str),
    (variable_names, is_linked): (&Rc<ScopeNames>, bool),
    plain_finder: PlainFinder<'_>,
) -> Result<ScriptProgram, ScriptError> {
    program_reader.is_eval_code = true;
    if is_linked {
        program_reader.sharing_scopes.push(None);
    }
    program_reader.fixes_place_paths = true;
    program_reader.scope_items[0].variable_names = ScopeNames::share_names(variable_names);
    program_reader.shared_variable_count = variable_names.count_names();
    program_reader.named_shared_items = vec![false; variable_names.count_names()];
    program_reader.scope_items[0].finds_variables_by_name = true;
    program_reader.load_file(code_path, code_name, source_bytes, None)?;
    program_reader.finish_program(plain_finder)
}

/// Whether PHP 8.5.13 has a built-in constant of this name, or an
/// extension of nphp's.
pub fn is_php_constant(constant_name: &[u8]) -> bool {
    crate::value_rules::is_php_constant(constant_name)
        || crate::extension_registry::find_constant(constant_name).is_some()
}

/// Whether PHP has a function of this name, in any case: its own, which
/// nphp may not have, or one of an extension nphp has.
pub fn is_php_function(function_name: &str) -> bool {
    find_function_name(function_name).is_some() || is_listed_function(function_name)
}

/// Whether PHP 8.5.13 with no ini file has a function of this name, in any
/// case.
fn is_listed_function(function_name: &str) -> bool {
    PHP_FUNCTION_FILTER.may_have(function_name.as_bytes())
        && has_php_function(function_name.to_ascii_lowercase().as_bytes())
}

/// [`is_php_function`] of a name already in lower case: no memory taken.
pub fn is_php_lower_function(lower_name: &[u8]) -> bool {
    crate::extension_registry::find_lower_function(lower_name).is_some()
        || PHP_FUNCTION_FILTER.may_have(lower_name) && has_php_function(lower_name)
}

/// [`is_php_lower_function`], with the bit
/// [`NameFilter::find_name_bit`] gave for the name: a name looked for in
/// several filters is hashed once.
pub fn is_php_bit_function(lower_name: &[u8], name_bit: usize) -> bool {
    PHP_FUNCTION_FILTER.has_bit(name_bit) && has_php_function(lower_name)
}

/// Says at once, for most names, that PHP has no function of that name.
static PHP_FUNCTION_FILTER: NameFilter = NameFilter::create_filter(name_lists::FUNCTION_NAMES);

/// The variables of one scope: the script's own, or a function's.
#[derive(Default)]
struct VariableScope {
    variable_names: ScopeNames,
    /// The function whose scope it is; `None` for the script's.
    scope_function: Option<usize>,
    /// Whether the scope finds a variable by name (`$$name`).
    finds_variables_by_name: bool,
    /// Which of its variables can lose their values.
    unset_scope: UnsetScope,
    /// Whether the scope asks for the values of its call
    /// (`func_num_args`, `func_get_arg`).
    keeps_argument_list: bool,
    /// Whether it runs code that is read while the script runs.
    runs_arriving_code: bool,
    /// Whether it includes a file that is looked at again when the include
    /// runs ([`ProgramReader::checks_files`]).
    includes_checked: bool,
    /// Whether it gives a reference to a variable found by its name.
    links_names: bool,
    /// The variables an arrow function names, which it takes along: not
    /// those only `compact('name')` does. `None` in every other scope.
    arrow_slots: Option<Vec<usize>>,
    /// The references of its own a closure keeps its `static` variables
    /// in, each with the slot its function has it in and its first value;
    /// `None` in every other scope.
    closure_statics: Option<Vec<(usize, ScriptExpression)>>,
    /// A function's `static` variables, by slot.
    static_slot_items: SlotSet,
}

impl VariableScope {
    /// The names of its variables, once its code is read.
    fn take_names(&mut self) -> Rc<ScopeNames> {
        let mut variable_names = core::mem::take(&mut self.variable_names);
        if !self.finds_variables_by_name && !self.includes_checked {
            variable_names.forget_slots();
        }
        Rc::new(variable_names)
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

/// The number of the next variable that keeps a `static` one's value in code
/// that arrives while a script runs: no two have one name.
#[cfg(not(nphp_runtime))]
fn take_static_number() -> u64 {
    static LAST_STATIC_NUMBER: AtomicU64 = AtomicU64::new(0);
    LAST_STATIC_NUMBER.fetch_add(1, Ordering::Relaxed)
}

/// `<place> = <value>;`, where the place is a variable as it is read.
fn create_write_step(
    written_place: ScriptExpression,
    written_value: ScriptExpression,
) -> ScriptStatement {
    ScriptStatement::EvaluateExpression(match written_place {
        ScriptExpression::VariableByName {
            name_value,
            line_number,
        } => ScriptExpression::AssignByName {
            name_value,
            assigned_value: Box::new(written_value),
            line_number,
        },
        ScriptExpression::VariableRead {
            variable_slot,
            line_number,
        } => ScriptExpression::AssignVariable {
            variable_slot,
            assigned_value: Box::new(written_value),
            line_number,
        },
        _ => unreachable!("it is a variable"),
    })
}

/// `$name = &<place>;`, where the place is a variable as it is read.
fn create_link_step(
    variable_slot: usize,
    linked_place: ScriptExpression,
    line_number: u32,
) -> Option<ScriptStatement> {
    let (source_target, _) = create_assign_target(linked_place, Vec::new()).ok()?;
    Some(ScriptStatement::EvaluateExpression(
        ScriptExpression::AssignReference {
            assign_target: AssignTarget::VariableSlot(variable_slot),
            source_target,
            line_number,
        },
    ))
}

/// Where a function is first called: the file's name and the line.
struct CallPlace {
    file_name: String,
    line_number: u32,
}

#[derive(Default)]
struct ProgramReader {
    /// The files, by index; `None` while a file is being read.
    file_items: Vec<Option<ScriptFile>>,
    /// The scopes being read: the script's own first, then the function
    /// being read, if any.
    scope_items: Vec<VariableScope>,
    /// Every function named so far, by index.
    function_items: Vec<ScriptFunction>,
    /// Each function's index, by its name in lower case.
    function_index_map: NameMap<String, usize>,
    /// Where each function is first called, by index.
    first_call_items: Vec<Option<CallPlace>>,
    /// Each file read so far, by path and the function whose scope
    /// includes it (`None` for the script's).
    file_index_map: NameMap<(String, Option<usize>), usize>,
    /// The function of each declaration, by its file's path and its
    /// token: several scopes that include a file read its declarations
    /// again, and find them here.
    declaration_index_map: NameMap<(String, usize), usize>,
    /// The line of each function's declaration, by the function's index;
    /// `None` when none was read yet.
    declared_line_items: Vec<Option<u32>>,
    /// The functions [`ScriptFunction::is_on_from_start`] will say are, by
    /// the index calls give their name.
    start_index_map: NameMap<usize, usize>,
    /// The files being read, the script first: an include of one of them
    /// would never end.
    reading_path_items: Vec<String>,
    /// Whether a file an include runs is looked at again each time
    /// ([`FileReading::CheckedAtIncludes`]).
    checks_files: bool,
    /// Whether anything uses `&`, `global` or `static`.
    uses_references: bool,
    /// [`ScriptProgram::makes_closures`].
    makes_closures: bool,
    /// The functions that include a file that is looked at again.
    checked_function_items: Vec<usize>,
    /// Whether `__FILE__` and `__DIR__` are texts written in the code,
    /// as PHP has them: in interpreter mode, and for code that arrives
    /// while a program runs, which runs where it was read. A program
    /// compiled reads them where it runs ([`ScriptExpression::PlacePath`]).
    fixes_place_paths: bool,
    /// When it read its first included file ([`read_file_second`]).
    start_second: Option<u64>,
    folder_store: FolderStore,
    /// Whether a file has `eval` in it.
    uses_eval: bool,
    /// [`ScriptProgram::gives_new_elements`].
    gives_new_elements: bool,
    /// The first name that each call by name gives a value
    /// (`$name(size: 1)`, `call_user_func('name', size: 1)`): the functions
    /// with such a parameter may be what it calls.
    found_argument_names: ScopeNames,
    /// Whether the program is code that arrives while the script runs
    /// (from `eval`, or an include with a worked-out path).
    is_eval_code: bool,
    /// The real path of the file read next, when it is known, so that it
    /// needs no look on the disk.
    first_real_path: Option<String>,
    /// For code that arrives while the script runs: how many of the top
    /// scope's variables are the scope's that runs it, and which of them
    /// the code names (by slot).
    shared_variable_count: usize,
    named_shared_items: Vec<bool>,
    /// Whether the code's top scope can reach any of its variables: by
    /// name, or by code that arrives while it runs.
    reaches_any_variable: bool,
    /// The names `$GLOBALS['name']` has written in the script, in order,
    /// and the place of each.
    global_name_items: Vec<String>,
    global_index_map: NameMap<String, usize>,
    uses_globals: bool,
    /// [`ScriptProgram::links_globals`].
    links_globals: bool,
    /// [`ScriptProgram::links_variables`] and
    /// [`ScriptProgram::static_count`].
    links_variables: bool,
    /// [`ScriptProgram::shares_names`].
    shares_names: bool,
    /// [`ScriptProgram::sharing_scopes`], in code that arrives while the
    /// script runs.
    sharing_scopes: Vec<Option<u32>>,
    static_count: usize,
    /// Whether it calls a function whose array may be left out
    /// (`looked_results.rs`).
    #[cfg(not(nphp_runtime))]
    may_leave_results: bool,
    /// Whether an element of a variable found by name is written, in the
    /// array that is in the variable.
    changes_named_items: bool,
    /// Which of them `unset($GLOBALS['name'])` names, and whether one
    /// names any variable.
    unset_global_items: Vec<usize>,
    unsets_any_global: bool,
}

impl ProgramReader {
    fn create_reader() -> ProgramReader {
        ProgramReader {
            scope_items: vec![VariableScope::default()],
            ..ProgramReader::default()
        }
    }

    /// The program, once every file is read: a call to a built-in
    /// function nphp doesn't have, which no file declares, is refused.
    fn finish_program(
        mut self,
        plain_finder: PlainFinder<'_>,
    ) -> Result<ScriptProgram, ScriptError> {
        for (script_function, first_call) in self.function_items.iter().zip(&self.first_call_items)
        {
            // One the script declares too, in code that never runs, is
            // still PHP's.
            if let Some(call_place) = first_call
                && is_php_function(&script_function.function_name)
            {
                return Err(ScriptError::create_error(
                    ErrorKind::NotSupported,
                    format!(
                        "the function \"{}()\" (only rand() and the functions the script declares are)",
                        script_function.function_name
                    ),
                    &call_place.file_name,
                    call_place.line_number,
                ));
            }
        }
        let keeps_files = self.uses_references;
        if !keeps_files {
            self.mark_checked_files();
        }
        #[cfg(not(nphp_runtime))]
        let may_leave_results = self.may_leave_results && !self.is_eval_code;
        let uses_eval = self.uses_eval || self.is_eval_code;
        for script_function in &mut self.function_items {
            script_function.is_contested = !script_function.is_unnamed
                && (script_function.is_contested
                    || uses_eval
                    || (script_function.function_body.is_some()
                        && is_php_function(&script_function.function_name)));
        }
        if self.found_argument_names.count_names() != 0 {
            for script_function in &mut self.function_items {
                script_function.is_called |=
                    script_function
                        .function_body
                        .as_ref()
                        .is_some_and(|function_body| {
                            function_body.list_parameter_names().any(|parameter_name| {
                                self.found_argument_names
                                    .find_slot(parameter_name)
                                    .is_some()
                            })
                        });
            }
        }
        for (&name_index, &start_index) in &self.start_index_map {
            self.function_items[name_index].call_index = start_index;
            self.function_items[start_index].is_called |= self.function_items[name_index].is_called;
        }
        let mut script_scope = self.scope_items.swap_remove(0);
        if self.is_eval_code
            && (script_scope.runs_arriving_code || script_scope.links_names || self.links_globals)
        {
            self.sharing_scopes.push(None);
        }
        // Variables only `$GLOBALS` names come after the script's own.
        let global_slot_items: Vec<u32> = self
            .global_name_items
            .iter()
            .map(|global_name| {
                let script_names = &mut script_scope.variable_names;
                script_names
                    .find_slot(global_name)
                    .unwrap_or_else(|| script_names.add_name(global_name)) as u32
            })
            .collect();
        // One at a time: they are few, and gathering a set at once takes
        // the library's sort, which every program with `eval` would carry.
        for &global_index in &self.unset_global_items {
            script_scope
                .unset_scope
                .outside_slots
                .add_slot(global_slot_items[global_index] as usize);
        }
        script_scope.unset_scope.reaches_outside = self.unsets_any_global;
        let mut script_program = ScriptProgram {
            file_items: self
                .file_items
                .into_iter()
                .map(|file_item| file_item.expect("every file is read before the program is"))
                .collect(),
            variable_names: script_scope.take_names(),
            function_items: self.function_items,
            finds_variables_by_name: script_scope.finds_variables_by_name,
            unset_scope: script_scope.unset_scope,
            uses_eval,
            gives_new_elements: self.gives_new_elements,
            global_slot_items,
            keeps_files,
            makes_closures: self.makes_closures,
            links_variables: self.links_variables,
            linked_global_slots: Vec::new(),
            shares_names: self.shares_names,
            sharing_scopes: self.sharing_scopes,
            links_globals: self.links_globals,
            links_known_names: false,
            static_count: self.static_count,
            static_start_items: Vec::new(),
            uses_globals: self.uses_globals,
            changes_named_items: self.changes_named_items,
            is_arriving_code: self.is_eval_code,
            shared_slot_items: (self.is_eval_code && !self.reaches_any_variable).then(|| {
                (0..self.shared_variable_count as u32)
                    .filter(|&slot_index| self.named_shared_items[slot_index as usize])
                    .collect()
            }),
        };
        // What a value that is called can be depends on it.
        script_program.shares_names |= script_program
            .function_items
            .iter()
            .filter_map(|script_function| script_function.function_body.as_ref())
            .any(|function_body| function_body.has_references());
        #[cfg(not(nphp_runtime))]
        let known_functions = (!script_program.is_arriving_code
            && (script_program.shares_names || may_share_values(&script_program)))
        .then(|| crate::known_functions::KnownFunctions::read_program(&mut script_program));
        share_arguments(
            &mut script_program,
            #[cfg(not(nphp_runtime))]
            known_functions.as_ref(),
            plain_finder,
        )?;
        #[cfg(not(nphp_runtime))]
        if !script_program.is_arriving_code {
            crate::plain_names::keep_plain_names(&mut script_program);
            if crate::shared_names::has_worked_names(&mut script_program) {
                // A call may give a variable by its name to `&$name`.
                let known_functions = known_functions.unwrap_or_else(|| {
                    crate::known_functions::KnownFunctions::read_program(&mut script_program)
                });
                crate::shared_names::find_sharing_scopes(&mut script_program, &known_functions);
            }
            crate::linked_variables::link_variables(&mut script_program);
        }
        if script_program.uses_globals {
            settle_global_names(&mut script_program);
        }
        #[cfg(not(nphp_runtime))]
        if may_leave_results {
            crate::looked_results::leave_out_results(&mut script_program);
        }
        Ok(script_program)
    }

    /// The index of the function `function_name` (any case), named for
    /// the first time when it is new.
    fn find_function_index(&mut self, function_name: &str) -> usize {
        let lower_name = function_name.to_ascii_lowercase();
        if let Some(&function_index) = self.function_index_map.get(&lower_name) {
            return function_index;
        }
        let function_index = self.add_function(function_name);
        self.function_index_map.insert(lower_name, function_index);
        function_index
    }

    /// One more function, with no declaration yet; gives its index.
    fn add_function(&mut self, function_name: &str) -> usize {
        let function_index = self.function_items.len();
        // Room for one, not for four: most included files declare one or
        // none, and keep it (240 bytes each).
        if function_index == 0 {
            self.function_items.reserve_exact(1);
        }
        self.function_items.push(ScriptFunction {
            function_name: function_name.to_string(),
            first_name: None,
            function_body: None,
            is_called: false,
            is_spread_called: false,
            call_index: function_index,
            is_contested: false,
            is_unnamed: false,
        });
        self.first_call_items.push(None);
        self.declared_line_items.push(None);
        function_index
    }

    /// The index of the function the declaration at `declaration_token`
    /// of the file at `file_path` makes, and whether that declaration was
    /// read before, for another scope that includes the file. Each
    /// declaration of one name makes a function of its own.
    fn find_declared_index(
        &mut self,
        function_name: &str,
        (file_path, declaration_token): (&str, usize),
    ) -> (usize, bool) {
        let declaration_key = (file_path.to_string(), declaration_token);
        if let Some(&function_index) = self.declaration_index_map.get(&declaration_key) {
            return (function_index, true);
        }
        let name_index = self.find_function_index(function_name);
        let function_index = if self.declared_line_items[name_index].is_none() {
            name_index
        } else {
            let function_index = self.add_function(function_name);
            self.function_items[name_index].is_contested = true;
            self.function_items[function_index].is_contested = true;
            function_index
        };
        self.declaration_index_map
            .insert(declaration_key, function_index);
        (function_index, false)
    }

    /// The function of a closure, by its place, as
    /// [`Self::find_declared_index`] has those with a name.
    fn find_closure_index(
        &mut self,
        function_name: &str,
        (file_path, declaration_token): (&str, usize),
    ) -> (usize, bool) {
        let declaration_key = (file_path.to_string(), declaration_token);
        if let Some(&function_index) = self.declaration_index_map.get(&declaration_key) {
            return (function_index, true);
        }
        let function_index = self.add_function(function_name);
        let script_function = &mut self.function_items[function_index];
        script_function.is_unnamed = true;
        script_function.is_called = true;
        self.declaration_index_map
            .insert(declaration_key, function_index);
        (function_index, false)
    }

    /// Reads one file and the files it includes; gives its index.
    fn load_file(
        &mut self,
        file_path: &str,
        file_name: &str,
        source_bytes: &[u8],
        file_check: Option<FileCheck>,
    ) -> Result<usize, ScriptError> {
        let SourceTokens {
            token_items,
            notice_items,
        } = read_source_tokens(source_bytes, file_name)?;
        let canonical_path = self
            .first_real_path
            .take()
            .unwrap_or_else(|| find_canonical_path(file_path));
        let file_index = self.file_items.len();
        let frame_function = self.find_scope_function();
        if self.file_items.is_empty() {
            self.file_items.reserve_exact(1);
        }
        self.file_items.push(None);
        self.file_index_map
            .insert((file_path.to_string(), frame_function), file_index);
        self.reading_path_items.push(file_path.to_string());
        let mut file_parser = FileParser {
            token_items: &token_items,
            token_offset: 0,
            file_path,
            file_name,
            canonical_path: &canonical_path,
            file_index,
            nesting_depth: self.reading_path_items.len() as u32,
            block_depth: 0,
            brace_depth: 0,
            running_function: None,
            control_scope: ControlScope::default(),
            label_count: 0,
            last_match: (0, 0),
            is_at_start: true,
            declared_function_items: Vec::new(),
            is_strict: false,
            returned_type: None,
            gives_reference: false,
            notice_items,
            static_slot_items: SlotSet::default(),
            program_reader: self,
        };
        let statement_list = file_parser.parse_statement_list(ListEnd::FileEnd)?;
        file_parser.check_labels()?;
        let declared_function_items = file_parser.declared_function_items;
        let is_strict = file_parser.is_strict;
        let notice_items = file_parser.notice_items;
        self.reading_path_items.pop();
        self.file_items[file_index] = Some(ScriptFile {
            file_name: file_name.to_string(),
            file_path: file_path.to_string(),
            canonical_path,
            is_strict,
            statement_list,
            frame_function,
            declared_function_items,
            notice_items,
            file_check: file_check.map(RefCell::new),
        });
        Ok(file_index)
    }

    /// The function whose scope is being read; `None` for the script's.
    fn find_scope_function(&self) -> Option<usize> {
        self.scope_items
            .last()
            .expect("the script's scope is always there")
            .scope_function
    }

    fn find_scope(&mut self) -> &mut VariableScope {
        self.scope_items
            .last_mut()
            .expect("the script's scope is always there")
    }

    /// The scope being read finds variables by name (`$$name`, or code
    /// that arrives while it runs).
    fn mark_any_variable(&mut self) {
        if self.scope_items.len() == 1 {
            self.reaches_any_variable = true;
        }
        self.scope_items
            .last_mut()
            .expect("the script's scope is always there")
            .finds_variables_by_name = true;
    }

    /// What a file holds by the time it is included may do anything with
    /// the variables of the scopes that include one. Beside `&`, `global`
    /// and `static` it may not have changed
    /// ([`ScriptProgram::keeps_files`]).
    fn mark_checked_files(&mut self) {
        for function_index in core::mem::take(&mut self.checked_function_items) {
            self.uses_eval = true;
            if let Some(function_body) = &mut self.function_items[function_index].function_body {
                function_body.finds_variables_by_name = true;
                function_body.unset_scope.reaches_any_variable = true;
            }
        }
        if self.scope_items[0].includes_checked {
            self.uses_eval = true;
            self.mark_any_variable();
            self.mark_any_unset();
        }
    }

    /// The name of a variable of the script's own, in `$GLOBALS[<name>]`:
    /// one written in the script is a slot of that scope, known when the
    /// program is read. Any other is found by its name when the code runs,
    /// as all are in code that arrives while the script runs.
    fn create_global_name(&mut self, name_value: ScriptExpression) -> ScriptExpression {
        self.uses_globals = true;
        let mut global_index = None;
        if !self.is_eval_code {
            if let ScriptExpression::ConstantValue(ScriptConstant::TextBytes(name_bytes)) =
                &name_value
                && let Ok(global_name) = core::str::from_utf8(name_bytes)
                && global_name != "this"
                && check_special_name(name_bytes, true).is_ok()
            {
                global_index = Some(self.find_global_index(global_name));
            } else {
                self.scope_items[0].finds_variables_by_name = true;
            }
        }
        ScriptExpression::GlobalName {
            name_value: Box::new(name_value),
            global_index,
        }
    }

    /// The place of a variable of the script's own among those that
    /// `$GLOBALS['name']` and `global` name.
    fn find_global_index(&mut self, global_name: &str) -> usize {
        let name_count = self.global_name_items.len();
        let found_index = *self
            .global_index_map
            .entry(global_name.to_string())
            .or_insert(name_count);
        if found_index == name_count {
            self.global_name_items.push(global_name.to_string());
        }
        found_index
    }

    /// `$GLOBALS` with no key: all the script's own variables, by name.
    fn create_globals_list(&mut self, line_number: u32) -> ScriptExpression {
        self.uses_globals = true;
        self.scope_items[0].finds_variables_by_name = true;
        ScriptExpression::ListGlobals { line_number }
    }

    /// Notes that a variable found by its name is given a reference: one of
    /// the scope being read, or of the script's own.
    fn note_shared_name(&mut self) {
        self.shares_names = true;
        self.links_globals |= self.uses_globals;
        self.find_scope().links_names = true;
    }

    /// `unset($GLOBALS[<name>])` with this name.
    fn mark_global_unset(&mut self, global_index: Option<usize>) {
        match global_index {
            Some(global_index) => self.unset_global_items.push(global_index),
            None => self.unsets_any_global = true,
        }
    }

    /// Code in the scope being read can take any variable's value away.
    fn mark_any_unset(&mut self) {
        self.find_unset_scope().reaches_any_variable = true;
    }

    fn find_unset_scope(&mut self) -> &mut UnsetScope {
        &mut self
            .scope_items
            .last_mut()
            .expect("the script's scope is always there")
            .unset_scope
    }

    /// A variable's slot in the scope being read.
    fn find_variable_slot(&mut self, variable_name: &str) -> usize {
        let variable_slot = self.find_named_slot(variable_name);
        if let Some(arrow_slots) = &mut self.find_scope().arrow_slots
            && !arrow_slots.contains(&variable_slot)
        {
            arrow_slots.push(variable_slot);
        }
        variable_slot
    }

    /// [`Self::find_variable_slot`] of a name in a string (`compact`).
    fn find_named_slot(&mut self, variable_name: &str) -> usize {
        let variable_scope = self
            .scope_items
            .last_mut()
            .expect("the script's scope is always there");
        if let Some(variable_slot) = variable_scope.variable_names.find_slot(variable_name) {
            if self.scope_items.len() == 1
                && let Some(named_shared) = self.named_shared_items.get_mut(variable_slot)
            {
                *named_shared = true;
            }
            return variable_slot;
        }
        variable_scope.variable_names.add_name(variable_name)
    }
}

/// A loop or a `switch` the parser is in.
#[derive(Clone, Copy)]
struct ControlLevel {
    /// Its number in its scope, by which `goto` knows it.
    level_number: u32,
    is_switch: bool,
}

/// A label of a scope, or a name `goto` gave before its label came.
struct ScopeLabel {
    label_index: usize,
    /// The loops and `switch`es around the label, the outermost first;
    /// `None` until the label comes.
    level_numbers: Option<Vec<u32>>,
}

/// A `goto`, checked once every label of its scope is known.
struct LabelJump {
    label_name: String,
    line_number: u32,
    level_numbers: Vec<u32>,
}

/// What `break`, `continue` and `goto` look for: each function has its
/// own.
#[derive(Default)]
struct ControlScope {
    level_items: Vec<ControlLevel>,
    /// How many loops and `switch`es the scope has, so far.
    level_count: u32,
    label_map: NameMap<String, ScopeLabel>,
    jump_items: Vec<LabelJump>,
}

/// The parameters of a function, as its declaration gives them.
#[derive(Default)]
struct ParameterList {
    parameter_names: Vec<String>,
    /// None when there is a mistake.
    parameter_items: Vec<FunctionParameter>,
    /// The line of the last name when it is `...$rest`, which is no
    /// parameter.
    rest_line: Option<u32>,
    /// Whether it is `&...$rest`.
    is_rest_reference: bool,
    /// What PHP stops for, which it looks at after the type of what the
    /// function returns.
    first_mistake: Option<ScriptError>,
}

/// A default value as its parameter gives it.
struct WrittenDefault {
    default_value: ScriptExpression,
    /// Whether it reads a constant by its name (`PHP_INT_MAX`), which PHP
    /// does when a call takes the value.
    reads_constant: bool,
    /// The parameter's line for PHP from there on: that of the last
    /// constant it reads by its name, else the parameter's own.
    line_number: u32,
}

/// A parameter, before those after it say whether each call must give it
/// a value.
struct WrittenParameter {
    function_parameter: FunctionParameter,
    /// Whether its type takes `null` only since it is its default value.
    takes_null_silently: bool,
}

impl WrittenParameter {
    /// The parameter, or PHP's words for what is wrong with its type or
    /// with its default value.
    fn create_parameter(
        (parameter_name, is_reference): (&str, bool),
        written_type: Option<WrittenType>,
        written_default: Option<WrittenDefault>,
        line_number: u32,
    ) -> Result<WrittenParameter, String> {
        let (default_value, reads_constant) = match written_default {
            Some(WrittenDefault {
                default_value,
                reads_constant,
                ..
            }) => (Some(default_value), reads_constant),
            None => (None, false),
        };
        let mut function_parameter = FunctionParameter {
            default_value,
            declared_type: None,
            is_reference,
            line_number,
        };
        let Some(written_type) = written_type else {
            return Ok(WrittenParameter {
                function_parameter,
                takes_null_silently: false,
            });
        };
        let default_constant = function_parameter
            .default_value
            .as_ref()
            .and_then(fold_written_value);
        let had_null = written_type.takes_null();
        let has_null_default = matches!(default_constant, Some(ScriptConstant::NullValue));
        let type_set = written_type.settle_type(has_null_default)?;
        let standalone_name = [(TypeSet::VOID_TYPE, "void"), (TypeSet::NEVER_TYPE, "never")]
            .into_iter()
            .find(|&(standalone_type, _)| type_set == standalone_type);
        if let Some((_, type_name)) = standalone_name {
            return Err(format!("{type_name} cannot be used as a parameter type"));
        }
        if let Some(default_constant) = default_constant {
            let default_view = view_constant(&default_constant);
            if !type_set.has_types(TypeSet::find_value_type(default_view)) {
                if reads_constant {
                    // Known when a call takes it, for PHP: a whole number
                    // is made a float there too, after the checks of the
                    // parameters before it.
                    function_parameter.declared_type = Some(type_set);
                    return Ok(WrittenParameter {
                        function_parameter,
                        takes_null_silently: false,
                    });
                }
                let (ValueView::IntegerNumber(integer_value), true) =
                    (default_view, type_set.has_types(TypeSet::FLOAT_TYPE))
                else {
                    let mut type_text = String::new();
                    let _ = type_set.write_text(&mut type_text);
                    return Err(format!(
                        "Cannot use {} as default value for parameter ${parameter_name} of type {type_text}",
                        find_type_name(default_view),
                    ));
                };
                function_parameter.default_value = Some(ScriptExpression::ConstantValue(
                    ScriptConstant::FloatNumber(integer_value as f64),
                ));
            }
        }
        function_parameter.declared_type = Some(type_set);
        Ok(WrittenParameter {
            function_parameter,
            takes_null_silently: has_null_default && !had_null,
        })
    }
}

/// A type as a declaration writes it.
#[derive(Default)]
struct WrittenType {
    /// The types it names, joined.
    type_set: TypeSet,
    /// Whether it starts with `?`.
    is_nullable: bool,
    /// How many types it names.
    type_count: usize,
    /// PHP's words for the first thing wrong with it.
    first_mistake: Option<String>,
}

impl WrittenType {
    /// Joins one more type to those before it.
    fn add_type(&mut self, added_type: TypeSet) {
        self.type_count += 1;
        let shared_types = self.type_set.find_shared_types(added_type);
        let joined_types = self.type_set.join_types(added_type);
        if self.type_count > 1 && [self.type_set, added_type].contains(&TypeSet::WRITTEN_MIXED_TYPE)
        {
            self.keep_mistake(String::from(
                "Type mixed can only be used as a standalone type",
            ));
        } else if !shared_types.is_empty_set() {
            // PHP names the `array` of `iterable` alone.
            let named_types = if shared_types == TypeSet::ITERABLE_TYPE {
                TypeSet::ARRAY_TYPE
            } else {
                shared_types
            };
            let mut type_text = String::new();
            let _ = named_types.write_text(&mut type_text);
            self.keep_mistake(format!("Duplicate type {type_text} is redundant"));
        } else if self.type_count > 1
            && joined_types.has_types(TypeSet::BOOLEAN_TYPE)
            && added_type != TypeSet::BOOLEAN_TYPE
            && !self.type_set.has_types(TypeSet::BOOLEAN_TYPE)
        {
            self.keep_mistake(String::from(
                "Type contains both true and false, bool must be used instead",
            ));
        }
        self.type_set = joined_types;
    }

    fn keep_mistake(&mut self, mistake_text: String) {
        self.first_mistake.get_or_insert(mistake_text);
    }

    /// Whether it says that it takes `null`.
    fn takes_null(&self) -> bool {
        self.is_nullable || self.type_set.has_types(TypeSet::NULL_TYPE)
    }

    /// The types it takes, or PHP's words for what is wrong with it.
    /// `has_null_default`: `null` is the default value of its parameter,
    /// which it takes too.
    fn settle_type(self, has_null_default: bool) -> Result<TypeSet, String> {
        if let Some(first_mistake) = self.first_mistake {
            return Err(first_mistake);
        }
        if self.is_nullable && self.type_set == TypeSet::WRITTEN_MIXED_TYPE {
            return Err(String::from(
                "Type mixed cannot be marked as nullable since mixed already includes null",
            ));
        }
        if self.is_nullable && self.type_set == TypeSet::NULL_TYPE {
            return Err(String::from("null cannot be marked as nullable"));
        }
        let mut type_set = self.type_set;
        if self.is_nullable || has_null_default {
            type_set = type_set.join_types(TypeSet::NULL_TYPE);
        }
        for (standalone_type, type_name) in
            [(TypeSet::VOID_TYPE, "Void"), (TypeSet::NEVER_TYPE, "never")]
        {
            if type_set.has_types(standalone_type) && type_set != standalone_type {
                return Err(format!("{type_name} can only be used as a standalone type"));
            }
        }
        Ok(type_set)
    }
}

/// Where a list of statements ends.
#[derive(Clone, Copy)]
enum ListEnd {
    FileEnd,
    /// `}`, which is taken.
    CloseBrace,
    /// One of these words, which is left (`endif`, `else`).
    EndWords(&'static [WordKind]),
    /// `case`, `default` or what ends the `switch` (`}`, or `endswitch`),
    /// which is left.
    CaseEnd {
        has_braces: bool,
    },
}

struct FileParser<'reader> {
    token_items: &'reader [SourceToken<'reader>],
    token_offset: usize,
    file_path: &'reader str,
    file_name: &'reader str,
    /// The file's path with every link followed: its `__FILE__`.
    canonical_path: &'reader str,
    file_index: usize,
    /// How deep the parser is in nested expressions, loops and includes.
    nesting_depth: u32,
    /// How deep the parser is in the blocks of `if`, `while` and `for`.
    block_depth: u32,
    /// How many of those blocks, from the outermost, are only braces
    /// (`{ ... }`): what they declare is still at the file's top level.
    brace_depth: u32,
    /// The name of the function whose body the parser is in, as its
    /// declaration writes it.
    running_function: Option<String>,
    /// The loops the parser is in and the labels of the script's own
    /// statements, or of the function's it is in.
    control_scope: ControlScope,
    /// How many labels the file names, so far.
    label_count: usize,
    /// The token that ends the `match` read last, and the line of its last
    /// result, which is where PHP says the `match` ends.
    last_match: (usize, u32),
    /// Whether nothing but `declare` came before, so that
    /// `declare(strict_types=1)` may.
    is_at_start: bool,
    /// The functions the file declares, with their lines.
    declared_function_items: Vec<(usize, u32)>,
    /// Whether the file has `declare(strict_types=1)`.
    is_strict: bool,
    /// The type of what the function being read returns, if it has one.
    returned_type: Option<TypeSet>,
    /// Whether the function being read is `function &name()`.
    gives_reference: bool,
    /// What PHP warns about in how the file is written, so far.
    notice_items: Vec<SourceNotice>,
    /// The `static` variables of the file's own code, by slot.
    static_slot_items: SlotSet,
    program_reader: &'reader mut ProgramReader,
}

impl<'reader> FileParser<'reader> {
    fn peek_token(&self) -> &'reader SourceToken<'reader> {
        // The last token is always FileEnd, and nothing moves past it.
        &self.token_items[self.token_offset]
    }

    fn peek_next_token(&self) -> &'reader SourceToken<'reader> {
        &self.token_items[(self.token_offset + 1).min(self.token_items.len() - 1)]
    }

    /// The line of the value just read, as PHP counts it: of its last
    /// token, not counting the `)` that close it.
    fn find_value_end_line(&self) -> u32 {
        self.token_items[..self.token_offset]
            .iter()
            .enumerate()
            .rev()
            .find(|(_, source_token)| !source_token.is_mark(mark!(")")))
            .map_or(0, |(token_index, source_token)| {
                if self.last_match.0 == token_index && token_index > 0 {
                    self.last_match.1
                } else {
                    source_token.line_number
                }
            })
    }

    /// Moves past the next token.
    fn skip_token(&mut self) {
        // The last token is always FileEnd, and nothing moves past it.
        if self.token_offset < self.token_items.len() - 1 {
            self.token_offset += 1;
        }
    }

    /// Moves past the next token; gives its line.
    fn take_line(&mut self) -> u32 {
        let line_number = self.peek_token().line_number;
        self.skip_token();
        line_number
    }

    fn take_token(&mut self) -> &'reader SourceToken<'reader> {
        let source_token = self.peek_token();
        self.skip_token();
        source_token
    }

    fn is_mark_next(&self, mark_kind: MarkKind) -> bool {
        self.peek_token().is_mark(mark_kind)
    }

    fn create_error(
        &self,
        error_kind: ErrorKind,
        error_message: String,
        line_number: u32,
    ) -> ScriptError {
        ScriptError::create_error(error_kind, error_message, self.file_name, line_number)
    }

    /// The error for a token that doesn't fit where it is: what it is,
    /// if nphp doesn't understand it, or a syntax error.
    fn create_unexpected_error(
        &self,
        source_token: &SourceToken,
        expected_text: &str,
    ) -> ScriptError {
        let line_number = source_token.line_number;
        match &source_token.token_kind {
            // Where a value starts, it is an array's (epic 18).
            TokenKind::PunctuationMark(mark!("[")) if expected_text == "a value" => self
                .create_error(
                    ErrorKind::NotSupported,
                    "the operator \"[\"".to_string(),
                    line_number,
                ),
            TokenKind::UnknownOperator(operator_text) => self.create_error(
                ErrorKind::NotSupported,
                format!("the operator \"{operator_text}\""),
                line_number,
            ),
            TokenKind::NameWord(name_word)
                if !matches!(expected_text, "\":\"" | "\"(\"" | "\"while\"")
                    || source_token.word_kind == word!("instanceof") =>
            {
                self.create_name_error(name_word, line_number)
            }
            other_kind => self.create_error(
                ErrorKind::SyntaxMistake,
                format!(
                    "unexpected {}, expecting {expected_text}",
                    describe_token(other_kind)
                ),
                line_number,
            ),
        }
    }

    /// The error for a name nphp doesn't understand (the next token): a
    /// keyword, a function, or a constant.
    fn create_name_error(&self, name_word: &str, line_number: u32) -> ScriptError {
        let word_kind = WordKind::find_kind(name_word);
        if matches!(word_kind.find_text(), "and" | "or" | "xor") {
            return self.create_error(
                ErrorKind::SyntaxMistake,
                format!("unexpected \"{name_word}\", expecting a value"),
                line_number,
            );
        }
        if word_kind.starts_block() {
            return self.create_error(
                ErrorKind::SyntaxMistake,
                format!("unexpected \"{name_word}\""),
                line_number,
            );
        }
        let error_message = if word_kind.is_keyword() {
            format!("the keyword \"{name_word}\"")
        } else if self.peek_next_token().is_mark(mark!("(")) {
            format!("the function \"{name_word}()\" here")
        } else {
            format!("the name \"{name_word}\"")
        };
        self.create_error(ErrorKind::NotSupported, error_message, line_number)
    }

    fn expect_mark(&mut self, mark_kind: MarkKind) -> Result<u32, ScriptError> {
        if self.is_mark_next(mark_kind) {
            Ok(self.take_line())
        } else {
            Err(self.create_unexpected_error(
                self.peek_token(),
                &format!("\"{}\"", mark_kind.find_text()),
            ))
        }
    }

    /// Goes one level deeper, or refuses a script that nests too deep.
    fn enter_nesting(&mut self, line_number: u32) -> Result<(), ScriptError> {
        if self.nesting_depth >= MAX_NESTING_DEPTH {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                format!("nesting deeper than {MAX_NESTING_DEPTH} levels"),
                line_number,
            ));
        }
        self.nesting_depth += 1;
        Ok(())
    }

    fn leave_nesting(&mut self) {
        self.nesting_depth -= 1;
    }

    /// Statements up to `list_end`.
    fn parse_statement_list(
        &mut self,
        list_end: ListEnd,
    ) -> Result<Vec<ScriptStatement>, ScriptError> {
        let mut statement_list = Vec::new();
        self.add_statements(list_end, &mut statement_list)?;
        // Every list stays until the whole program is read.
        statement_list.shrink_to_fit();
        Ok(statement_list)
    }

    /// Adds the statements up to `list_end` to `statement_list`.
    fn add_statements(
        &mut self,
        list_end: ListEnd,
        statement_list: &mut Vec<ScriptStatement>,
    ) -> Result<(), ScriptError> {
        loop {
            let source_token = self.peek_token();
            match (&source_token.token_kind, list_end) {
                (TokenKind::FileEnd, ListEnd::FileEnd) => return Ok(()),
                (TokenKind::FileEnd, _) => {
                    let expected_text = match list_end {
                        ListEnd::EndWords(end_words) => end_words[end_words.len() - 1].find_text(),
                        ListEnd::CaseEnd { has_braces: false } => "endswitch",
                        _ => "}",
                    };
                    return Err(self.create_error(
                        ErrorKind::SyntaxMistake,
                        format!("unexpected end of file, expecting \"{expected_text}\""),
                        source_token.line_number,
                    ));
                }
                (TokenKind::PunctuationMark(mark!("}")), ListEnd::CloseBrace) => {
                    self.skip_token();
                    return Ok(());
                }
                (TokenKind::PunctuationMark(mark!("}")), ListEnd::CaseEnd { has_braces: true }) => {
                    return Ok(());
                }
                (TokenKind::NameWord(_), ListEnd::EndWords(end_words))
                    if end_words.contains(&source_token.word_kind) =>
                {
                    return Ok(());
                }
                (TokenKind::NameWord(_), ListEnd::CaseEnd { has_braces })
                    if source_token.word_kind == word!("case")
                        || source_token.word_kind == word!("default")
                        || (!has_braces && source_token.word_kind == word!("endswitch")) =>
                {
                    return Ok(());
                }
                _ => self.parse_statement(statement_list)?,
            }
        }
    }

    /// One statement, as the statements it stands for: none for an empty
    /// one (`;`, or `?>` alone), one `echo` for each value of an `echo`.
    fn parse_statement(
        &mut self,
        statement_list: &mut Vec<ScriptStatement>,
    ) -> Result<(), ScriptError> {
        let source_token = self.peek_token();
        let word_kind = source_token.word_kind;
        let is_at_start = self.is_at_start
            && match &source_token.token_kind {
                TokenKind::CloseTag | TokenKind::PunctuationMark(mark!(";")) => true,
                TokenKind::NameWord(_) => word_kind == word!("declare"),
                _ => false,
            };
        self.is_at_start = is_at_start;
        match &source_token.token_kind {
            TokenKind::NameWord(name_word)
                if self.peek_next_token().is_mark(mark!(":")) && word_kind.is_free() =>
            {
                self.skip_token();
                self.skip_token();
                statement_list.push(self.place_label(name_word, source_token.line_number)?);
                Ok(())
            }
            TokenKind::InlineText(text_bytes) => {
                let text_bytes = text_bytes.clone();
                self.skip_token();
                statement_list.push(ScriptStatement::PrintText(text_bytes));
                Ok(())
            }
            TokenKind::CloseTag | TokenKind::PunctuationMark(mark!(";")) => {
                self.skip_token();
                Ok(())
            }
            TokenKind::PunctuationMark(mark!("{")) => {
                self.skip_token();
                self.enter_nesting(source_token.line_number)?;
                let is_only_braces = self.brace_depth == self.block_depth;
                self.brace_depth += u32::from(is_only_braces);
                self.block_depth += 1;
                self.add_statements(ListEnd::CloseBrace, statement_list)?;
                self.block_depth -= 1;
                self.brace_depth -= u32::from(is_only_braces);
                self.leave_nesting();
                Ok(())
            }
            TokenKind::NameWord(_) if word_kind == word!("echo") => {
                self.skip_token();
                loop {
                    let echo_value = self.parse_expression()?;
                    // PHP names the line of the value's last token.
                    let line_number =
                        self.token_items[self.token_offset.saturating_sub(1)].line_number;
                    statement_list.push(ScriptStatement::EchoValue {
                        echo_value,
                        line_number,
                    });
                    if !self.is_mark_next(mark!(",")) {
                        break;
                    }
                    self.skip_token();
                }
                self.expect_statement_end()?;
                Ok(())
            }
            TokenKind::NameWord(_) if word_kind == word!("for") => {
                self.skip_token();
                statement_list.push(self.parse_for_loop(source_token.line_number)?);
                Ok(())
            }
            TokenKind::NameWord(_) if word_kind == word!("if") => {
                self.skip_token();
                statement_list.push(self.parse_if_branch(source_token.line_number)?);
                Ok(())
            }
            TokenKind::NameWord(_)
                if word_kind == word!("function") && !self.is_closure_next(1) =>
            {
                self.skip_token();
                statement_list.extend(self.parse_function_declaration(source_token.line_number)?);
                Ok(())
            }
            TokenKind::NameWord(_) if word_kind == word!("return") => {
                self.skip_token();
                statement_list.push(self.parse_return()?);
                Ok(())
            }
            TokenKind::NameWord(_) if word_kind == word!("unset") => {
                self.skip_token();
                statement_list.extend(self.parse_unset()?);
                self.expect_statement_end()
            }
            TokenKind::NameWord(_) if word_kind == word!("global") => {
                self.skip_token();
                self.parse_global(statement_list)
            }
            TokenKind::NameWord(_)
                if word_kind == word!("static")
                    && matches!(
                        self.peek_next_token().token_kind,
                        TokenKind::VariableName(_) | TokenKind::PunctuationMark(mark!("$"))
                    ) =>
            {
                self.skip_token();
                self.parse_static(statement_list)
            }
            TokenKind::CastMark("void") => {
                self.skip_token();
                let script_expression = self.parse_expression()?;
                self.expect_statement_end()?;
                statement_list.push(ScriptStatement::EvaluateExpression(script_expression));
                Ok(())
            }
            TokenKind::NameWord(_) if word_kind == word!("while") => {
                self.skip_token();
                self.enter_nesting(source_token.line_number)?;
                let condition_value = self.parse_condition()?;
                let body_list = self.parse_loop_body(const { &[word!("endwhile")] })?;
                self.leave_nesting();
                statement_list.push(ScriptStatement::WhileLoop {
                    condition_value,
                    body_list,
                    line_number: source_token.line_number,
                });
                Ok(())
            }
            TokenKind::NameWord(_) if word_kind == word!("foreach") => {
                self.skip_token();
                statement_list.push(self.parse_array_walk(source_token.line_number)?);
                Ok(())
            }
            TokenKind::NameWord(_) if word_kind == word!("do") => {
                self.skip_token();
                statement_list.push(self.parse_do_loop(source_token.line_number)?);
                Ok(())
            }
            TokenKind::NameWord(_) if word_kind == word!("switch") => {
                self.skip_token();
                statement_list.push(self.parse_switch(source_token.line_number)?);
                Ok(())
            }
            TokenKind::NameWord(_)
                if word_kind == word!("break") || word_kind == word!("continue") =>
            {
                self.skip_token();
                statement_list.push(self.parse_level_jump(word_kind == word!("continue"))?);
                Ok(())
            }
            TokenKind::NameWord(_) if word_kind == word!("goto") => {
                self.skip_token();
                statement_list.push(self.parse_goto()?);
                Ok(())
            }
            TokenKind::NameWord(_)
                if word_kind == word!("const")
                    && self.block_depth == 0
                    && self.running_function.is_none() =>
            {
                self.skip_token();
                statement_list.extend(self.parse_const_list()?);
                Ok(())
            }
            TokenKind::NameWord(name_word) if word_kind == word!("const") => Err(self
                .create_error(
                    ErrorKind::SyntaxMistake,
                    format!("unexpected \"{name_word}\""),
                    source_token.line_number,
                )),
            TokenKind::NameWord(_) if word_kind == word!("declare") => {
                self.skip_token();
                self.parse_declare(is_at_start && self.running_function.is_none())?;
                Ok(())
            }
            _ => {
                let script_expression = self.parse_expression()?;
                self.expect_statement_end()?;
                statement_list.push(ScriptStatement::EvaluateExpression(script_expression));
                Ok(())
            }
        }
    }

    /// After `global`: `$name, $other;`, as one statement each.
    fn parse_global(
        &mut self,
        statement_list: &mut Vec<ScriptStatement>,
    ) -> Result<(), ScriptError> {
        loop {
            let name_token = self.peek_token();
            let line_number = name_token.line_number;
            let variable_name = match &name_token.token_kind {
                TokenKind::VariableName(variable_name) => variable_name.to_string(),
                TokenKind::PunctuationMark(mark!("$")) => {
                    match self.parse_global_name(line_number, statement_list)? {
                        Some(variable_name) => variable_name,
                        None if !self.is_mark_next(mark!(",")) => return self.expect_list_end(),
                        None => {
                            self.skip_token();
                            continue;
                        }
                    }
                }
                _ => return Err(self.create_unexpected_error(name_token, "a variable")),
            };
            if matches!(name_token.token_kind, TokenKind::VariableName(_)) {
                self.skip_token();
            }
            let variable_name = &variable_name[..];
            self.check_linked_name(variable_name, "global")?;
            // PHP makes a variable of that name, which nothing can read.
            if variable_name != "GLOBALS" {
                self.program_reader.uses_references = true;
                self.program_reader.links_globals = true;
                self.add_global(variable_name, line_number, statement_list);
            }
            if !self.is_mark_next(mark!(",")) {
                return self.expect_list_end();
            }
            self.skip_token();
        }
    }

    /// `$$name` or `${<name>}` after `global`: the name when it is written
    /// in the script (`${'name'}`), else the statement that links the
    /// variables that have it.
    fn parse_global_name(
        &mut self,
        line_number: u32,
        statement_list: &mut Vec<ScriptStatement>,
    ) -> Result<Option<String>, ScriptError> {
        let name_value = match self.parse_primary()? {
            ScriptExpression::VariableByName { name_value, .. } => name_value,
            ScriptExpression::VariableRead { variable_slot, .. } => {
                let scope_names = &self.program_reader.find_scope().variable_names;
                return Ok(scope_names.find_name(variable_slot).map(String::from));
            }
            _ => {
                return Err(self.create_error(
                    ErrorKind::SyntaxMistake,
                    "unexpected value, expecting a variable".to_string(),
                    line_number,
                ));
            }
        };
        self.program_reader.uses_references = true;
        self.program_reader.mark_any_variable();
        self.program_reader.scope_items[0].finds_variables_by_name = true;
        self.program_reader.uses_globals = true;
        self.program_reader.note_shared_name();
        statement_list.push(ScriptStatement::EvaluateExpression(
            ScriptExpression::LinkNames {
                name_value,
                line_number,
            },
        ));
        Ok(None)
    }

    /// After `static`: `$name = <value>, $other;`, as one statement each.
    fn parse_static(
        &mut self,
        statement_list: &mut Vec<ScriptStatement>,
    ) -> Result<(), ScriptError> {
        loop {
            let name_token = self.peek_token();
            let line_number = name_token.line_number;
            let TokenKind::VariableName(variable_name) = &name_token.token_kind else {
                return Err(self.create_unexpected_error(name_token, "a variable"));
            };
            self.skip_token();
            self.check_linked_name(variable_name, "static")?;
            if variable_name == "GLOBALS" {
                return Err(self.create_error(
                    ErrorKind::NotSupported,
                    "a static variable named $GLOBALS".to_string(),
                    line_number,
                ));
            }
            self.program_reader.uses_references = true;
            let variable_slot = self.program_reader.find_variable_slot(variable_name);
            let initial_value = if self.is_mark_next(mark!("=")) {
                self.skip_token();
                self.parse_expression()?
            } else {
                ScriptExpression::ConstantValue(ScriptConstant::NullValue)
            };
            let static_slot_items = match self.running_function {
                Some(_) => &mut self.program_reader.find_scope().static_slot_items,
                None => &mut self.static_slot_items,
            };
            if !static_slot_items.add_slot(variable_slot) {
                return Err(self.create_error(
                    ErrorKind::DeclarationMistake,
                    format!("Duplicate declaration of static variable ${variable_name}"),
                    line_number,
                ));
            }
            if self.program_reader.is_eval_code
                || self.program_reader.find_scope().closure_statics.is_some()
            {
                statement_list.extend(self.create_static(
                    variable_slot,
                    initial_value,
                    line_number,
                ));
                if !self.is_mark_next(mark!(",")) {
                    return self.expect_list_end();
                }
                self.skip_token();
                continue;
            }
            #[cfg(not(nphp_runtime))]
            {
                // One slot for its value, and one for whether it has its
                // first.
                let static_index = self.program_reader.static_count;
                self.program_reader.static_count += 2;
                self.add_linked(
                    variable_name,
                    (
                        LinkedPlace::StaticVariable(static_index),
                        Some(initial_value),
                    ),
                    statement_list,
                );
            }
            if !self.is_mark_next(mark!(",")) {
                return self.expect_list_end();
            }
            self.skip_token();
        }
    }

    /// `static $name = <value>;` where no slot of the program's own frame
    /// keeps the value: a variable with a name no script can write does,
    /// and the statement gives `$name` a reference to it. In a closure,
    /// which has one of its own for each closure made, that is one it
    /// takes along; in a function that code arriving while the script runs
    /// declares, one of the script's own, which lives as long as the
    /// function; in that code itself, whose `static` variables are new each
    /// time it runs, one of its scope.
    fn create_static(
        &mut self,
        variable_slot: usize,
        initial_value: ScriptExpression,
        line_number: u32,
    ) -> Vec<ScriptStatement> {
        let mut statement_list = Vec::new();
        let is_closure = self.program_reader.find_scope().closure_statics.is_some();
        let value_place = if is_closure && is_written_value(&initial_value) {
            let value_slot = self.add_closure_static(initial_value);
            ScriptExpression::VariableRead {
                variable_slot: value_slot,
                line_number,
            }
        } else {
            // Its first value is worked out once, by the first call that
            // comes here: the second variable says whether it was.
            let [value_place, ready_place] = [(); 2].map(|()| self.add_static_place(line_number));
            statement_list.push(ScriptStatement::IfBranch {
                branch_items: vec![ConditionBranch {
                    condition_value: ScriptExpression::NotValue(Box::new(
                        ScriptExpression::CheckPresent {
                            checked_items: vec![ready_place.clone()],
                        },
                    )),
                    body_list: [
                        (value_place.clone(), initial_value),
                        (
                            ready_place,
                            ScriptExpression::ConstantValue(ScriptConstant::BooleanValue(true)),
                        ),
                    ]
                    .into_iter()
                    .map(|(written_place, written_value)| {
                        create_write_step(written_place, written_value)
                    })
                    .collect(),
                }],
                else_list: Vec::new(),
            });
            value_place
        };
        statement_list.extend(create_link_step(variable_slot, value_place, line_number));
        statement_list
    }

    /// One more variable that keeps a value for a `static` one, with none
    /// yet: how it is read.
    fn add_static_place(&mut self, line_number: u32) -> ScriptExpression {
        let is_closure = self.program_reader.find_scope().closure_statics.is_some();
        if is_closure {
            let variable_slot =
                self.add_closure_static(ScriptExpression::ConstantValue(ScriptConstant::NullValue));
            return ScriptExpression::VariableRead {
                variable_slot,
                line_number,
            };
        }
        let static_name = format!(
            "{}{}",
            crate::value_rules::CLOSURE_STATIC_MARK,
            take_static_number()
        );
        if self.running_function.is_none() {
            let variable_slot = self
                .program_reader
                .find_scope()
                .variable_names
                .add_name(&static_name);
            return ScriptExpression::VariableRead {
                variable_slot,
                line_number,
            };
        }
        let name_value =
            ScriptExpression::ConstantValue(ScriptConstant::TextBytes(static_name.into_bytes()));
        ScriptExpression::VariableByName {
            name_value: Box::new(self.program_reader.create_global_name(name_value)),
            line_number,
        }
    }

    /// One more reference the closure being read has of its own; gives its
    /// slot, whose name no script can write.
    fn add_closure_static(&mut self, start_value: ScriptExpression) -> usize {
        let function_scope = self.program_reader.find_scope();
        let closure_statics = function_scope.closure_statics.get_or_insert_default();
        let static_name = format!(
            "{}{}",
            crate::value_rules::CLOSURE_STATIC_MARK,
            closure_statics.len()
        );
        let static_slot = function_scope.variable_names.add_name(&static_name);
        closure_statics.push((static_slot, start_value));
        static_slot
    }

    /// `global $name;`.
    fn add_global(
        &mut self,
        variable_name: &str,
        line_number: u32,
        statement_list: &mut Vec<ScriptStatement>,
    ) {
        #[cfg(not(nphp_runtime))]
        if !self.program_reader.is_eval_code {
            let global_index = self.program_reader.find_global_index(variable_name);
            self.program_reader.uses_globals = true;
            self.add_linked(
                variable_name,
                (LinkedPlace::GlobalVariable(global_index), None),
                statement_list,
            );
            return;
        }
        let name_value =
            ScriptExpression::ConstantValue(ScriptConstant::TextBytes(variable_name.into()));
        let global_place = ScriptExpression::VariableByName {
            name_value: Box::new(self.program_reader.create_global_name(name_value)),
            line_number,
        };
        let variable_slot = self.program_reader.find_variable_slot(variable_name);
        statement_list.extend(create_link_step(variable_slot, global_place, line_number));
    }

    #[cfg(not(nphp_runtime))]
    fn add_linked(
        &mut self,
        variable_name: &str,
        (linked_place, initial_value): (LinkedPlace, Option<ScriptExpression>),
        statement_list: &mut Vec<ScriptStatement>,
    ) {
        self.program_reader.links_variables = true;
        statement_list.push(ScriptStatement::LinkVariable(Box::new(LinkedVariable {
            variable_slot: self.program_reader.find_variable_slot(variable_name),
            linked_place,
            initial_value,
            shared_target: None,
        })));
    }

    fn check_linked_name(&self, variable_name: &str, link_word: &str) -> Result<(), ScriptError> {
        if variable_name != "this" {
            return Ok(());
        }
        let line_number = self.token_items[self.token_offset - 1].line_number;
        Err(self.create_error(
            ErrorKind::DeclarationMistake,
            format!("Cannot use $this as {link_word} variable"),
            line_number,
        ))
    }

    /// The end of a statement where `,` could go on.
    fn expect_list_end(&mut self) -> Result<(), ScriptError> {
        match self.peek_token().token_kind {
            TokenKind::PunctuationMark(mark!(";")) | TokenKind::CloseTag => {
                self.expect_statement_end()
            }
            _ => Err(self.create_unexpected_error(self.peek_token(), "\",\" or \";\"")),
        }
    }

    /// [`Self::create_assign_target`], which notes that the scope changes an
    /// array or a string in place.
    fn create_changed_target(
        &mut self,
        primary_value: ScriptExpression,
        key_items: Vec<OffsetKey>,
    ) -> Result<(AssignTarget, u32), (ScriptExpression, Vec<OffsetKey>)> {
        let changed_target = self.create_assign_target(primary_value, key_items);
        if let Ok((AssignTarget::TextOffset { .. }, _)) = changed_target {
            self.program_reader.find_unset_scope().changes_in_place = true;
        }
        changed_target
    }

    /// After `unset`: `(<variable>, <variable>)`, as one statement each.
    fn parse_unset(&mut self) -> Result<Vec<ScriptStatement>, ScriptError> {
        self.expect_mark(mark!("("))?;
        let mut statement_list = Vec::new();
        loop {
            self.refuse_globals_append("Cannot use [] for unsetting")?;
            let (assign_target, line_number) = self.parse_unset_target()?;
            match &assign_target {
                AssignTarget::VariableSlot(variable_slot) => {
                    self.program_reader
                        .find_unset_scope()
                        .slot_items
                        .add_slot(*variable_slot);
                }
                AssignTarget::NamedVariable { name_value, .. } => match **name_value {
                    ScriptExpression::GlobalName { global_index, .. } => {
                        self.program_reader.mark_global_unset(global_index);
                    }
                    _ => self.program_reader.mark_any_unset(),
                },
                // The variable itself stays.
                AssignTarget::TextOffset { .. }
                | AssignTarget::ElementList { .. }
                | AssignTarget::SharedTarget(_) => {}
            }
            statement_list.push(ScriptStatement::UnsetVariable {
                assign_target,
                line_number,
            });
            if self.is_mark_next(mark!(",")) {
                self.skip_token();
                if !self.is_mark_next(mark!(")")) {
                    continue;
                }
            }
            self.expect_mark(mark!(")"))?;
            return Ok(statement_list);
        }
    }

    /// A variable `unset` names, with its offsets, and its line.
    fn parse_unset_target(&mut self) -> Result<(AssignTarget, u32), ScriptError> {
        let start_token = self.peek_token();
        let refuse_target = |file_parser: &Self, error_message: &str| {
            file_parser.create_error(
                ErrorKind::DeclarationMistake,
                error_message.to_string(),
                start_token.line_number,
            )
        };
        let is_bare_value = !self.is_mark_next(mark!("("));
        if matches!(
            start_token.token_kind,
            TokenKind::IntegerLiteral(_)
                | TokenKind::FloatLiteral(_)
                | TokenKind::PunctuationMark(mark!("++") | mark!("--") | mark!(")") | mark!(","))
        ) {
            return Err(self.create_unexpected_error(start_token, "a variable"));
        }
        let primary_value = self.parse_primary()?;
        let key_items = self.parse_key_list()?;
        if self.is_mark_next(mark!("(")) {
            // `unset($name())`: of what a call gives.
            self.parse_argument_list()?;
            return Err(if self.is_mark_next(mark!("[")) {
                self.create_error(
                    ErrorKind::NotSupported,
                    "unset of an offset of what a call gives".to_string(),
                    start_token.line_number,
                )
            } else {
                refuse_target(self, "Can't use function return value in write context")
            });
        }
        if !is_bare_value && key_items.is_empty() {
            return Err(self.create_unexpected_error(self.peek_token(), "\"[\""));
        }
        if key_items
            .iter()
            .any(|offset_key| offset_key.key_value.is_none())
        {
            return Err(refuse_target(self, "Cannot use [] for unsetting"));
        }
        if matches!(&start_token.token_kind, TokenKind::VariableName(variable_name) if variable_name == "this")
            && key_items.is_empty()
            || matches!(&primary_value, ScriptExpression::VariableByName { name_value, .. }
                if matches!(&**name_value, ScriptExpression::ConstantValue(ScriptConstant::TextBytes(name_bytes)) if name_bytes == b"this"))
                && key_items.is_empty()
        {
            return Err(refuse_target(self, "Cannot unset $this"));
        }
        self.refuse_whole_globals(&primary_value, start_token.line_number)?;
        self.create_changed_target(primary_value, key_items)
            .map_err(|(written_value, key_items)| {
                let is_call = matches!(
                    written_value,
                    ScriptExpression::CallFunction { .. }
                        | ScriptExpression::CallByName { .. }
                        | ScriptExpression::NamedCall(_)
                );
                match (is_call, key_items.is_empty()) {
                    (true, true) => {
                        refuse_target(self, "Can't use function return value in write context")
                    }
                    (true, false) => self.create_error(
                        ErrorKind::NotSupported,
                        "unset of an offset of what a call gives".to_string(),
                        start_token.line_number,
                    ),
                    (false, true) => self.create_unexpected_error(start_token, "a variable"),
                    (false, false) => {
                        refuse_target(self, "Cannot use temporary expression in write context")
                    }
                }
            })
    }

    /// PHP's error for `$GLOBALS[]` as all that `isset`, `empty` or
    /// `unset` is given; anywhere else it is [`Self::parse_globals`]'s.
    fn refuse_globals_append(&self, error_message: &str) -> Result<(), ScriptError> {
        let mut next_tokens = self.token_items[self.token_offset..]
            .iter()
            .skip_while(|source_token| source_token.is_mark(mark!("(")));
        let is_globals_append = next_tokens.next().is_some_and(|source_token| {
            matches!(&source_token.token_kind, TokenKind::VariableName(variable_name)
                if is_globals_name(variable_name))
        }) && next_tokens
            .next()
            .is_some_and(|source_token| source_token.is_mark(mark!("[")))
            && next_tokens
                .next()
                .is_some_and(|source_token| source_token.is_mark(mark!("]")))
            && next_tokens.next().is_some_and(|source_token| {
                source_token.is_mark(mark!(")")) || source_token.is_mark(mark!(","))
            });
        if !is_globals_append {
            return Ok(());
        }
        Err(self.create_error(
            ErrorKind::DeclarationMistake,
            error_message.to_string(),
            self.peek_token().line_number,
        ))
    }

    /// After `isset`: `(<variable>, <variable>)`.
    fn parse_isset(&mut self) -> Result<ScriptExpression, ScriptError> {
        let start_line = self.expect_mark(mark!("("))?;
        self.enter_nesting(start_line)?;
        let mut checked_items = Vec::new();
        loop {
            let line_number = self.peek_token().line_number;
            self.refuse_globals_append("Cannot use [] for reading")?;
            let mut checked_value = self.parse_expression()?;
            if matches!(checked_value, ScriptExpression::ListGlobals { .. }) {
                // It is always there.
                checked_value = ScriptExpression::ConstantValue(ScriptConstant::BooleanValue(true));
            } else if !matches!(
                checked_value,
                ScriptExpression::VariableRead { .. }
                    | ScriptExpression::VariableByName { .. }
                    | ScriptExpression::ReadOffset { .. }
            ) {
                return Err(self.create_error(
                    ErrorKind::DeclarationMistake,
                    "Cannot use isset() on the result of an expression (you can use \"null !== expression\" instead)".to_string(),
                    line_number,
                ));
            }
            checked_items.push(checked_value);
            if self.is_mark_next(mark!(",")) {
                self.skip_token();
                if !self.is_mark_next(mark!(")")) {
                    continue;
                }
            }
            self.expect_mark(mark!(")"))?;
            self.leave_nesting();
            return Ok(ScriptExpression::CheckPresent { checked_items });
        }
    }

    /// After `empty`: `(<value>)`.
    fn parse_empty(&mut self) -> Result<ScriptExpression, ScriptError> {
        self.expect_mark(mark!("("))?;
        self.refuse_globals_append("Cannot use [] for reading")?;
        let checked_value = self.parse_expression()?;
        self.expect_mark(mark!(")"))?;
        Ok(ScriptExpression::CheckEmpty(Box::new(checked_value)))
    }

    /// After a cast: the value it makes another kind of.
    fn parse_cast(
        &mut self,
        cast_name: &'static str,
        line_number: u32,
    ) -> Result<ScriptExpression, ScriptError> {
        let Some(cast_kind) = CastKind::find_kind(cast_name) else {
            let (error_kind, error_message) = match cast_name {
                "unset" => (
                    ErrorKind::DeclarationMistake,
                    "The (unset) cast is no longer supported".to_string(),
                ),
                "void" => (
                    ErrorKind::SyntaxMistake,
                    "unexpected token \"(void)\"".to_string(),
                ),
                _ => (
                    ErrorKind::NotSupported,
                    format!("the cast \"({cast_name})\""),
                ),
            };
            return Err(self.create_error(error_kind, error_message, line_number));
        };
        self.enter_nesting(line_number)?;
        let inner_value = self.parse_unary()?;
        self.leave_nesting();
        Ok(ScriptExpression::CastValue {
            cast_kind,
            inner_value: Box::new(inner_value),
            line_number: self.find_value_end_line().max(line_number),
        })
    }

    /// After `return`: a value or none, then the end of the statement.
    /// In a function's body it ends the function; at a file's top level,
    /// the file (the script, for its own file).
    fn parse_return(&mut self) -> Result<ScriptStatement, ScriptError> {
        let return_value = match self.peek_token().token_kind {
            TokenKind::PunctuationMark(mark!(";")) | TokenKind::CloseTag => None,
            _ if self.gives_reference
                && let Some(open_count) = self.find_added_element() =>
            {
                Some(self.parse_added_element(open_count)?)
            }
            _ => Some(self.parse_expression()?),
        };
        // PHP names the line of the value's last token.
        let line_number = self.token_items[self.token_offset.saturating_sub(1)].line_number;
        self.check_returned_type(return_value.as_ref(), line_number)?;
        self.expect_statement_end()?;
        let return_value = match self.gives_reference {
            true if !return_value
                .as_ref()
                .is_some_and(ScriptExpression::is_shared_element) =>
            {
                Some(self.share_returned(return_value, line_number)?)
            }
            _ => return_value,
        };
        Ok(ScriptStatement::ReturnValue {
            return_value,
            line_number,
        })
    }

    /// Whether the value of a `return` is an element it adds, and nothing
    /// else (`$list[]`, `($list['name'][])`): how many `(` it starts with.
    fn find_added_element(&self) -> Option<usize> {
        let mut token_kinds = self.token_items[self.token_offset..]
            .iter()
            .map(|source_token| &source_token.token_kind)
            .peekable();
        let mut open_count = 0;
        while token_kinds
            .next_if(|token_kind| matches!(token_kind, TokenKind::PunctuationMark(mark!("("))))
            .is_some()
        {
            open_count += 1;
        }
        while token_kinds
            .next_if(|token_kind| matches!(token_kind, TokenKind::PunctuationMark(mark!("$"))))
            .is_some()
        {}
        if !matches!(token_kinds.next(), Some(TokenKind::VariableName(_))) {
            return None;
        }
        let mut adds_element = false;
        while token_kinds
            .next_if(|token_kind| matches!(token_kind, TokenKind::PunctuationMark(mark!("["))))
            .is_some()
        {
            adds_element |= matches!(
                token_kinds.peek(),
                Some(TokenKind::PunctuationMark(mark!("]")))
            );
            let mut depth_count = 1usize;
            while depth_count > 0 {
                match token_kinds.next()? {
                    TokenKind::PunctuationMark(mark!("[") | mark!("(") | mark!("{"))
                    | TokenKind::TemplateCurly
                    | TokenKind::TemplateDollar(_) => depth_count += 1,
                    TokenKind::PunctuationMark(mark!("]") | mark!(")") | mark!("}")) => {
                        depth_count -= 1;
                    }
                    _ => {}
                }
            }
        }
        for _ in 0..open_count {
            token_kinds.next_if(|token_kind| {
                matches!(token_kind, TokenKind::PunctuationMark(mark!(")")))
            })?;
        }
        (adds_element
            && matches!(
                token_kinds.next(),
                Some(TokenKind::PunctuationMark(mark!(";")) | TokenKind::CloseTag)
            ))
        .then_some(open_count)
    }

    /// The element [`Self::find_added_element`] found.
    fn parse_added_element(&mut self, open_count: usize) -> Result<ScriptExpression, ScriptError> {
        let line_number = self.peek_token().line_number;
        for _ in 0..open_count {
            self.expect_mark(mark!("("))?;
        }
        let shared_target = self.parse_shared_value(line_number)?;
        for _ in 0..open_count {
            self.expect_mark(mark!(")"))?;
        }
        let Ok(element_target) = shared_target else {
            unreachable!("a variable with keys is no call");
        };
        self.program_reader.find_unset_scope().changes_in_place = true;
        Ok(ScriptExpression::ShareElement {
            element_target,
            is_argument: false,
        })
    }

    /// What `return` gives in a function that gives a reference: a
    /// variable or an element itself.
    fn share_returned(
        &mut self,
        return_value: Option<ScriptExpression>,
        line_number: u32,
    ) -> Result<ScriptExpression, ScriptError> {
        let return_value =
            return_value.unwrap_or(ScriptExpression::ConstantValue(ScriptConstant::NullValue));
        let shared_value = self.share_expression(return_value)?;
        Ok(match shared_value.is_shared_element() {
            true => shared_value,
            false => create_shared_call(shared_value, SharedUse::GivenReference, line_number),
        })
    }

    /// Whether a `return` with this value, or with none, may be in the
    /// function being read, by the type of what it returns.
    fn check_returned_type(
        &self,
        return_value: Option<&ScriptExpression>,
        line_number: u32,
    ) -> Result<(), ScriptError> {
        let Some(returned_type) = self.returned_type else {
            return Ok(());
        };
        let error_message = match return_value {
            _ if returned_type == TypeSet::NEVER_TYPE => {
                "A never-returning function must not return"
            }
            Some(ScriptExpression::ConstantValue(ScriptConstant::NullValue))
                if returned_type == TypeSet::VOID_TYPE =>
            {
                "A void function must not return a value (did you mean \"return;\" instead of \"return null;\"?)"
            }
            Some(_) if returned_type == TypeSet::VOID_TYPE => {
                "A void function must not return a value"
            }
            None if returned_type.has_types(TypeSet::NULL_TYPE) => {
                "A function with return type must return a value (did you mean \"return null;\" instead of \"return;\"?)"
            }
            None if returned_type != TypeSet::VOID_TYPE => {
                "A function with return type must return a value"
            }
            _ => return Ok(()),
        };
        Err(self.create_error(
            ErrorKind::DeclarationMistake,
            error_message.to_string(),
            line_number,
        ))
    }

    /// `;` or `?>`, which ends a statement too.
    fn expect_statement_end(&mut self) -> Result<(), ScriptError> {
        match self.peek_token().token_kind {
            TokenKind::PunctuationMark(mark!(";")) | TokenKind::CloseTag => {
                self.skip_token();
                Ok(())
            }
            _ => Err(self.create_unexpected_error(self.peek_token(), "\";\"")),
        }
    }

    /// The statement after `if (...)`, `else` or a loop's head: a block in
    /// braces, or one statement without.
    fn parse_body(&mut self) -> Result<Vec<ScriptStatement>, ScriptError> {
        // A declaration is not a statement: PHP reads the start of a
        // closure here.
        let next_token = self.peek_next_token();
        if self.peek_token().word_kind == word!("function")
            && let TokenKind::NameWord(_) = &next_token.token_kind
        {
            return Err(self.create_error(
                ErrorKind::SyntaxMistake,
                format!(
                    "unexpected {}, expecting \"(\"",
                    describe_token(&next_token.token_kind)
                ),
                next_token.line_number,
            ));
        }
        self.block_depth += 1;
        let mut statement_list = Vec::new();
        self.parse_statement(&mut statement_list)?;
        self.block_depth -= 1;
        Ok(statement_list)
    }

    /// After the `:` of a head: the statements up to one of `end_words`.
    fn parse_colon_body(
        &mut self,
        end_words: &'static [WordKind],
    ) -> Result<Vec<ScriptStatement>, ScriptError> {
        self.expect_mark(mark!(":"))?;
        self.block_depth += 1;
        let statement_list = self.parse_statement_list(ListEnd::EndWords(end_words))?;
        self.block_depth -= 1;
        Ok(statement_list)
    }

    /// A loop's body: [`Self::parse_body`], or `: ... <end word>;`.
    fn parse_loop_body(
        &mut self,
        end_words: &'static [WordKind],
    ) -> Result<Vec<ScriptStatement>, ScriptError> {
        self.enter_level(false);
        let body_list = if self.is_mark_next(mark!(":")) {
            let body_list = self.parse_colon_body(end_words)?;
            self.skip_token();
            self.expect_statement_end()?;
            body_list
        } else {
            self.parse_body()?
        };
        self.control_scope.level_items.pop();
        Ok(body_list)
    }

    /// One loop or `switch` deeper, for `break`, `continue` and `goto`.
    fn enter_level(&mut self, is_switch: bool) {
        let level_number = self.control_scope.level_count;
        self.control_scope.level_count += 1;
        self.control_scope.level_items.push(ControlLevel {
            level_number,
            is_switch,
        });
    }

    /// After `if`: `(condition)` and a body, then any number of
    /// `elseif (condition)` or `else if (condition)` with theirs, and at
    /// most one `else`; or the form with `:`, up to `endif;`.
    fn parse_if_branch(&mut self, line_number: u32) -> Result<ScriptStatement, ScriptError> {
        self.enter_nesting(line_number)?;
        let mut branch_items = Vec::new();
        let mut else_list = Vec::new();
        // Whether the `if` read last may be in the form with `:`, which
        // `elseif` may not change to.
        let mut may_use_colon = true;
        loop {
            let condition_value = self.parse_condition()?;
            if may_use_colon && self.is_mark_next(mark!(":")) {
                let colon_branch = self.parse_colon_branch(condition_value)?;
                if branch_items.is_empty() {
                    self.leave_nesting();
                    return Ok(colon_branch);
                }
                else_list = vec![colon_branch];
                break;
            }
            let body_list = self.parse_body()?;
            branch_items.push(ConditionBranch {
                condition_value,
                body_list,
            });
            if self.is_word_next(word!("elseif")) {
                self.skip_token();
                may_use_colon = false;
                continue;
            }
            if !self.is_word_next(word!("else")) {
                break;
            }
            self.skip_token();
            if self.is_word_next(word!("if")) {
                self.skip_token();
                may_use_colon = true;
                continue;
            }
            else_list = self.parse_body()?;
            break;
        }
        self.leave_nesting();
        Ok(ScriptStatement::IfBranch {
            branch_items,
            else_list,
        })
    }

    /// After `if (condition)`: `: ... elseif (...): ... else: ... endif;`.
    fn parse_colon_branch(
        &mut self,
        condition_value: ScriptExpression,
    ) -> Result<ScriptStatement, ScriptError> {
        let mut next_condition = condition_value;
        let mut branch_items = Vec::new();
        let mut else_list = Vec::new();
        loop {
            let body_list =
                self.parse_colon_body(const { &[word!("elseif"), word!("else"), word!("endif")] })?;
            branch_items.push(ConditionBranch {
                condition_value: next_condition,
                body_list,
            });
            if self.is_word_next(word!("elseif")) {
                self.skip_token();
                next_condition = self.parse_condition()?;
                continue;
            }
            if self.is_word_next(word!("else")) {
                self.skip_token();
                else_list = self.parse_colon_body(const { &[word!("endif")] })?;
            }
            self.skip_token();
            self.expect_statement_end()?;
            return Ok(ScriptStatement::IfBranch {
                branch_items,
                else_list,
            });
        }
    }

    /// `(condition)` after `if`, `elseif`, `while` or `switch`.
    fn parse_condition(&mut self) -> Result<ScriptExpression, ScriptError> {
        self.expect_mark(mark!("("))?;
        let condition_value = self.parse_expression()?;
        self.expect_mark(mark!(")"))?;
        Ok(condition_value)
    }

    fn is_word_next(&self, word_kind: WordKind) -> bool {
        self.peek_token().word_kind == word_kind
    }

    /// After `do`: a body, then `while (condition);`.
    fn parse_do_loop(&mut self, line_number: u32) -> Result<ScriptStatement, ScriptError> {
        self.enter_nesting(line_number)?;
        self.enter_level(false);
        let body_list = self.parse_body()?;
        self.control_scope.level_items.pop();
        if !self.is_word_next(word!("while")) {
            return Err(self.create_unexpected_error(self.peek_token(), "\"while\""));
        }
        self.skip_token();
        let condition_value = self.parse_condition()?;
        self.expect_statement_end()?;
        self.leave_nesting();
        Ok(ScriptStatement::DoLoop {
            body_list,
            condition_value,
            line_number,
        })
    }

    /// After `for`: `(<start>; <condition>; <step>)` and the body.
    fn parse_for_loop(&mut self, line_number: u32) -> Result<ScriptStatement, ScriptError> {
        self.enter_nesting(line_number)?;
        self.expect_mark(mark!("("))?;
        let start_items = self.parse_loop_part(mark!(";"), false)?;
        let condition_items = self.parse_loop_part(mark!(";"), true)?;
        let step_items = self.parse_loop_part(mark!(")"), false)?;
        let body_list = self.parse_loop_body(const { &[word!("endfor")] })?;
        self.leave_nesting();
        Ok(ScriptStatement::ForLoop {
            start_items,
            condition_items,
            step_items,
            body_list,
            line_number,
        })
    }

    /// After `foreach`: `(<value> as <target>)`, or `(<value> as <key> =>
    /// <target>)`, and the body.
    fn parse_array_walk(&mut self, line_number: u32) -> Result<ScriptStatement, ScriptError> {
        self.enter_nesting(line_number)?;
        self.expect_mark(mark!("("))?;
        // PHP's warning is at the line the value starts at.
        let line_number = self.peek_token().line_number;
        let walked_value = self.parse_expression()?;
        if !self.is_word_next(word!("as")) {
            return Err(self.create_unexpected_error(self.peek_token(), "\"as\""));
        }
        self.skip_token();
        let first_line = self.peek_token().line_number;
        let is_pattern = self.is_pattern_next();
        let first_target = self.parse_element_target()?;
        let (value_target, key_target) = if self.is_mark_next(mark!("=>")) {
            let refused_text = match &first_target {
                _ if is_pattern => Some("Cannot use list as key element"),
                AssignTarget::SharedTarget(_) => Some("Key element cannot be a reference"),
                _ => None,
            };
            if let Some(refused_text) = refused_text {
                return Err(self.create_error(
                    ErrorKind::DeclarationMistake,
                    refused_text.to_string(),
                    first_line,
                ));
            }
            self.skip_token();
            (self.parse_element_target()?, Some(first_target))
        } else {
            (first_target, None)
        };
        self.expect_mark(mark!(")"))?;
        let walked_value = if value_target.has_shared_target() {
            // What a function that gives a reference gives is walked itself.
            match self.share_expression(walked_value)? {
                ScriptExpression::ShareVariable { variable_slot } => {
                    ScriptExpression::WalkVariable { variable_slot }
                }
                walked_value if walked_value.is_call_result() && !is_own_call(&walked_value) => {
                    create_shared_call(walked_value, SharedUse::TakenReference, line_number)
                }
                walked_value => walked_value,
            }
        } else {
            walked_value
        };
        let body_list = self.parse_loop_body(const { &[word!("endforeach")] })?;
        self.leave_nesting();
        Ok(ScriptStatement::WalkArray {
            walked_value,
            value_target,
            key_target,
            body_list,
            line_number,
        })
    }

    /// `&$name` or what [`Self::parse_walk_target`] reads: what an element
    /// goes to, or becomes.
    fn parse_element_target(&mut self) -> Result<AssignTarget, ScriptError> {
        if !self.is_mark_next(mark!("&")) {
            return self.parse_walk_target();
        }
        self.skip_token();
        self.program_reader.uses_references = true;
        let start_line = self.peek_token().line_number;
        let shared_target = match self.parse_walk_target()? {
            AssignTarget::ElementList { .. } => {
                return Err(self.create_error(
                    ErrorKind::DeclarationMistake,
                    "Cannot assign to list()".to_string(),
                    start_line,
                ));
            }
            shared_target => self.note_linked_target(shared_target),
        };
        Ok(AssignTarget::SharedTarget(Box::new(shared_target)))
    }

    /// Notes a reference of a variable found by its name.
    fn note_shared_target(&mut self, shared_target: AssignTarget) -> AssignTarget {
        let base_target = match &shared_target {
            AssignTarget::TextOffset { base_target, .. } => &**base_target,
            _ => &shared_target,
        };
        if !matches!(base_target, AssignTarget::VariableSlot(_)) {
            self.program_reader.note_shared_name();
        }
        shared_target
    }

    /// What is given another reference: one of the script's variables, by
    /// `$GLOBALS`, lets go of the one it had, as `unset` does.
    fn note_linked_target(&mut self, linked_target: AssignTarget) -> AssignTarget {
        if let AssignTarget::NamedVariable { name_value, .. } = &linked_target
            && let ScriptExpression::GlobalName { global_index, .. } = **name_value
        {
            self.program_reader.mark_global_unset(global_index);
        }
        self.note_shared_target(linked_target)
    }

    /// A value whose elements become references: the variable or the
    /// element that has it, itself. Any other is as it is.
    fn share_expression(
        &mut self,
        script_expression: ScriptExpression,
    ) -> Result<ScriptExpression, ScriptError> {
        let Some(changed_target) = find_changed_target(&script_expression) else {
            return Ok(script_expression);
        };
        self.program_reader.uses_references = true;
        self.program_reader.find_unset_scope().changes_in_place = true;
        Ok(match self.note_shared_target(changed_target) {
            AssignTarget::VariableSlot(variable_slot) => {
                ScriptExpression::ShareVariable { variable_slot }
            }
            element_target => ScriptExpression::ShareElement {
                element_target,
                is_argument: false,
            },
        })
    }

    /// After `&`: the variable or the element to share, or the call of a
    /// function of the script, or of one found by its name.
    fn parse_shared_value(
        &mut self,
        mark_line: u32,
    ) -> Result<Result<AssignTarget, ScriptExpression>, ScriptError> {
        self.program_reader.uses_references = true;
        let start_line = self.peek_token().line_number;
        let primary_value = self.parse_primary()?;
        self.refuse_whole_globals(&primary_value, mark_line)?;
        let key_items = self.parse_key_list()?;
        let start_value = match key_items.is_empty() {
            true => self.parse_value_tail(primary_value)?,
            false => primary_value,
        };
        match self.create_changed_target(start_value, key_items) {
            Ok((shared_target, _)) => Ok(Ok(self.note_shared_target(shared_target))),
            Err((
                call_value @ (ScriptExpression::CallFunction { .. }
                | ScriptExpression::NamedCall(_)
                | ScriptExpression::CallByName { .. }),
                key_items,
            )) if key_items.is_empty() && !is_own_call(&call_value) => Ok(Err(call_value)),
            Err(_) => Err(self.create_error(
                ErrorKind::NotSupported,
                "a reference (\"&\") to anything but a variable or an element".to_string(),
                start_line,
            )),
        }
    }

    /// Whether `[` or `list` is next: where only a target can be, the
    /// start of a list that takes an array apart.
    fn is_pattern_next(&self) -> bool {
        self.is_mark_next(mark!("["))
            || self.is_word_next(word!("list")) && self.peek_next_token().is_mark(mark!("("))
    }

    /// Whether the `[` at `open_offset` starts a list that takes an array
    /// apart: its `]` comes just before a `=`.
    fn is_pattern_ahead(&self, open_offset: usize) -> bool {
        let mut open_count = 0usize;
        for (token_index, source_token) in self.token_items.iter().enumerate().skip(open_offset) {
            match source_token.token_kind {
                TokenKind::PunctuationMark(mark!("[") | mark!("(") | mark!("{"))
                | TokenKind::TemplateCurly
                | TokenKind::TemplateDollar(_) => open_count += 1,
                TokenKind::PunctuationMark(mark!("]") | mark!(")") | mark!("}")) => {
                    open_count = open_count.saturating_sub(1);
                    if open_count == 0 {
                        return self
                            .token_items
                            .get(token_index + 1)
                            .is_some_and(|next_token| next_token.is_mark(mark!("=")));
                    }
                }
                // No value has a `;` between its marks.
                TokenKind::PunctuationMark(mark!(";")) => return false,
                _ => {}
            }
        }
        false
    }

    /// Whether the element at the start of a list has a key: a `=>`
    /// before the `,` or the mark that ends it.
    fn is_key_ahead(&self) -> bool {
        let mut open_count = 0usize;
        for source_token in &self.token_items[self.token_offset..] {
            match source_token.token_kind {
                TokenKind::PunctuationMark(mark!("=>")) if open_count == 0 => return true,
                TokenKind::PunctuationMark(mark!(",") | mark!(";")) if open_count == 0 => {
                    return false;
                }
                TokenKind::PunctuationMark(mark!("[") | mark!("(") | mark!("{"))
                | TokenKind::TemplateCurly
                | TokenKind::TemplateDollar(_) => open_count += 1,
                TokenKind::PunctuationMark(mark!("]") | mark!(")") | mark!("}")) => {
                    if open_count == 0 {
                        return false;
                    }
                    open_count -= 1;
                }
                _ => {}
            }
        }
        false
    }

    /// `[$first, , 'key' => $second]` or `list(...)`: what takes the
    /// elements of an array.
    fn parse_pattern(&mut self) -> Result<Vec<Option<PatternElement>>, ScriptError> {
        let start_line = self.peek_token().line_number;
        let refuse_pattern = |file_parser: &Self, error_message: &str, line_number: u32| {
            Err(file_parser.create_error(
                ErrorKind::DeclarationMistake,
                error_message.to_string(),
                line_number,
            ))
        };
        self.enter_nesting(start_line)?;
        let is_short = self.is_mark_next(mark!("["));
        if !is_short {
            self.skip_token();
        }
        self.skip_token();
        let close_mark = if is_short { mark!("]") } else { mark!(")") };
        let mut pattern_items: Vec<Option<PatternElement>> = Vec::new();
        while !self.is_mark_next(close_mark) {
            if self.is_mark_next(mark!(",")) {
                self.skip_token();
                pattern_items.push(None);
                continue;
            }
            let element_token = self.peek_token();
            if element_token.token_kind == TokenKind::UnknownOperator("...") {
                return refuse_pattern(
                    self,
                    "Spread operator is not supported in assignments",
                    element_token.line_number,
                );
            }
            let key_value = if self.is_key_ahead() {
                let key_value = self.parse_expression()?;
                self.expect_mark(mark!("=>"))?;
                Some(key_value)
            } else {
                None
            };
            let line_number = self.peek_token().line_number;
            if self.is_pattern_next() && is_short != self.is_mark_next(mark!("[")) {
                return refuse_pattern(self, "Cannot mix [] and list()", line_number);
            }
            if self.is_word_next(word!("array")) && self.peek_next_token().is_mark(mark!("(")) {
                return refuse_pattern(
                    self,
                    "Cannot assign to array(), use [] instead",
                    line_number,
                );
            }
            let element_target = if matches!(
                self.peek_token().token_kind,
                TokenKind::VariableName(_)
                    | TokenKind::NameWord(_)
                    | TokenKind::PunctuationMark(mark!("$") | mark!("[") | mark!("&"))
            ) {
                self.parse_element_target()?
            } else {
                // Read for its own mistakes, which PHP finds first.
                self.parse_expression()?;
                return refuse_pattern(
                    self,
                    "Assignments can only happen to writable values",
                    line_number,
                );
            };
            pattern_items.push(Some(PatternElement {
                key_value,
                element_target,
                line_number,
            }));
            if self.is_mark_next(mark!(",")) {
                self.skip_token();
            } else if !self.is_mark_next(close_mark) {
                // `$name . 'x'`, `$name = 5`: a value, not a place for one.
                return match self.peek_token().token_kind {
                    TokenKind::PunctuationMark(
                        mark!(")") | mark!("]") | mark!("}") | mark!(";") | mark!("{"),
                    )
                    | TokenKind::UnknownOperator(_)
                    | TokenKind::FileEnd => {
                        Err(self.create_unexpected_error(self.peek_token(), "\",\" or \"]\""))
                    }
                    _ => refuse_pattern(
                        self,
                        "Assignments can only happen to writable values",
                        line_number,
                    ),
                };
            }
        }
        self.skip_token();
        self.leave_nesting();
        let mut element_items = pattern_items.iter().flatten();
        let Some(first_element) = element_items.next() else {
            return refuse_pattern(self, "Cannot use empty list", start_line);
        };
        let has_keys = first_element.key_value.is_some();
        if let Some(mixed_element) =
            element_items.find(|pattern_element| pattern_element.key_value.is_some() != has_keys)
        {
            return refuse_pattern(
                self,
                "Cannot mix keyed and unkeyed array entries in assignments",
                mixed_element.line_number,
            );
        }
        if has_keys && pattern_items.iter().any(Option::is_none) {
            return refuse_pattern(
                self,
                "Cannot use empty array entries in keyed array assignment",
                start_line,
            );
        }
        Ok(pattern_items)
    }

    /// `[$first, $second] = <value>`, from its start.
    fn parse_take_apart(&mut self) -> Result<ScriptExpression, ScriptError> {
        let line_number = self.peek_token().line_number;
        let pattern_items = self.parse_pattern()?;
        if !self.is_mark_next(mark!("=")) {
            return Err(self.create_unexpected_error(self.peek_token(), "\"=\""));
        }
        let operator_line = self.take_line();
        self.enter_nesting(operator_line)?;
        let mut source_value = Box::new(self.parse_choice()?);
        self.leave_nesting();
        if has_shared_pattern(&pattern_items) {
            source_value = Box::new(self.share_expression(*source_value)?);
            if source_value.is_call_result() {
                return Err(self.create_error(
                    ErrorKind::NotSupported,
                    "a reference (\"&\") to an element of what a call gives".to_string(),
                    line_number,
                ));
            }
            if !matches!(
                *source_value,
                ScriptExpression::ShareVariable { .. } | ScriptExpression::ShareElement { .. }
            ) {
                return Err(self.create_error(
                    ErrorKind::DeclarationMistake,
                    "Cannot assign reference to non referenceable value".to_string(),
                    line_number,
                ));
            }
        }
        Ok(ScriptExpression::TakeApart {
            pattern_items,
            source_value,
            line_number,
        })
    }

    /// The variable, the element of one or the list that takes an array
    /// apart, that a `foreach` or such a list writes.
    fn parse_walk_target(&mut self) -> Result<AssignTarget, ScriptError> {
        if self.is_pattern_next() {
            return Ok(AssignTarget::ElementList {
                pattern_items: self.parse_pattern()?,
            });
        }
        let start_token = self.peek_token();
        let refuse_target = |file_parser: &Self, error_message: &str| {
            file_parser.create_error(
                ErrorKind::DeclarationMistake,
                error_message.to_string(),
                start_token.line_number,
            )
        };
        if !matches!(
            start_token.token_kind,
            TokenKind::VariableName(_)
                | TokenKind::NameWord(_)
                | TokenKind::PunctuationMark(mark!("$"))
        ) {
            return Err(self.create_unexpected_error(start_token, "a variable"));
        }
        let primary_value = self.parse_primary()?;
        let key_items = self.parse_key_list()?;
        if key_items.is_empty()
            && matches!(&start_token.token_kind, TokenKind::VariableName(variable_name) if variable_name == "this")
        {
            return Err(refuse_target(self, "Cannot re-assign $this"));
        }
        self.refuse_whole_globals(&primary_value, start_token.line_number)?;
        if self.is_mark_next(mark!("(")) {
            self.parse_argument_list()?;
            return Err(refuse_target(
                self,
                "Can't use function return value in write context",
            ));
        }
        match self.create_changed_target(primary_value, key_items) {
            Ok((assign_target, _)) => Ok(assign_target),
            Err((
                ScriptExpression::CallFunction { .. } | ScriptExpression::CallByName { .. },
                _,
            )) => Err(refuse_target(
                self,
                "Can't use function return value in write context",
            )),
            Err(_) => Err(self.create_unexpected_error(start_token, "a variable")),
        }
    }

    /// The expressions of a part of `for (...)`, then `end_mark`. The last
    /// one of the condition (`is_condition`) is used: it can't be `(void)`.
    fn parse_loop_part(
        &mut self,
        end_mark: MarkKind,
        is_condition: bool,
    ) -> Result<Vec<ScriptExpression>, ScriptError> {
        let mut part_items = Vec::new();
        if !self.is_mark_next(end_mark) {
            loop {
                // `(void)` may come before a value that isn't used.
                let first_token = self.peek_token();
                let is_value_dropped = first_token.token_kind == TokenKind::CastMark("void");
                if is_value_dropped {
                    self.skip_token();
                }
                part_items.push(self.parse_expression()?);
                if !self.is_mark_next(mark!(",")) {
                    if is_value_dropped && is_condition {
                        return Err(self.create_error(
                            ErrorKind::SyntaxMistake,
                            "unexpected token \"(void)\"".to_string(),
                            first_token.line_number,
                        ));
                    }
                    break;
                }
                self.skip_token();
            }
        }
        self.expect_mark(end_mark)?;
        Ok(part_items)
    }

    /// After `switch`: `(<subject>) { case <value>: ... default: ... }`,
    /// or the form with `:`, up to `endswitch;`.
    fn parse_switch(&mut self, line_number: u32) -> Result<ScriptStatement, ScriptError> {
        self.enter_nesting(line_number)?;
        let subject_value = self.parse_condition()?;
        let mut ahead_line = Some(self.find_value_end_line());
        let has_braces = !self.is_mark_next(mark!(":"));
        self.expect_mark(if has_braces { mark!("{") } else { mark!(":") })?;
        self.enter_level(true);
        self.block_depth += 1;
        // A `;` may come first.
        if self.is_mark_next(mark!(";")) || self.peek_token().token_kind == TokenKind::CloseTag {
            self.skip_token();
        }
        // PHP reads every case's value before what the cases run: so come
        // its warnings.
        let mut notice_place = self.notice_items.len();
        let mut case_items: Vec<SwitchCase> = Vec::new();
        let mut is_text_case = None;
        loop {
            let case_token = self.peek_token();
            let case_value = if self.is_word_next(word!("case")) {
                self.skip_token();
                let start_line = self.peek_token().line_number;
                let (case_value, value_line) = self.parse_compared_value(&mut ahead_line)?;
                // PHP looks no further than the first case of another type.
                let is_text = case_value.find_fixed_kind() == Some(FixedKind::TextBytes);
                if *is_text_case.get_or_insert(is_text) != is_text {
                    ahead_line = None;
                }
                Some((start_line, case_value, value_line))
            } else if self.is_word_next(word!("default")) {
                self.skip_token();
                None
            } else if has_braces && self.is_mark_next(mark!("}")) {
                self.skip_token();
                break;
            } else if !has_braces && self.is_word_next(word!("endswitch")) {
                self.skip_token();
                self.expect_statement_end()?;
                break;
            } else {
                return Err(self.create_error(
                    ErrorKind::SyntaxMistake,
                    format!(
                        "unexpected {}, expecting \"case\" or \"default\" or \"{}\"",
                        describe_token(&case_token.token_kind),
                        if has_braces { "}" } else { "endswitch" }
                    ),
                    case_token.line_number,
                ));
            };
            let mark_line = self.peek_token().line_number;
            let start_line = case_value
                .as_ref()
                .map_or(mark_line, |(start_line, ..)| *start_line);
            if self.is_mark_next(mark!(";")) || self.peek_token().token_kind == TokenKind::CloseTag
            {
                self.notice_items.insert(
                    notice_place,
                    SourceNotice {
                        error_level: E_DEPRECATED,
                        error_message: "Case statements followed by a semicolon (;) are deprecated, use a colon (:) instead".to_string(),
                        line_number: start_line,
                    },
                );
                notice_place += 1;
                self.skip_token();
            } else {
                self.expect_mark(mark!(":"))?;
            }
            if case_value.is_none()
                && case_items
                    .iter()
                    .any(|switch_case| switch_case.case_value.is_none())
            {
                return Err(self.create_error(
                    ErrorKind::DeclarationMistake,
                    "Switch statements may only contain one default clause".to_string(),
                    mark_line,
                ));
            }
            let body_list = self.parse_statement_list(ListEnd::CaseEnd { has_braces })?;
            let (case_value, line_number) = match case_value {
                Some((_, case_value, value_line)) => (Some(case_value), value_line),
                None => (None, mark_line),
            };
            case_items.push(SwitchCase {
                case_value,
                line_number,
                body_list,
            });
        }
        self.block_depth -= 1;
        self.control_scope.level_items.pop();
        self.leave_nesting();
        Ok(ScriptStatement::SwitchBranch {
            subject_value,
            case_items,
            line_number,
        })
    }

    /// A value a `switch` or a `match` compares, and the line PHP names
    /// for it: where it ends, or `ahead_line` when PHP worked it out
    /// before it compiled any of them. It does so from the first to the
    /// one that isn't a whole number or a string, and then `ahead_line`
    /// becomes `None`.
    fn parse_compared_value(
        &mut self,
        ahead_line: &mut Option<u32>,
    ) -> Result<(ScriptExpression, u32), ScriptError> {
        let start_offset = self.token_offset;
        let compared_value = self.parse_expression()?;
        let mut value_line = self.find_value_end_line();
        if let Some(subject_line) = *ahead_line {
            let is_written = self.token_items[start_offset..self.token_offset]
                .iter()
                .all(|source_token| {
                    matches!(
                        source_token.token_kind,
                        TokenKind::PunctuationMark(mark!("(") | mark!(")") | mark!("."))
                            | TokenKind::IntegerLiteral(_)
                            | TokenKind::FloatLiteral(_)
                            | TokenKind::QuotedString(_)
                    )
                });
            let fixed_kind = compared_value.find_fixed_kind();
            if fixed_kind.is_some() && !is_written {
                value_line = subject_line;
            }
            if matches!(fixed_kind, None | Some(FixedKind::OtherValue)) {
                *ahead_line = None;
            }
        }
        Ok((compared_value, value_line))
    }

    /// After `break` or `continue`: how many levels, 1 when it says
    /// nothing.
    fn parse_level_jump(&mut self, is_continue: bool) -> Result<ScriptStatement, ScriptError> {
        let word_text = if is_continue { "continue" } else { "break" };
        let operand_token = self.peek_token();
        let line_number = operand_token.line_number;
        let mut level_count: u64 = 1;
        if !matches!(
            operand_token.token_kind,
            TokenKind::PunctuationMark(mark!(";")) | TokenKind::CloseTag
        ) {
            let start_offset = self.token_offset;
            let level_value = self.parse_expression()?;
            let names_constant = self.token_items[start_offset..self.token_offset]
                .iter()
                .any(|source_token| matches!(source_token.token_kind, TokenKind::NameWord(_)));
            let error_message = match level_value {
                ScriptExpression::ConstantValue(_) if names_constant => {
                    Some("operator with non-integer operand is no longer supported")
                }
                ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(level_number))
                    if level_number > 0 =>
                {
                    level_count = level_number as u64;
                    None
                }
                ScriptExpression::ConstantValue(_) => {
                    Some("operator accepts only positive integers")
                }
                _ => Some("operator with non-integer operand is no longer supported"),
            };
            if let Some(error_message) = error_message {
                return Err(self.create_error(
                    ErrorKind::DeclarationMistake,
                    format!("'{word_text}' {error_message}"),
                    line_number,
                ));
            }
        }
        self.expect_statement_end()?;
        let level_items = &self.control_scope.level_items;
        if level_items.is_empty() {
            return Err(self.create_error(
                ErrorKind::DeclarationMistake,
                format!("'{word_text}' not in the 'loop' or 'switch' context"),
                line_number,
            ));
        }
        let Some(level_index) = (level_items.len() as u64)
            .checked_sub(level_count)
            .map(|level_index| level_index as usize)
        else {
            return Err(self.create_error(
                ErrorKind::DeclarationMistake,
                format!(
                    "Cannot '{word_text}' {level_count} level{}",
                    if level_count == 1 { "" } else { "s" }
                ),
                line_number,
            ));
        };
        // As small as the list of levels.
        let level_count = level_count as u32;
        if !is_continue {
            return Ok(ScriptStatement::LeaveLoop { level_count });
        }
        if !level_items[level_index].is_switch {
            return Ok(ScriptStatement::ContinueLoop { level_count });
        }
        // `continue` of a `switch` is its `break`, with a warning.
        let level_text = if level_count == 1 {
            String::new()
        } else {
            format!(" {level_count}")
        };
        let advice_text = if level_index == 0 {
            String::new()
        } else {
            format!(". Did you mean to use \"continue {}\"?", level_count + 1)
        };
        self.notice_items.push(SourceNotice {
            error_level: E_WARNING,
            error_message: format!(
                "\"continue{level_text}\" targeting switch is equivalent to \"break{level_text}\"{advice_text}"
            ),
            line_number,
        });
        Ok(ScriptStatement::LeaveLoop { level_count })
    }

    /// The numbers of the loops and `switch`es around the parser, the
    /// outermost first.
    fn list_level_numbers(&self) -> Vec<u32> {
        self.control_scope
            .level_items
            .iter()
            .map(|control_level| control_level.level_number)
            .collect()
    }

    /// The number of a label of the scope, named for the first time when
    /// it is new.
    fn find_label_index(&mut self, label_name: &str) -> usize {
        if let Some(scope_label) = self.control_scope.label_map.get(label_name) {
            return scope_label.label_index;
        }
        let label_index = self.label_count;
        self.label_count += 1;
        self.control_scope.label_map.insert(
            label_name.to_string(),
            ScopeLabel {
                label_index,
                level_numbers: None,
            },
        );
        label_index
    }

    /// `<label>:`.
    fn place_label(
        &mut self,
        label_name: &str,
        line_number: u32,
    ) -> Result<ScriptStatement, ScriptError> {
        let label_index = self.find_label_index(label_name);
        let level_numbers = self.list_level_numbers();
        let scope_label = self
            .control_scope
            .label_map
            .get_mut(label_name)
            .expect("the label was just named");
        if scope_label.level_numbers.is_some() {
            return Err(self.create_error(
                ErrorKind::DeclarationMistake,
                format!("Label '{label_name}' already defined"),
                line_number,
            ));
        }
        scope_label.level_numbers = Some(level_numbers);
        self.program_reader.find_unset_scope().has_labels = true;
        Ok(ScriptStatement::PlaceLabel(label_index))
    }

    /// After `goto`: a label, which may come later.
    fn parse_goto(&mut self) -> Result<ScriptStatement, ScriptError> {
        let label_token = self.take_token();
        let line_number = label_token.line_number;
        let label_name = match &label_token.token_kind {
            TokenKind::NameWord(name_word) if label_token.word_kind.is_free() => name_word,
            other_kind => {
                return Err(self.create_error(
                    ErrorKind::SyntaxMistake,
                    format!(
                        "unexpected {}, expecting a label",
                        describe_token(other_kind)
                    ),
                    line_number,
                ));
            }
        };
        self.expect_statement_end()?;
        let label_index = self.find_label_index(label_name);
        let level_numbers = self.list_level_numbers();
        self.control_scope.jump_items.push(LabelJump {
            label_name: label_name.to_string(),
            line_number,
            level_numbers,
        });
        Ok(ScriptStatement::JumpToLabel {
            label_index,
            line_number,
        })
    }

    /// At the end of a scope: each `goto` has its label, and goes into no
    /// loop and no `switch`.
    fn check_labels(&self) -> Result<(), ScriptError> {
        for label_jump in &self.control_scope.jump_items {
            let label_levels = self
                .control_scope
                .label_map
                .get(&label_jump.label_name)
                .and_then(|scope_label| scope_label.level_numbers.as_ref());
            let error_message = match label_levels {
                None => format!("'goto' to undefined label '{}'", label_jump.label_name),
                Some(label_levels) if !label_jump.level_numbers.starts_with(label_levels) => {
                    "'goto' into loop or switch statement is disallowed".to_string()
                }
                Some(_) => continue,
            };
            return Err(self.create_error(
                ErrorKind::DeclarationMistake,
                error_message,
                label_jump.line_number,
            ));
        }
        Ok(())
    }

    /// After `const`: `<NAME> = <value>, ...;`, each as the `define` it
    /// stands for.
    fn parse_const_list(&mut self) -> Result<Vec<ScriptStatement>, ScriptError> {
        let mut statement_list = Vec::new();
        // PHP names the line of the first name, whichever fails.
        let line_number = self.peek_token().line_number;
        loop {
            let name_token = self.take_token();
            let constant_name = match &name_token.token_kind {
                TokenKind::NameWord(name_word)
                    if name_token.word_kind.is_free() && !name_token.word_kind.is_magic() =>
                {
                    name_word
                }
                other_kind => {
                    return Err(self.create_error(
                        ErrorKind::SyntaxMistake,
                        format!(
                            "unexpected {}, expecting a constant's name",
                            describe_token(other_kind)
                        ),
                        name_token.line_number,
                    ));
                }
            };
            self.expect_mark(mark!("="))?;
            let mut constant_value = self.parse_expression()?;
            let settled_form = constant_value.settle_constant_form(line_number);
            let error_message = if let Err(refusal_text) = settled_form {
                Some(refusal_text.to_string())
            } else if find_constant_word(name_token.word_kind).is_some() {
                Some(format!("Cannot redeclare constant '{constant_name}'"))
            } else {
                None
            };
            if let Some(error_message) = error_message {
                return Err(self.create_error(
                    ErrorKind::DeclarationMistake,
                    error_message,
                    line_number,
                ));
            }
            statement_list.push(ScriptStatement::EvaluateExpression(
                ScriptExpression::CallByName {
                    name_value: Box::new(create_text_constant("define")),
                    argument_items: vec![create_text_constant(constant_name), constant_value],
                    argument_lines: Box::default(),
                    find_kind: FindKind::VariableCall,
                    is_named: false,
                    line_number,
                },
            ));
            if !self.is_mark_next(mark!(",")) {
                break;
            }
            self.skip_token();
        }
        self.expect_statement_end()?;
        Ok(statement_list)
    }

    /// After `declare`: `(strict_types=1);`, which may only come first
    /// (`may_come`).
    fn parse_declare(&mut self, may_come: bool) -> Result<(), ScriptError> {
        self.expect_mark(mark!("("))?;
        let line_number = self.peek_token().line_number;
        loop {
            let name_token = self.take_token();
            match &name_token.token_kind {
                TokenKind::NameWord(_) if name_token.word_kind == word!("strict_types") => {}
                TokenKind::NameWord(name_word) => {
                    return Err(self.create_error(
                        ErrorKind::NotSupported,
                        format!("declare({name_word}=...)"),
                        name_token.line_number,
                    ));
                }
                other_kind => {
                    return Err(self.create_error(
                        ErrorKind::SyntaxMistake,
                        format!(
                            "unexpected {}, expecting a name",
                            describe_token(other_kind)
                        ),
                        name_token.line_number,
                    ));
                }
            }
            self.expect_mark(mark!("="))?;
            let start_offset = self.token_offset;
            let declared_value = self.parse_expression()?;
            let names_constant = self.token_items[start_offset..self.token_offset]
                .iter()
                .any(|source_token| matches!(source_token.token_kind, TokenKind::NameWord(_)));
            let error_message = match declared_value {
                ScriptExpression::ConstantValue(_) if names_constant => {
                    Some("declare(strict_types) value must be a literal")
                }
                _ if !may_come => {
                    Some("strict_types declaration must be the very first statement in the script")
                }
                ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(
                    strict_number @ (0 | 1),
                )) => {
                    self.is_strict = strict_number == 1;
                    None
                }
                ScriptExpression::ConstantValue(_) => {
                    Some("strict_types declaration must have 0 or 1 as its value")
                }
                _ => Some("declare(strict_types) value must be a literal"),
            };
            if let Some(error_message) = error_message {
                return Err(self.create_error(
                    ErrorKind::DeclarationMistake,
                    error_message.to_string(),
                    line_number,
                ));
            }
            if !self.is_mark_next(mark!(",")) {
                break;
            }
            self.skip_token();
        }
        self.expect_mark(mark!(")"))?;
        if self.expect_statement_end().is_err() {
            return Err(self.create_error(
                ErrorKind::DeclarationMistake,
                "strict_types declaration must not use block mode".to_string(),
                line_number,
            ));
        }
        Ok(())
    }

    /// An expression, one level of nesting deeper.
    fn parse_expression(&mut self) -> Result<ScriptExpression, ScriptError> {
        let line_number = self.peek_token().line_number;
        self.enter_nesting(line_number)?;
        let start_offset = self.token_offset;
        let first_value = self.parse_unary()?;
        // Most values end there, and the others look for what goes on.
        let script_expression = if self.ends_value_next() {
            first_value
        } else {
            let left_value = self.continue_binary((first_value, start_offset), OR_LEVEL)?;
            let left_value = self.continue_fallback(left_value)?;
            let left_value = self.continue_choice(left_value, line_number)?;
            self.continue_word_logic(left_value, WORD_OR_LEVEL)?
        };
        self.leave_nesting();
        Ok(script_expression)
    }

    /// Whether the next token is a mark that only comes after a whole
    /// value.
    fn ends_value_next(&self) -> bool {
        matches!(
            self.peek_token().token_kind,
            TokenKind::PunctuationMark(
                mark!(";") | mark!(")") | mark!(",") | mark!("]") | mark!("}")
            )
        )
    }

    /// Values joined by `or`, `xor` and `and`, which bind less tightly
    /// than anything else, giving a value included: `$a = true and false`
    /// gives `$a` `true`.
    fn parse_word_logic(&mut self, min_level: u8) -> Result<ScriptExpression, ScriptError> {
        let left_value = self.parse_choice()?;
        self.continue_word_logic(left_value, min_level)
    }

    /// The same, after its first value.
    fn continue_word_logic(
        &mut self,
        mut left_value: ScriptExpression,
        min_level: u8,
    ) -> Result<ScriptExpression, ScriptError> {
        let start_depth = self.nesting_depth;
        while let Some((word_operator, operator_level)) = self.peek_word_operator()
            && operator_level >= min_level
        {
            let operator_line = self.take_line();
            self.enter_nesting(operator_line)?;
            let left_side = Box::new(left_value);
            let right_side = Box::new(self.parse_word_logic(operator_level + 1)?);
            let line_number = self.find_value_end_line().max(operator_line);
            left_value = match word_operator {
                WordOperator::ShortLogic(logic_operator) => ScriptExpression::LogicValue {
                    logic_operator,
                    left_value: left_side,
                    right_value: right_side,
                },
                // `true` and `false` only: whether they differ.
                WordOperator::LogicXor
                    if left_side.gives_boolean() && right_side.gives_boolean() =>
                {
                    ScriptExpression::CompareValues {
                        comparison_operator: ComparisonOperator::NotIdentical,
                        left_value: left_side,
                        right_value: right_side,
                        line_number,
                    }
                }
                // 1 or 0, made `true` or `false`.
                WordOperator::LogicXor => ScriptExpression::CompareValues {
                    comparison_operator: ComparisonOperator::IsIdentical,
                    left_value: Box::new(ScriptExpression::ArithmeticValue {
                        arithmetic_operator: ArithmeticOperator::LogicXorOperator,
                        left_value: left_side,
                        right_value: right_side,
                        line_number,
                        keeps_sides: false,
                    }),
                    right_value: Box::new(ScriptExpression::ConstantValue(
                        ScriptConstant::IntegerNumber(1),
                    )),
                    line_number,
                },
            };
        }
        self.nesting_depth = start_depth;
        Ok(left_value)
    }

    /// The next token, if it is `or`, `xor` or `and` (in any case), and
    /// how tightly it binds.
    fn peek_word_operator(&self) -> Option<(WordOperator, u8)> {
        if self.is_word_next(word!("or")) {
            let logic_operator = WordOperator::ShortLogic(LogicOperator::LogicalOr);
            Some((logic_operator, WORD_OR_LEVEL))
        } else if self.is_word_next(word!("xor")) {
            Some((WordOperator::LogicXor, WORD_XOR_LEVEL))
        } else if self.is_word_next(word!("and")) {
            let logic_operator = WordOperator::ShortLogic(LogicOperator::LogicalAnd);
            Some((logic_operator, WORD_AND_LEVEL))
        } else {
            None
        }
    }

    /// `<condition> ? <chosen> : <other>` and `<condition> ?: <other>`,
    /// or a value with none of them. Two in a row need parentheses, but
    /// for `a ?: b ?: c`; PHP refuses the others before the script runs.
    fn parse_choice(&mut self) -> Result<ScriptExpression, ScriptError> {
        let start_line = self.peek_token().line_number;
        let left_value = self.parse_fallback()?;
        self.continue_choice(left_value, start_line)
    }

    /// The same, after its first value, which starts on `start_line`.
    fn continue_choice(
        &mut self,
        mut left_value: ScriptExpression,
        start_line: u32,
    ) -> Result<ScriptExpression, ScriptError> {
        let start_depth = self.nesting_depth;
        // Whether the choice before this one has a chosen value.
        let mut last_choice: Option<bool> = None;
        while self.is_mark_next(mark!("?")) {
            let condition_line = self.find_value_end_line();
            let choice_line = self.take_line();
            self.enter_nesting(choice_line)?;
            let chosen_value = if self.is_mark_next(mark!(":")) {
                None
            } else {
                Some(Box::new(self.parse_expression()?))
            };
            self.expect_mark(mark!(":"))?;
            let refused_forms = match (last_choice, chosen_value.is_some()) {
                (Some(true), true) => Some((
                    "a ? b : c ? d : e",
                    "(a ? b : c) ? d : e",
                    "a ? b : (c ? d : e)",
                )),
                (Some(true), false) => {
                    Some(("a ? b : c ?: d", "(a ? b : c) ?: d", "a ? b : (c ?: d)"))
                }
                (Some(false), true) => {
                    Some(("a ?: b ? c : d", "(a ?: b) ? c : d", "a ?: (b ? c : d)"))
                }
                _ => None,
            };
            if let Some((refused_form, first_form, second_form)) = refused_forms {
                return Err(self.create_error(
                    ErrorKind::DeclarationMistake,
                    format!(
                        "Unparenthesized `{refused_form}` is not supported. Use either `{first_form}` or `{second_form}`"
                    ),
                    start_line,
                ));
            }
            last_choice = Some(chosen_value.is_some());
            left_value = ScriptExpression::ChooseValue {
                condition_value: Box::new(left_value),
                chosen_value,
                other_value: Box::new(self.parse_fallback()?),
                line_number: condition_line,
            };
        }
        self.nesting_depth = start_depth;
        Ok(left_value)
    }

    /// `<value> ?? <other>`, which groups from the right, or a value with
    /// none.
    fn parse_fallback(&mut self) -> Result<ScriptExpression, ScriptError> {
        let checked_value = self.parse_binary(OR_LEVEL)?;
        self.continue_fallback(checked_value)
    }

    /// The same, after its first value.
    fn continue_fallback(
        &mut self,
        checked_value: ScriptExpression,
    ) -> Result<ScriptExpression, ScriptError> {
        if !self.is_mark_next(mark!("??")) {
            return Ok(checked_value);
        }
        let fallback_line = self.take_line();
        self.enter_nesting(fallback_line)?;
        let other_value = self.parse_fallback()?;
        self.leave_nesting();
        Ok(ScriptExpression::FallbackValue {
            checked_value: Box::new(checked_value),
            other_value: Box::new(other_value),
        })
    }

    /// Values joined by operators of `min_level` or higher, each binding
    /// as in PHP 8 (`*` before `+`), left to right.
    fn parse_binary(&mut self, min_level: u8) -> Result<ScriptExpression, ScriptError> {
        let start_offset = self.token_offset;
        let left_value = self.parse_unary()?;
        if self.ends_value_next() {
            return Ok(left_value);
        }
        self.continue_binary((left_value, start_offset), min_level)
    }

    /// The same, after its first value, which starts at the token
    /// `start_offset`.
    fn continue_binary(
        &mut self,
        (mut left_value, start_offset): (ScriptExpression, usize),
        min_level: u8,
    ) -> Result<ScriptExpression, ScriptError> {
        let start_depth = self.nesting_depth;
        while let Some((binary_operator, operator_level)) = self.peek_binary_operator() {
            if operator_level < min_level {
                break;
            }
            let operator_line = self.take_line();
            // Each operator is a level deeper for the left side.
            if let Err(nesting_error) = self.enter_nesting(operator_line) {
                self.nesting_depth = start_depth;
                return Err(nesting_error);
            }
            let is_arrow_piped =
                matches!(binary_operator, BinaryOperator::PipeMark) && self.is_arrow_next();
            let right_result = self.parse_binary(operator_level + 1);
            // PHP refuses it once the whole file is read: the first of
            // several, at the line of the pipe's first value, whatever `(`
            // comes before it.
            if is_arrow_piped
                && !matches!(&right_result, Err(script_error)
                    if script_error.error_kind == ErrorKind::SyntaxMistake)
            {
                let start_line = self.token_items[start_offset..]
                    .iter()
                    .find(|source_token| !source_token.is_mark(mark!("(")))
                    .map_or(0, |source_token| source_token.line_number);
                return Err(self.create_error(
                    ErrorKind::DeclarationMistake,
                    "Arrow functions on the right hand side of |> must be parenthesized"
                        .to_string(),
                    start_line,
                ));
            }
            let right_value = right_result?;
            // PHP places the operation where its right side ends.
            let operator_line = self.find_value_end_line().max(operator_line);
            // `a < b < c` and `a == b == c` are syntax errors in PHP.
            if matches!(operator_level, EQUALITY_LEVEL | ORDER_LEVEL)
                && let Some((_, next_level)) = self.peek_binary_operator()
                && next_level == operator_level
            {
                self.nesting_depth = start_depth;
                return Err(self.create_error(
                    ErrorKind::SyntaxMistake,
                    format!(
                        "unexpected {}",
                        describe_token(&self.peek_token().token_kind)
                    ),
                    self.peek_token().line_number,
                ));
            }
            left_value = match binary_operator {
                BinaryOperator::ArithmeticOperation(arithmetic_operator) => {
                    ScriptExpression::ArithmeticValue {
                        arithmetic_operator,
                        left_value: Box::new(left_value),
                        right_value: Box::new(right_value),
                        line_number: operator_line,
                        keeps_sides: false,
                    }
                }
                BinaryOperator::JoinMark => join_place_text(left_value, right_value, operator_line),
                BinaryOperator::PipeMark => {
                    self.create_pipe(left_value, right_value, operator_line)?
                }
                BinaryOperator::ComparisonOperation(comparison_operator) => {
                    ScriptExpression::CompareValues {
                        comparison_operator,
                        left_value: Box::new(left_value),
                        right_value: Box::new(right_value),
                        line_number: operator_line,
                    }
                }
                BinaryOperator::LogicOperation(logic_operator) => ScriptExpression::LogicValue {
                    logic_operator,
                    left_value: Box::new(left_value),
                    right_value: Box::new(right_value),
                },
            };
        }
        self.nesting_depth = start_depth;
        Ok(left_value)
    }

    /// The next token's operator and how tightly it binds, if it joins
    /// two values.
    fn peek_binary_operator(&self) -> Option<(BinaryOperator, u8)> {
        let TokenKind::PunctuationMark(mark_text) = self.peek_token().token_kind else {
            return None;
        };
        let arithmetic_sign = |arithmetic_operator, operator_level| {
            Some((
                BinaryOperator::ArithmeticOperation(arithmetic_operator),
                operator_level,
            ))
        };
        let comparison_sign = |comparison_operator, operator_level| {
            Some((
                BinaryOperator::ComparisonOperation(comparison_operator),
                operator_level,
            ))
        };
        match mark_text {
            mark!("||") => Some((
                BinaryOperator::LogicOperation(LogicOperator::LogicalOr),
                OR_LEVEL,
            )),
            mark!("&&") => Some((
                BinaryOperator::LogicOperation(LogicOperator::LogicalAnd),
                AND_LEVEL,
            )),
            mark!("==") => comparison_sign(ComparisonOperator::IsEqual, EQUALITY_LEVEL),
            mark!("<=>") => arithmetic_sign(ArithmeticOperator::OrderOperator, EQUALITY_LEVEL),
            mark!("!=") | mark!("<>") => {
                comparison_sign(ComparisonOperator::NotEqual, EQUALITY_LEVEL)
            }
            mark!("===") => comparison_sign(ComparisonOperator::IsIdentical, EQUALITY_LEVEL),
            mark!("!==") => comparison_sign(ComparisonOperator::NotIdentical, EQUALITY_LEVEL),
            mark!("<") => comparison_sign(ComparisonOperator::IsLess, ORDER_LEVEL),
            mark!("<=") => comparison_sign(ComparisonOperator::IsLessOrEqual, ORDER_LEVEL),
            mark!(">") => comparison_sign(ComparisonOperator::IsGreater, ORDER_LEVEL),
            mark!(">=") => comparison_sign(ComparisonOperator::IsGreaterOrEqual, ORDER_LEVEL),
            mark!("|") => arithmetic_sign(ArithmeticOperator::BitOrOperator, BIT_OR_LEVEL),
            mark!("^") => arithmetic_sign(ArithmeticOperator::BitXorOperator, BIT_XOR_LEVEL),
            mark!("&") => arithmetic_sign(ArithmeticOperator::BitAndOperator, BIT_AND_LEVEL),
            mark!(".") => Some((BinaryOperator::JoinMark, JOIN_LEVEL)),
            mark!("|>") => Some((BinaryOperator::PipeMark, PIPE_LEVEL)),
            mark!("<<") => arithmetic_sign(ArithmeticOperator::ShiftLeftOperator, SHIFT_LEVEL),
            mark!(">>") => arithmetic_sign(ArithmeticOperator::ShiftRightOperator, SHIFT_LEVEL),
            mark!("+") => arithmetic_sign(ArithmeticOperator::AddOperator, ADDITION_LEVEL),
            mark!("-") => arithmetic_sign(ArithmeticOperator::SubtractOperator, ADDITION_LEVEL),
            mark!("*") => {
                arithmetic_sign(ArithmeticOperator::MultiplyOperator, MULTIPLICATION_LEVEL)
            }
            mark!("/") => arithmetic_sign(ArithmeticOperator::DivideOperator, MULTIPLICATION_LEVEL),
            mark!("%") => arithmetic_sign(ArithmeticOperator::ModuloOperator, MULTIPLICATION_LEVEL),
            _ => None,
        }
    }

    /// Most values are a variable or a literal with nothing of their own
    /// after them: the next one, if it is, without a look for all that
    /// could come.
    fn take_plain_value(&mut self) -> Option<ScriptExpression> {
        if let TokenKind::PunctuationMark(next_mark) = self.peek_next_token().token_kind
            && next_mark.continues_value()
        {
            return None;
        }
        let source_token = &self.token_items[self.token_offset];
        let plain_value = match &source_token.token_kind {
            TokenKind::VariableName(variable_name) if !is_globals_name(variable_name) => {
                let line_number = source_token.line_number;
                let variable_slot = self.program_reader.find_variable_slot(variable_name);
                ScriptExpression::VariableRead {
                    variable_slot,
                    line_number,
                }
            }
            TokenKind::IntegerLiteral(integer_value) => {
                ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(*integer_value))
            }
            TokenKind::QuotedString(text_bytes) => {
                ScriptExpression::ConstantValue(ScriptConstant::TextBytes(text_bytes.to_vec()))
            }
            _ => return None,
        };
        self.skip_token();
        Some(plain_value)
    }

    /// `!<value>`, `@<value>`, `-<value>` (PHP's `<value> * -1`),
    /// `+<value>` (`<value> * 1`), `~<value>`, or a value with `**`
    /// after it (which binds tighter: `-2 ** 2` is `-(2 ** 2)`).
    fn parse_unary(&mut self) -> Result<ScriptExpression, ScriptError> {
        if let Some(plain_value) = self.take_plain_value() {
            return Ok(plain_value);
        }
        if !matches!(
            self.peek_token().token_kind,
            TokenKind::PunctuationMark(_) | TokenKind::CastMark(_)
        ) {
            return self.parse_power();
        }
        if self.is_mark_next(mark!("!")) {
            let not_line = self.take_line();
            self.enter_nesting(not_line)?;
            let negated_value = self.parse_unary()?;
            self.leave_nesting();
            return Ok(ScriptExpression::NotValue(Box::new(negated_value)));
        }
        if self.is_mark_next(mark!("@")) {
            let silence_line = self.take_line();
            self.enter_nesting(silence_line)?;
            let silenced_value = self.parse_unary()?;
            self.leave_nesting();
            return Ok(ScriptExpression::SilencedValue(Box::new(silenced_value)));
        }
        if let TokenKind::CastMark(cast_name) = self.peek_token().token_kind {
            let cast_line = self.take_line();
            return self.parse_cast(cast_name, cast_line);
        }
        let (arithmetic_operator, right_number) = match self.peek_token().token_kind {
            TokenKind::PunctuationMark(mark!("-")) => (ArithmeticOperator::MultiplyOperator, -1),
            TokenKind::PunctuationMark(mark!("+")) => (ArithmeticOperator::MultiplyOperator, 1),
            TokenKind::PunctuationMark(mark!("~")) => (ArithmeticOperator::BitNotOperator, 0),
            _ => return self.parse_power(),
        };
        let sign_line = self.take_line();
        self.enter_nesting(sign_line)?;
        let signed_value = self.parse_unary()?;
        self.leave_nesting();
        // PHP places the operation where its value ends.
        let sign_line = self.find_value_end_line().max(sign_line);
        Ok(ScriptExpression::ArithmeticValue {
            arithmetic_operator,
            left_value: Box::new(signed_value),
            right_value: Box::new(ScriptExpression::ConstantValue(
                ScriptConstant::IntegerNumber(right_number),
            )),
            line_number: sign_line,
            keeps_sides: false,
        })
    }

    /// A value, and `** <value>` after it: `**` groups from the right
    /// (`2 ** 3 ** 2` is `2 ** 9`), and its right side may have a sign
    /// (`2 ** -1`).
    fn parse_power(&mut self) -> Result<ScriptExpression, ScriptError> {
        let base_value = self.parse_postfix()?;
        if !self.is_mark_next(mark!("**")) {
            return Ok(base_value);
        }
        let power_line = self.take_line();
        self.enter_nesting(power_line)?;
        let exponent_value = self.parse_unary()?;
        self.leave_nesting();
        // PHP places the operation where its right side ends.
        let power_line = self.find_value_end_line().max(power_line);
        Ok(ScriptExpression::ArithmeticValue {
            arithmetic_operator: ArithmeticOperator::PowerOperator,
            left_value: Box::new(base_value),
            right_value: Box::new(exponent_value),
            line_number: power_line,
            keeps_sides: false,
        })
    }

    /// A value, `++` or `--` after a variable, or a variable given a
    /// value. Giving a value is itself a value, wherever one can be:
    /// `!$found = find_item()` is `!($found = find_item())`, as in PHP.
    fn parse_postfix(&mut self) -> Result<ScriptExpression, ScriptError> {
        // `($name) = 1` is a syntax error in PHP, `($name)[0] = 1` is not.
        let start_line = self.peek_token().line_number;
        let is_bare_value = !self.is_mark_next(mark!("("));
        let takes_offset = !matches!(
            &self.peek_token().token_kind,
            TokenKind::IntegerLiteral(_)
                | TokenKind::FloatLiteral(_)
                | TokenKind::PunctuationMark(mark!("++") | mark!("--"))
        ) && !self.is_word_next(word!("isset"))
            && !self.is_word_next(word!("empty"))
            && !self.is_word_next(word!("function"))
            && !self.is_word_next(word!("fn"))
            && !self.is_word_next(word!("static"));
        let primary_value = self.parse_primary()?;
        let key_items = if takes_offset {
            self.parse_key_list()?
        } else {
            Vec::new()
        };
        let can_change = is_bare_value || !key_items.is_empty();
        let (primary_value, key_items) =
            if let Some(assign_kind) = self.peek_assign_kind().filter(|_| can_change) {
                let operator_line = self.peek_token().line_number;
                self.refuse_whole_globals(&primary_value, start_line)?;
                match self.create_changed_target(primary_value, key_items) {
                    Ok((assign_target, line_number)) => {
                        return self.parse_assignment(assign_target, assign_kind, line_number);
                    }
                    Err((written_value, key_items)) if !key_items.is_empty() => {
                        let is_call = matches!(
                            written_value,
                            ScriptExpression::CallFunction { .. }
                                | ScriptExpression::CallByName { .. }
                                | ScriptExpression::NamedCall(_)
                        );
                        let (error_kind, error_message) = if is_call {
                            (
                                ErrorKind::NotSupported,
                                "writing at an offset of what a call gives",
                            )
                        } else {
                            (
                                ErrorKind::DeclarationMistake,
                                "Cannot use temporary expression in write context",
                            )
                        };
                        return Err(self.create_error(
                            error_kind,
                            error_message.to_string(),
                            operator_line,
                        ));
                    }
                    Err(value_parts) => value_parts,
                }
            } else {
                (primary_value, key_items)
            };
        let step_direction = if self.is_mark_next(mark!("++")) {
            StepDirection::StepUp
        } else if self.is_mark_next(mark!("--")) {
            StepDirection::StepDown
        } else {
            let read_value = self.read_key_list(primary_value, key_items)?;
            return match takes_offset {
                true => self.parse_value_tail(read_value),
                false => Ok(read_value),
            };
        };
        self.refuse_whole_globals(&primary_value, start_line)?;
        let step_token = self.take_token();
        let target_parts = if can_change {
            self.create_changed_target(primary_value, key_items).ok()
        } else {
            None
        };
        let Some((assign_target, line_number)) = target_parts else {
            return Err(self.create_error(
                ErrorKind::SyntaxMistake,
                format!(
                    "unexpected {} after something that is not a variable",
                    describe_token(&step_token.token_kind)
                ),
                step_token.line_number,
            ));
        };
        Ok(ScriptExpression::StepVariable {
            assign_target,
            step_direction,
            gives_new_value: false,
            line_number,
        })
    }

    /// The offsets and calls after a value: `$name(1)`, `$name(1)[0](2)`,
    /// `$$name(1)`, `(<value>)(1)`, `$name(...)`.
    fn parse_value_tail(
        &mut self,
        mut inner_value: ScriptExpression,
    ) -> Result<ScriptExpression, ScriptError> {
        while self.is_mark_next(mark!("(")) {
            if self.is_function_value_next() {
                inner_value = self.parse_function_value(inner_value)?;
                continue;
            }
            let argument_list = self.parse_argument_list()?;
            if let Some(first_name) = argument_list.name_items.first() {
                self.program_reader
                    .found_argument_names
                    .add_name(&first_name.argument_name);
            }
            inner_value = argument_list.create_found_call(inner_value);
            let key_items = self.parse_key_list()?;
            inner_value = self.read_key_list(inner_value, key_items)?;
        }
        Ok(inner_value)
    }

    /// `[<key>]`, as many as there are.
    fn parse_key_list(&mut self) -> Result<Vec<OffsetKey>, ScriptError> {
        let mut key_items = Vec::new();
        let start_depth = self.nesting_depth;
        while self.is_mark_next(mark!("[")) {
            let start_line = self.take_line();
            // Each offset is a level deeper for what is before it.
            self.enter_nesting(start_line)?;
            let key_value = if self.is_mark_next(mark!("]")) {
                None
            } else {
                Some(self.parse_expression()?)
            };
            let line_number = if key_value.is_some() {
                self.find_value_end_line()
            } else {
                start_line
            };
            self.expect_mark(mark!("]"))?;
            key_items.push(OffsetKey {
                key_value,
                line_number,
            });
        }
        self.nesting_depth = start_depth;
        Ok(key_items)
    }

    /// A value's offsets, read one after the other.
    fn read_key_list(
        &self,
        container_value: ScriptExpression,
        key_items: Vec<OffsetKey>,
    ) -> Result<ScriptExpression, ScriptError> {
        key_items
            .into_iter()
            .try_fold(container_value, |container_value, offset_key| {
                let Some(key_value) = offset_key.key_value else {
                    return Err(self.create_error(
                        ErrorKind::DeclarationMistake,
                        "Cannot use [] for reading".to_string(),
                        offset_key.line_number,
                    ));
                };
                Ok(ScriptExpression::ReadOffset {
                    container_value: Box::new(container_value),
                    key_value: Box::new(key_value),
                    line_number: offset_key.line_number,
                })
            })
    }

    /// After the start of a string with variables in it: its parts.
    fn parse_template(&mut self, start_line: u32) -> Result<ScriptExpression, ScriptError> {
        self.enter_nesting(start_line)?;
        let mut part_items = Vec::new();
        let mut text_line = start_line;
        // PHP places the deprecation of `${name}` at the part before it.
        let mut before_line = start_line;
        loop {
            let part_token = self.take_token();
            let line_number = part_token.line_number;
            let part_value = match &part_token.token_kind {
                TokenKind::TemplateEnd => break,
                TokenKind::TemplateText(text_bytes) => {
                    // The text has the line of the variable before it.
                    part_items.push(TemplatePart {
                        part_value: ScriptExpression::ConstantValue(ScriptConstant::TextBytes(
                            text_bytes.clone(),
                        )),
                        line_number: text_line,
                    });
                    before_line = line_number;
                    continue;
                }
                TokenKind::VariableName(variable_name) => {
                    let variable_value = self.create_variable_read(variable_name, line_number);
                    self.parse_template_offset(variable_value, line_number)
                }
                TokenKind::TemplateCurly => {
                    let part_value = self.parse_template_code()?;
                    self.expect_mark(mark!("}"))?;
                    part_value
                }
                TokenKind::TemplateDollar(variable_name) => {
                    let part_value = match &variable_name {
                        Some(variable_name) => {
                            let variable_value =
                                self.create_variable_read(variable_name, line_number);
                            let key_items = self.parse_key_list()?;
                            // PHP takes one offset here at most.
                            if key_items.len() > 1 {
                                return Err(self.create_error(
                                    ErrorKind::SyntaxMistake,
                                    "unexpected \"[\", expecting \"}\"".to_string(),
                                    line_number,
                                ));
                            }
                            self.read_key_list(variable_value, key_items)?
                        }
                        None => {
                            let name_value = self.parse_expression()?;
                            self.program_reader.mark_any_variable();
                            ScriptExpression::VariableByName {
                                name_value: Box::new(name_value),
                                line_number,
                            }
                        }
                    };
                    self.expect_mark(mark!("}"))?;
                    self.notice_items.push(SourceNotice {
                        error_level: E_DEPRECATED,
                        error_message: match variable_name {
                            Some(_) => {
                                "Using ${var} in strings is deprecated, use {$var} instead"
                            }
                            None => {
                                "Using ${expr} (variable variables) in strings is deprecated, use {${expr}} instead"
                            }
                        }
                        .to_string(),
                        line_number: before_line,
                    });
                    part_value
                }
                _ => {
                    return Err(self.create_unexpected_error(part_token, "the end of a string"));
                }
            };
            text_line = self.find_value_end_line().max(line_number);
            before_line = text_line;
            part_items.push(TemplatePart {
                part_value,
                line_number: text_line,
            });
        }
        self.leave_nesting();
        Ok(ScriptExpression::JoinParts { part_items })
    }

    /// `$name` in a string, with the offset after it, if there is one.
    fn parse_template_offset(
        &mut self,
        variable_value: ScriptExpression,
        line_number: u32,
    ) -> ScriptExpression {
        let TokenKind::TemplateOffset(template_key) = self.peek_token().token_kind.clone() else {
            return variable_value;
        };
        self.skip_token();
        let key_value = match template_key {
            TemplateKey::WholeNumber(integer_value) => {
                ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(integer_value))
            }
            TemplateKey::KeyText(text_bytes) => {
                ScriptExpression::ConstantValue(ScriptConstant::TextBytes(text_bytes))
            }
            TemplateKey::KeyVariable(variable_name) => {
                self.create_variable_read(&variable_name, line_number)
            }
        };
        self.create_offset_read(variable_value, key_value, line_number)
    }

    /// `<variable>[<key>]` in a string: of `$GLOBALS`, the script's own
    /// variable of that name.
    fn create_offset_read(
        &mut self,
        variable_value: ScriptExpression,
        key_value: ScriptExpression,
        line_number: u32,
    ) -> ScriptExpression {
        if matches!(variable_value, ScriptExpression::ListGlobals { .. }) {
            return ScriptExpression::VariableByName {
                name_value: Box::new(self.program_reader.create_global_name(key_value)),
                line_number,
            };
        }
        ScriptExpression::ReadOffset {
            container_value: Box::new(variable_value),
            key_value: Box::new(key_value),
            line_number,
        }
    }

    /// The code in `{$...}`: a variable, with the offsets and calls after
    /// it, and nothing else, as in PHP.
    fn parse_template_code(&mut self) -> Result<ScriptExpression, ScriptError> {
        let primary_value = self.parse_primary()?;
        let key_items = self.parse_key_list()?;
        let mut part_value = self.read_key_list(primary_value, key_items)?;
        while self.is_mark_next(mark!("(")) {
            let call_line = self.peek_token().line_number;
            self.enter_nesting(call_line)?;
            part_value = self.parse_value_tail(part_value)?;
            self.leave_nesting();
            if self.is_mark_next(mark!("(")) {
                return Err(self.create_error(
                    ErrorKind::NotSupported,
                    "a call of what a call gives".to_string(),
                    call_line,
                ));
            }
        }
        Ok(part_value)
    }

    /// After `$GLOBALS`: `[<name>]`, one of the script's own variables,
    /// with what follows it as after any variable; or nothing, for all of
    /// them.
    fn parse_globals(&mut self, line_number: u32) -> Result<ScriptExpression, ScriptError> {
        if !self.is_mark_next(mark!("[")) {
            return Ok(self.program_reader.create_globals_list(line_number));
        }
        let start_line = self.take_line();
        if self.is_mark_next(mark!("]")) {
            return Err(self.create_error(
                ErrorKind::DeclarationMistake,
                "Cannot append to $GLOBALS".to_string(),
                line_number,
            ));
        }
        self.enter_nesting(start_line)?;
        let name_value = self.parse_expression()?;
        self.leave_nesting();
        self.expect_mark(mark!("]"))?;
        Ok(ScriptExpression::VariableByName {
            name_value: Box::new(self.program_reader.create_global_name(name_value)),
            line_number,
        })
    }

    /// [`create_assign_target`], which tells the program of a variable
    /// found by name whose elements change.
    fn create_assign_target(
        &mut self,
        primary_value: ScriptExpression,
        key_items: Vec<OffsetKey>,
    ) -> Result<(AssignTarget, u32), (ScriptExpression, Vec<OffsetKey>)> {
        if !key_items.is_empty() && matches!(primary_value, ScriptExpression::VariableByName { .. })
        {
            self.program_reader.changes_named_items = true;
        }
        create_assign_target(primary_value, key_items)
    }

    /// PHP's error for `$GLOBALS` itself changed.
    fn refuse_whole_globals(
        &self,
        changed_value: &ScriptExpression,
        line_number: u32,
    ) -> Result<(), ScriptError> {
        if !matches!(changed_value, ScriptExpression::ListGlobals { .. }) {
            return Ok(());
        }
        Err(self.create_error(
            ErrorKind::DeclarationMistake,
            "$GLOBALS can only be modified using the $GLOBALS[$name] = $value syntax".to_string(),
            line_number,
        ))
    }

    fn create_variable_read(&mut self, variable_name: &str, line_number: u32) -> ScriptExpression {
        if is_globals_name(variable_name) {
            return self.program_reader.create_globals_list(line_number);
        }
        ScriptExpression::VariableRead {
            variable_slot: self.program_reader.find_variable_slot(variable_name),
            line_number,
        }
    }

    /// The next token, if it gives a variable a value.
    fn peek_assign_kind(&self) -> Option<AssignKind> {
        let TokenKind::PunctuationMark(mark_text) = self.peek_token().token_kind else {
            return None;
        };
        let arithmetic_operator = match mark_text {
            mark!("=") => return Some(AssignKind::SetAlways),
            mark!("??=") => return Some(AssignKind::FillEmpty),
            mark!(".=") => return Some(AssignKind::CombineWith(CombineOperator::JoinText)),
            mark!("+=") => ArithmeticOperator::AddOperator,
            mark!("-=") => ArithmeticOperator::SubtractOperator,
            mark!("*=") => ArithmeticOperator::MultiplyOperator,
            mark!("/=") => ArithmeticOperator::DivideOperator,
            mark!("%=") => ArithmeticOperator::ModuloOperator,
            mark!("**=") => ArithmeticOperator::PowerOperator,
            mark!("&=") => ArithmeticOperator::BitAndOperator,
            mark!("|=") => ArithmeticOperator::BitOrOperator,
            mark!("^=") => ArithmeticOperator::BitXorOperator,
            mark!("<<=") => ArithmeticOperator::ShiftLeftOperator,
            mark!(">>=") => ArithmeticOperator::ShiftRightOperator,
            _ => return None,
        };
        Some(AssignKind::CombineWith(CombineOperator::ComputeNumber(
            arithmetic_operator,
        )))
    }

    /// The operator after a variable (`=`, `+=`, `??=`...), and the
    /// value it takes: everything up to an `and`, `or` or `xor`, so
    /// `$a = $b = 1` groups from the right.
    fn parse_assignment(
        &mut self,
        assign_target: AssignTarget,
        assign_kind: AssignKind,
        variable_line: u32,
    ) -> Result<ScriptExpression, ScriptError> {
        let operator_line = self.take_line();
        if let (AssignKind::FillEmpty, AssignTarget::TextOffset { key_items, .. }) =
            (assign_kind, &assign_target)
            && key_items.iter().any(Option::is_none)
        {
            return Err(self.create_error(
                ErrorKind::DeclarationMistake,
                "Cannot use [] for reading".to_string(),
                variable_line,
            ));
        }
        if matches!(assign_kind, AssignKind::SetAlways) && self.is_mark_next(mark!("&")) {
            return self.parse_reference(assign_target, variable_line);
        }
        self.enter_nesting(operator_line)?;
        let assigned_value = Box::new(self.parse_choice()?);
        self.leave_nesting();
        // PHP places the operation where its right side ends.
        let line_number = self.find_value_end_line().max(operator_line);
        let is_offset = matches!(assign_target, AssignTarget::TextOffset { .. });
        Ok(match (assign_kind, assign_target) {
            (AssignKind::SetAlways, assign_target @ AssignTarget::TextOffset { .. }) => {
                ScriptExpression::AssignOffset {
                    assign_target,
                    assigned_value,
                }
            }
            (_, AssignTarget::ElementList { .. } | AssignTarget::SharedTarget(_)) => {
                unreachable!("what takes an array apart is read on its own")
            }
            (AssignKind::SetAlways, AssignTarget::VariableSlot(variable_slot)) => {
                ScriptExpression::AssignVariable {
                    variable_slot,
                    assigned_value,
                    line_number: variable_line,
                }
            }
            (
                AssignKind::SetAlways,
                AssignTarget::NamedVariable {
                    name_value,
                    line_number,
                },
            ) => ScriptExpression::AssignByName {
                name_value,
                assigned_value,
                line_number,
            },
            (AssignKind::CombineWith(combine_operator), assign_target) => {
                if combine_operator == CombineOperator::JoinText {
                    self.program_reader.find_unset_scope().changes_in_place = true;
                }
                ScriptExpression::CombineAssign {
                    assign_target,
                    combine_operator,
                    right_value: assigned_value,
                    line_number: match is_offset {
                        // PHP names the line of the key.
                        true => variable_line,
                        false => line_number,
                    },
                }
            }
            (AssignKind::FillEmpty, assign_target) => ScriptExpression::FillAssign {
                assign_target,
                filling_value: assigned_value,
                line_number: variable_line,
            },
        })
    }

    /// After `$name =`: `&$other`.
    fn parse_reference(
        &mut self,
        assign_target: AssignTarget,
        line_number: u32,
    ) -> Result<ScriptExpression, ScriptError> {
        let mark_line = self.take_line();
        let assign_target = self.note_linked_target(assign_target);
        Ok(match self.parse_shared_value(mark_line)? {
            Ok(source_target) => ScriptExpression::AssignReference {
                assign_target,
                source_target,
                line_number,
            },
            Err(call_value) => ScriptExpression::AssignShared(Box::new(AssignShared {
                assign_target,
                source_value: create_shared_call(
                    call_value,
                    SharedUse::AssignedReference,
                    line_number,
                ),
                line_number,
            })),
        })
    }

    /// After `++` or `--`: the variable it changes first.
    fn parse_prefix_step(
        &mut self,
        step_direction: StepDirection,
    ) -> Result<ScriptExpression, ScriptError> {
        let variable_token = self.peek_token();
        if !matches!(
            variable_token.token_kind,
            TokenKind::VariableName(_) | TokenKind::PunctuationMark(mark!("$"))
        ) {
            return Err(self.create_unexpected_error(variable_token, "a variable"));
        }
        let primary_value = self.parse_primary()?;
        self.refuse_whole_globals(&primary_value, variable_token.line_number)?;
        let key_items = self.parse_key_list()?;
        let Ok((assign_target, line_number)) = self.create_changed_target(primary_value, key_items)
        else {
            unreachable!("the token starts a variable");
        };
        Ok(ScriptExpression::StepVariable {
            assign_target,
            step_direction,
            gives_new_value: true,
            line_number,
        })
    }

    fn parse_primary(&mut self) -> Result<ScriptExpression, ScriptError> {
        let start_offset = self.token_offset;
        let source_token = self.take_token();
        let line_number = source_token.line_number;
        let word_kind = source_token.word_kind;
        match &source_token.token_kind {
            TokenKind::IntegerLiteral(integer_value) => Ok(ScriptExpression::ConstantValue(
                ScriptConstant::IntegerNumber(*integer_value),
            )),
            TokenKind::FloatLiteral(float_value) => Ok(ScriptExpression::ConstantValue(
                ScriptConstant::FloatNumber(*float_value),
            )),
            TokenKind::QuotedString(text_bytes) => Ok(ScriptExpression::ConstantValue(
                ScriptConstant::TextBytes(text_bytes.to_vec()),
            )),
            TokenKind::TemplateStart => self.parse_template(line_number),
            TokenKind::VariableName(variable_name) if is_globals_name(variable_name) => {
                self.parse_globals(line_number)
            }
            TokenKind::VariableName(variable_name) => Ok(ScriptExpression::VariableRead {
                variable_slot: self.program_reader.find_variable_slot(variable_name),
                line_number,
            }),
            TokenKind::PunctuationMark(mark!("(")) => {
                let inner_value = self.parse_expression()?;
                self.expect_mark(mark!(")"))?;
                Ok(inner_value)
            }
            TokenKind::PunctuationMark(mark!("[")) if self.is_pattern_ahead(start_offset) => {
                self.token_offset = start_offset;
                self.parse_take_apart()
            }
            TokenKind::PunctuationMark(mark!("[")) => {
                self.parse_array_literal(line_number, mark!("]"))
            }
            TokenKind::NameWord(_)
                if word_kind == word!("list") && self.is_mark_next(mark!("(")) =>
            {
                self.token_offset = start_offset;
                self.parse_take_apart()
            }
            TokenKind::PunctuationMark(mark!("$")) => self.parse_variable_by_name(line_number),
            TokenKind::PunctuationMark(mark!("++")) => {
                self.parse_prefix_step(StepDirection::StepUp)
            }
            TokenKind::PunctuationMark(mark!("--")) => {
                self.parse_prefix_step(StepDirection::StepDown)
            }
            TokenKind::PunctuationMark(mark!("&")) => Err(self.create_error(
                ErrorKind::NotSupported,
                "a reference (\"&\")".to_string(),
                line_number,
            )),
            TokenKind::NameWord(_)
                if !self.peek_token().is_mark(mark!("("))
                    && find_constant_word(word_kind).is_some() =>
            {
                Ok(ScriptExpression::ConstantValue(
                    find_constant_word(word_kind).expect("checked just above"),
                ))
            }
            TokenKind::NameWord(_) if word_kind == word!("print") => {
                self.enter_nesting(line_number)?;
                let printed_value = Box::new(self.parse_choice()?);
                self.leave_nesting();
                // PHP names the line of the value's last token.
                let line_number = self.token_items[self.token_offset.saturating_sub(1)].line_number;
                Ok(ScriptExpression::PrintValue {
                    printed_value,
                    line_number,
                })
            }
            TokenKind::NameWord(_) if word_kind == word!("exit") || word_kind == word!("die") => {
                if self.is_function_value_next() {
                    return Err(self.create_error(
                        ErrorKind::NotSupported,
                        "exit(...) as a value".to_string(),
                        line_number,
                    ));
                }
                let mut argument_list = if self.is_mark_next(mark!("(")) {
                    self.parse_argument_list()?
                } else {
                    ArgumentList::default()
                };
                argument_list.drop_own_names("exit");
                // PHP names the line it ends on.
                argument_list.line_number = if self.token_offset == start_offset + 1 {
                    self.peek_token().line_number
                } else {
                    self.token_items[self.token_offset - 1].line_number
                };
                // PHP calls `exit` for `die` too.
                Ok(argument_list.create_found_call(create_text_constant("exit")))
            }
            TokenKind::NameWord(_)
                if word_kind == word!("match") && self.is_mark_next(mark!("(")) =>
            {
                self.parse_match(line_number)
            }
            TokenKind::NameWord(_) if word_kind == word!("__function__") => {
                Ok(self.create_function_text(line_number))
            }
            TokenKind::NameWord(_) if word_kind == word!("rand") => {
                self.parse_rand_call(line_number)
            }
            TokenKind::NameWord(_) if find_include_kind(word_kind).is_some() => {
                let include_kind = find_include_kind(word_kind).expect("checked just above");
                self.parse_include(line_number, include_kind)
            }
            TokenKind::NameWord(_)
                if word_kind == word!("array") && self.is_mark_next(mark!("(")) =>
            {
                self.skip_token();
                self.parse_array_literal(line_number, mark!(")"))
            }
            TokenKind::NameWord(_)
                if word_kind == word!("isset") && self.is_mark_next(mark!("(")) =>
            {
                self.parse_isset()
            }
            TokenKind::NameWord(_)
                if word_kind == word!("empty") && self.is_mark_next(mark!("(")) =>
            {
                self.parse_empty()
            }
            TokenKind::NameWord(_)
                if word_kind == word!("eval") && self.is_mark_next(mark!("(")) =>
            {
                self.parse_eval(line_number)
            }
            TokenKind::NameWord(_)
                if (word_kind == word!("function") || word_kind == word!("fn"))
                    && self.is_closure_next(0) =>
            {
                self.parse_closure((word_kind == word!("fn"), false), line_number)
            }
            TokenKind::NameWord(_)
                if word_kind == word!("static")
                    && (self.is_word_next(word!("function")) || self.is_word_next(word!("fn")))
                    && self.is_closure_next(1) =>
            {
                let function_token = self.take_token();
                self.parse_closure(
                    (function_token.word_kind == word!("fn"), true),
                    function_token.line_number,
                )
            }
            TokenKind::NameWord(name_word)
                if self.is_function_value_next()
                    && (word_kind.is_own_call() || !word_kind.is_reserved()) =>
            {
                self.parse_function_value(create_text_constant(name_word))
            }
            TokenKind::NameWord(_)
                if self.peek_token().is_mark(mark!("(")) && word_kind.is_own_call() =>
            {
                self.parse_own_call(word_kind.find_text())
            }
            TokenKind::NameWord(name_word)
                if self.peek_token().is_mark(mark!("(")) && !word_kind.is_reserved() =>
            {
                match find_function_name(name_word) {
                    Some(lower_name) => Ok(self
                        .parse_argument_list()?
                        .create_found_call(create_text_constant(lower_name))),
                    None => self.parse_function_call(name_word),
                }
            }
            TokenKind::NameWord(_)
                if word_kind == word!("__file__")
                    || word_kind == word!("__dir__")
                    || word_kind == word!("__line__") =>
            {
                let fixes_place_paths = self.program_reader.fixes_place_paths;
                Ok(match word_kind.find_text() {
                    "__file__" if fixes_place_paths => ScriptExpression::ConstantValue(
                        ScriptConstant::TextBytes(self.canonical_path.as_bytes().to_vec()),
                    ),
                    "__dir__" if fixes_place_paths => {
                        ScriptExpression::ConstantValue(ScriptConstant::TextBytes(
                            find_folder_path(self.canonical_path).as_bytes().to_vec(),
                        ))
                    }
                    "__file__" => ScriptExpression::PlacePath {
                        place_text: self.canonical_path.to_string(),
                        added_bytes: Vec::new(),
                    },
                    "__dir__" => ScriptExpression::PlacePath {
                        place_text: find_folder_path(self.canonical_path).to_string(),
                        added_bytes: Vec::new(),
                    },
                    _ => ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(i64::from(
                        line_number,
                    ))),
                })
            }
            TokenKind::NameWord(name_word)
                if word_kind.is_free()
                    && !word_kind.is_magic()
                    && !matches!(
                        self.peek_token().token_kind,
                        TokenKind::PunctuationMark(mark!("("))
                            | TokenKind::UnknownOperator("::" | "\\")
                    ) =>
            {
                // The levels of errors are known now.
                if let Some(level_value) =
                    crate::php_messages::find_level_constant(name_word.as_bytes())
                {
                    return Ok(ScriptExpression::ConstantValue(
                        ScriptConstant::IntegerNumber(level_value),
                    ));
                }
                if let Some(number_view) =
                    crate::value_rules::find_number_constant(name_word.as_bytes())
                {
                    return Ok(ScriptExpression::ConstantValue(match number_view {
                        ValueView::IntegerNumber(integer_value) => {
                            ScriptConstant::IntegerNumber(integer_value)
                        }
                        ValueView::FloatNumber(float_value) => {
                            ScriptConstant::FloatNumber(float_value)
                        }
                        ValueView::TextBytes(text_bytes) => {
                            ScriptConstant::TextBytes(text_bytes.to_vec())
                        }
                        ValueView::NullValue
                        | ValueView::BooleanValue(_)
                        | ValueView::ArrayItems(_)
                        | ValueView::ClosureItem(_) => {
                            unreachable!("no constant of numbers is one")
                        }
                    }));
                }
                if let Some(constant_item) =
                    crate::extension_registry::find_constant(name_word.as_bytes())
                {
                    return Ok(ScriptExpression::ConstantValue(create_extension_constant(
                        constant_item.constant_value,
                    )));
                }
                if is_php_constant(name_word.as_bytes()) {
                    return Err(self.create_error(
                        ErrorKind::NotSupported,
                        format!("the constant {name_word}"),
                        line_number,
                    ));
                }
                Ok(ScriptExpression::ReadConstant {
                    constant_name: name_word.to_string(),
                    line_number,
                })
            }
            _ => {
                // Put it back, to name it with the next token in view.
                self.token_offset = start_offset;
                Err(self.create_unexpected_error(source_token, "a value"))
            }
        }
    }

    /// After `[` or `array(`: the elements, up to `close_mark`.
    fn parse_array_literal(
        &mut self,
        line_number: u32,
        close_mark: MarkKind,
    ) -> Result<ScriptExpression, ScriptError> {
        self.enter_nesting(line_number)?;
        let mut element_items: Vec<ArrayElement> = Vec::new();
        while !self.is_mark_next(close_mark) {
            let element_token = self.peek_token();
            if element_token.is_mark(mark!(",")) {
                return Err(self.create_error(
                    ErrorKind::DeclarationMistake,
                    "Cannot use empty array elements in arrays".to_string(),
                    // PHP's line: that of the last one before it.
                    element_items
                        .last()
                        .map_or(element_token.line_number, |last_element| {
                            last_element.line_number
                        }),
                ));
            }
            let is_spread = element_token.token_kind == TokenKind::UnknownOperator("...");
            if is_spread {
                self.skip_token();
            }
            let mut element_line = self.peek_token().line_number;
            let mut element_value = self.parse_element_value(is_spread)?;
            let mut key_value = None;
            if self.is_mark_next(mark!("=>")) && !is_spread && !element_value.is_shared_element() {
                self.skip_token();
                element_line = self.peek_token().line_number;
                key_value = Some(core::mem::replace(
                    &mut element_value,
                    self.parse_element_value(false)?,
                ));
            }
            element_items.push(ArrayElement {
                key_value,
                element_value,
                is_spread,
                line_number: element_line,
            });
            if self.is_mark_next(mark!(",")) {
                self.skip_token();
            } else if !self.is_mark_next(close_mark) {
                return Err(
                    self.create_unexpected_error(self.peek_token(), "\",\" or the array's end")
                );
            }
        }
        self.skip_token();
        self.leave_nesting();
        if let Some((type_name, spread_line)) = find_refused_spread(&element_items) {
            return Err(self.create_error(
                ErrorKind::DeclarationMistake,
                format!("Only arrays and Traversables can be unpacked, {type_name} given"),
                spread_line,
            ));
        }
        if let Some(key_line) = find_refused_key(&element_items) {
            return Err(self.create_error(
                ErrorKind::DeclarationMistake,
                "Illegal offset type".to_string(),
                key_line,
            ));
        }
        Ok(ScriptExpression::ArrayLiteral {
            element_items,
            line_number,
        })
    }

    /// An array's element: a value, or `&$name`.
    fn parse_element_value(&mut self, is_spread: bool) -> Result<ScriptExpression, ScriptError> {
        if is_spread || !self.is_mark_next(mark!("&")) {
            return self.parse_expression();
        }
        let mark_line = self.take_line();
        Ok(match self.parse_shared_value(mark_line)? {
            Ok(AssignTarget::VariableSlot(variable_slot)) => {
                ScriptExpression::ShareVariable { variable_slot }
            }
            Ok(element_target) => ScriptExpression::ShareElement {
                element_target,
                is_argument: false,
            },
            Err(_) => {
                return Err(self.create_error(
                    ErrorKind::DeclarationMistake,
                    "Can't use function return value in write context".to_string(),
                    mark_line,
                ));
            }
        })
    }

    /// After `match`: `(<subject>) { <value>, <value> => <result>, ... }`.
    fn parse_match(&mut self, line_number: u32) -> Result<ScriptExpression, ScriptError> {
        self.enter_nesting(line_number)?;
        let subject_value = Box::new(self.parse_condition()?);
        let subject_line = self.find_value_end_line();
        let mut ahead_line = Some(subject_line);
        self.expect_mark(mark!("{"))?;
        let mut arm_items: Vec<MatchArm> = Vec::new();
        let mut end_line = subject_line;
        while !self.is_mark_next(mark!("}")) {
            let mut condition_items = Vec::new();
            let is_default = self.is_word_next(word!("default"));
            if is_default {
                self.skip_token();
                if self.is_mark_next(mark!(",")) {
                    self.skip_token();
                }
            } else {
                loop {
                    condition_items.push(self.parse_compared_value(&mut ahead_line)?);
                    if !self.is_mark_next(mark!(",")) {
                        break;
                    }
                    self.skip_token();
                    if self.is_mark_next(mark!("=>")) {
                        break;
                    }
                }
            }
            self.expect_mark(mark!("=>"))?;
            let value_line = self.peek_token().line_number;
            let arm_value = self.parse_expression()?;
            end_line = self.find_value_end_line();
            if is_default
                && arm_items
                    .iter()
                    .any(|match_arm| match_arm.condition_items.is_empty())
            {
                return Err(self.create_error(
                    ErrorKind::DeclarationMistake,
                    "Match expressions may only contain one default arm".to_string(),
                    value_line,
                ));
            }
            arm_items.push(MatchArm {
                condition_items,
                arm_value,
            });
            if !self.is_mark_next(mark!(",")) {
                break;
            }
            self.skip_token();
        }
        self.expect_mark(mark!("}"))?;
        self.last_match = (self.token_offset - 1, end_line);
        self.leave_nesting();
        Ok(ScriptExpression::MatchValue {
            subject_value,
            arm_items,
            line_number: subject_line,
        })
    }

    /// After a `$` that a `$` or `{` follows: `$name`, `$$name` and so on,
    /// or `{<value>}`, whose value is a variable's name.
    fn parse_variable_by_name(
        &mut self,
        line_number: u32,
    ) -> Result<ScriptExpression, ScriptError> {
        self.enter_nesting(line_number)?;
        let name_value = if self.is_mark_next(mark!("{")) {
            self.skip_token();
            let name_value = self.parse_expression()?;
            self.expect_mark(mark!("}"))?;
            // A name written there is the variable of that name.
            if let ScriptExpression::ConstantValue(ScriptConstant::TextBytes(name_bytes)) =
                &name_value
                && let Ok(variable_name) = core::str::from_utf8(name_bytes)
                && name_bytes != b"this"
                && check_special_name(name_bytes, false).is_ok()
            {
                self.leave_nesting();
                return match is_globals_name(variable_name) {
                    true => self.parse_globals(line_number),
                    false => Ok(self.create_variable_read(variable_name, line_number)),
                };
            }
            name_value
        } else {
            // `$$$name` is `${${$name}}`.
            let name_offset = self.token_offset;
            let name_token = self.take_token();
            match &name_token.token_kind {
                TokenKind::VariableName(variable_name) => {
                    self.create_variable_read(variable_name, name_token.line_number)
                }
                TokenKind::PunctuationMark(mark!("$")) => {
                    self.parse_variable_by_name(name_token.line_number)?
                }
                _ => {
                    self.token_offset = name_offset;
                    return Err(self.create_unexpected_error(name_token, "a variable"));
                }
            }
        };
        self.leave_nesting();
        self.program_reader.mark_any_variable();
        Ok(ScriptExpression::VariableByName {
            name_value: Box::new(name_value),
            line_number,
        })
    }

    /// After `eval`: `(code)`. The scope keeps its variables' names, which
    /// the code finds its variables by.
    fn parse_eval(&mut self, line_number: u32) -> Result<ScriptExpression, ScriptError> {
        self.expect_mark(mark!("("))?;
        self.enter_nesting(line_number)?;
        let code_value = self.parse_expression()?;
        self.leave_nesting();
        self.expect_mark(mark!(")"))?;
        self.mark_arriving_code();
        Ok(ScriptExpression::EvalCode {
            code_value: Box::new(code_value),
            line_number,
        })
    }

    /// After `rand`: `(min, max)`. With no values, or a wrong number of
    /// them, it is a call as any other's.
    fn parse_rand_call(&mut self, line_number: u32) -> Result<ScriptExpression, ScriptError> {
        let mut argument_list = self.parse_argument_list()?;
        argument_list.drop_own_names("rand");
        // PHP names the line where the call starts.
        argument_list.line_number = line_number;
        if !argument_list.name_items.is_empty() || argument_list.argument_items.len() != 2 {
            return Ok(argument_list.create_own_call("rand"));
        }
        // With `...$values`, a call by its name.
        if let Some(ScriptExpression::SpreadValue { .. }) = argument_list.argument_items.last() {
            return Ok(ScriptExpression::CallByName {
                name_value: Box::new(create_text_constant("rand")),
                argument_items: argument_list.argument_items,
                argument_lines: argument_list.argument_lines,
                find_kind: FindKind::VariableCall,
                is_named: true,
                line_number,
            });
        }
        let Ok([minimum_value, maximum_value]) =
            <[ScriptExpression; 2]>::try_from(argument_list.argument_items)
        else {
            unreachable!("two values");
        };
        Ok(ScriptExpression::RandomNumber {
            minimum_value: Box::new(minimum_value),
            maximum_value: Box::new(maximum_value),
            line_number,
        })
    }

    /// After `include`, `include_once`, `require` or `require_once`: the
    /// path, any expression (in parentheses or not). A fixed name is read
    /// now, so that it is checked before anything runs; another path is
    /// read when the include runs (also a fixed name that would include
    /// itself without end, or that can't be read now). Code that arrives
    /// while the script runs reads every file then: the functions a file
    /// declares exist for the whole script, longer than that code does, and
    /// the file may change between two runs of the same code.
    fn parse_include(
        &mut self,
        line_number: u32,
        include_kind: IncludeKind,
    ) -> Result<ScriptExpression, ScriptError> {
        self.enter_nesting(line_number)?;
        let path_value = self.parse_expression()?;
        self.leave_nesting();
        if !self.program_reader.is_eval_code
            && let Some(name_bytes) = find_fixed_text(&path_value)
            && let Ok(include_name) = core::str::from_utf8(&name_bytes)
            && !include_name.is_empty()
            && !include_name.contains('\0')
            && let Some(file_index) =
                self.read_fixed_include(include_name, include_kind, line_number)?
        {
            let checked_name = self.program_reader.checks_files.then(|| {
                self.program_reader.find_scope().includes_checked = true;
                include_name.to_string()
            });
            return Ok(ScriptExpression::IncludeFile {
                file_index,
                include_kind,
                checked_name,
                line_number,
            });
        }
        self.mark_arriving_code();
        Ok(ScriptExpression::IncludePath {
            path_value: Box::new(path_value),
            include_kind,
            line_number,
        })
    }

    /// The scope being read runs code that is read while the script runs.
    fn mark_arriving_code(&mut self) {
        self.program_reader.uses_eval = true;
        self.program_reader.mark_any_variable();
        self.program_reader.find_scope().runs_arriving_code = true;
        self.program_reader.mark_any_unset();
    }

    /// The file an include of a fixed name runs, read now; `None` when it
    /// is read when the include runs instead (it is being read already, or
    /// it can't be read now).
    fn read_fixed_include(
        &mut self,
        include_name: &str,
        include_kind: IncludeKind,
        line_number: u32,
    ) -> Result<Option<usize>, ScriptError> {
        let include_path = resolve_include_path(self.file_path, include_name);
        if self
            .program_reader
            .reading_path_items
            .contains(&include_path)
        {
            return Ok(None);
        }
        let scope_function = self.program_reader.find_scope_function();
        if let Some(&file_index) = self
            .program_reader
            .file_index_map
            .get(&(include_path.clone(), scope_function))
        {
            return Ok(Some(file_index));
        }
        if self.program_reader.reading_path_items.len() >= MAX_INCLUDE_DEPTH {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                format!(
                    "{}() of files nested deeper than {MAX_INCLUDE_DEPTH} files",
                    include_kind.find_word()
                ),
                line_number,
            ));
        }
        let mut real_path = None;
        let (file_check, source_bytes) = if self.program_reader.checks_files {
            let file_second = *self
                .program_reader
                .start_second
                .get_or_insert_with(read_file_second);
            let folder_store = &mut self.program_reader.folder_store;
            let checked_file = FileCheck::read_file(&include_path, file_second, || {
                // The folders are looked for once, at the start.
                match folder_store.open_file(&include_path, 0) {
                    Some((file_path, opened_file)) => {
                        real_path = Some(file_path);
                        Some(opened_file)
                    }
                    None => OpenedFile::open_file(&include_path).ok(),
                }
            });
            let Some((file_check, source_bytes)) = checked_file else {
                return Ok(None);
            };
            (Some(file_check), source_bytes)
        } else {
            let Ok(source_bytes) = read_file_bytes(&include_path) else {
                return Ok(None);
            };
            (None, source_bytes)
        };
        let include_file_name = name_include_file(self.file_name, include_name);
        self.enter_nesting(line_number)?;
        self.program_reader.first_real_path = real_path;
        let file_index = self.program_reader.load_file(
            &include_path,
            &include_file_name,
            &source_bytes,
            file_check,
        )?;
        self.leave_nesting();
        Ok(Some(file_index))
    }

    /// After `function`: `name($first, $second) { ... }`. At the top level
    /// of a file, the script's own functions exist from its start, and an
    /// included file's from the moment its `include` runs. Anywhere else
    /// (in an `if`, a loop, a function), it gives the statement from
    /// which the function exists.
    fn parse_function_declaration(
        &mut self,
        line_number: u32,
    ) -> Result<Option<ScriptStatement>, ScriptError> {
        let gives_reference = self.is_mark_next(mark!("&"));
        if gives_reference {
            self.skip_token();
        }
        let name_token = self.peek_token();
        let declaration_token = self.token_offset;
        let function_name = match &name_token.token_kind {
            TokenKind::NameWord(name_word) if !name_token.word_kind.is_reserved() => {
                name_word.clone()
            }
            other_kind => {
                return Err(self.create_error(
                    ErrorKind::SyntaxMistake,
                    format!(
                        "unexpected {}, expecting a function's name",
                        describe_token(other_kind)
                    ),
                    name_token.line_number,
                ));
            }
        };
        self.skip_token();
        self.check_declared_name(&function_name, line_number)?;
        let is_top_level = self.block_depth == self.brace_depth && self.running_function.is_none();
        let is_on_from_start = is_top_level && self.file_index == 0;
        let (function_index, is_read_again) = self
            .program_reader
            .find_declared_index(&function_name, (self.file_path, declaration_token));
        if is_on_from_start {
            self.start_function(&function_name, function_index, line_number)?;
        }
        self.program_reader.declared_line_items[function_index] = Some(line_number);
        if is_top_level {
            self.declared_function_items
                .push((function_index, line_number));
        }
        let (function_body, _) = self.parse_function_body(
            (function_index, &function_name),
            line_number,
            (gives_reference, BodyForm::StatementList),
            is_top_level,
        )?;
        let declare_statement = (!is_top_level).then_some(ScriptStatement::DeclareFunction {
            function_index,
            line_number,
        });
        if is_read_again {
            return Ok(declare_statement);
        }
        let script_function = &mut self.program_reader.function_items[function_index];
        // The name as the declaration writes it.
        if script_function.function_name != function_name {
            script_function.first_name = Some(core::mem::replace(
                &mut script_function.function_name,
                function_name.into_owned(),
            ));
        }
        script_function.function_body = Some(function_body);
        Ok(declare_statement)
    }

    /// A function from its parameters to its end, and the values a closure
    /// takes along.
    fn parse_function_body(
        &mut self,
        (function_index, function_name): (usize, &str),
        line_number: u32,
        (gives_reference, body_form): (bool, BodyForm),
        is_top_level: bool,
    ) -> Result<(FunctionBody, Vec<CapturedValue>), ScriptError> {
        // `__FUNCTION__` in a default value is this function's name.
        let outer_function = self.running_function.replace(function_name.to_string());
        let ParameterList {
            parameter_names,
            parameter_items,
            rest_line,
            is_rest_reference,
            first_mistake,
        } = self.parse_parameter_list()?;
        let use_items = match body_form {
            BodyForm::ClosureStatements => self.parse_use_list()?,
            BodyForm::StatementList | BodyForm::ArrowValue => Vec::new(),
        };
        let returned_type = self.parse_returned_type(line_number)?;
        // PHP looks at the type of what the function returns first.
        if let Some(first_mistake) = first_mistake {
            return Err(first_mistake);
        }
        let mut value_items = self.create_captured(&parameter_names, &use_items)?;
        self.expect_mark(match body_form {
            BodyForm::ArrowValue => mark!("=>"),
            BodyForm::StatementList | BodyForm::ClosureStatements => mark!("{"),
        })?;
        self.enter_nesting(line_number)?;
        let mut function_scope = VariableScope {
            scope_function: Some(function_index),
            // The rest is made of the values the call keeps.
            keeps_argument_list: rest_line.is_some(),
            arrow_slots: (body_form == BodyForm::ArrowValue).then(Vec::new),
            closure_statics: (body_form == BodyForm::ClosureStatements).then(Vec::new),
            ..VariableScope::default()
        };
        for parameter_name in &parameter_names {
            function_scope.variable_names.add_name(parameter_name);
        }
        let mut captured_items: Vec<CapturedVariable> = use_items
            .iter()
            .map(|use_item| CapturedVariable {
                variable_slot: function_scope
                    .variable_names
                    .add_name(&use_item.variable_name),
                is_reference: use_item.is_reference,
                is_set: true,
            })
            .collect();
        // A `static` of a name after `use` is one too many, as a second
        // `static` is.
        for captured_variable in &captured_items {
            function_scope
                .static_slot_items
                .add_slot(captured_variable.variable_slot);
        }
        if parameter_items
            .iter()
            .any(|function_parameter| function_parameter.is_reference)
            || use_items.iter().any(|use_item| use_item.is_reference)
        {
            self.program_reader.uses_references = true;
        }
        self.program_reader.scope_items.push(function_scope);
        let outer_scope = core::mem::take(&mut self.control_scope);
        let outer_type = core::mem::replace(&mut self.returned_type, returned_type);
        let outer_giving = core::mem::replace(&mut self.gives_reference, gives_reference);
        let mut body_result = match body_form {
            BodyForm::ArrowValue => self.parse_arrow_value(),
            BodyForm::StatementList | BodyForm::ClosureStatements => self
                .parse_statement_list(ListEnd::CloseBrace)
                .and_then(|statement_list| self.check_labels().map(|()| statement_list)),
        };
        self.gives_reference = outer_giving;
        self.control_scope = outer_scope;
        self.returned_type = outer_type;
        // The body's end is the last token taken.
        let last_line = self.token_items[self.token_offset.saturating_sub(1)].line_number;
        // It gives `null` at its end, with the notice for that.
        if gives_reference
            && body_form != BodyForm::ArrowValue
            && let Ok(statement_list) = &mut body_result
        {
            statement_list.push(ScriptStatement::ReturnValue {
                return_value: Some(create_shared_call(
                    ScriptExpression::ConstantValue(ScriptConstant::NullValue),
                    SharedUse::GivenReference,
                    last_line,
                )),
                line_number: last_line,
            });
        }
        self.running_function = outer_function;
        let mut function_scope = self
            .program_reader
            .scope_items
            .pop()
            .expect("the function's scope was pushed");
        let statement_list = body_result?;
        self.program_reader.links_globals |= function_scope.runs_arriving_code;
        if self.program_reader.is_eval_code
            && (function_scope.runs_arriving_code || function_scope.links_names)
        {
            self.program_reader
                .sharing_scopes
                .push(Some(function_index as u32));
        }
        if function_scope.includes_checked {
            let checked_function_items = &mut self.program_reader.checked_function_items;
            checked_function_items.push(function_index);
        }
        self.leave_nesting();
        for (static_slot, start_value) in function_scope.closure_statics.take().unwrap_or_default()
        {
            captured_items.push(CapturedVariable {
                variable_slot: static_slot,
                is_reference: true,
                is_set: true,
            });
            value_items.push(CapturedValue::NewReference(start_value));
        }
        // An arrow function takes along what it names, but for its
        // parameters.
        let given_count = parameter_names.len();
        for arrow_slot in function_scope.arrow_slots.take().unwrap_or_default() {
            if arrow_slot < given_count {
                continue;
            }
            let Some(variable_name) = function_scope.variable_names.find_name(arrow_slot) else {
                continue;
            };
            captured_items.push(CapturedVariable {
                variable_slot: arrow_slot,
                is_reference: false,
                is_set: false,
            });
            value_items.push(CapturedValue::ValueIfSet(ScriptExpression::VariableRead {
                variable_slot: self.program_reader.find_variable_slot(variable_name),
                line_number,
            }));
        }
        let function_body = FunctionBody {
            file_index: self.file_index,
            declared_line: line_number,
            is_top_level,
            parameter_items,
            captured_items,
            returned_type,
            last_line,
            finds_variables_by_name: function_scope.finds_variables_by_name,
            variable_names: function_scope.take_names(),
            statement_list,
            unset_scope: function_scope.unset_scope,
            keeps_argument_list: function_scope.keeps_argument_list,
            rest_line,
            is_rest_reference,
            gives_reference,
        };
        Ok((function_body, value_items))
    }

    /// Whether the token `token_distance` from the next one is the `(` of
    /// a function with no name, or the `&` before it.
    fn is_closure_next(&self, token_distance: usize) -> bool {
        let is_mark_at = |token_index: usize, mark_kind: MarkKind| {
            self.token_items
                .get(token_index)
                .is_some_and(|source_token| source_token.is_mark(mark_kind))
        };
        let mark_index = self.token_offset + token_distance;
        is_mark_at(mark_index, mark!("("))
            || is_mark_at(mark_index, mark!("&")) && is_mark_at(mark_index + 1, mark!("("))
    }

    /// Whether an arrow function is next.
    fn is_arrow_next(&self) -> bool {
        self.is_word_next(word!("fn")) && self.is_closure_next(1)
            || self.is_word_next(word!("static"))
                && self.peek_next_token().word_kind == word!("fn")
                && self.is_closure_next(2)
    }

    /// Whether `(...)` is next: the function itself is the value.
    fn is_function_value_next(&self) -> bool {
        self.is_mark_next(mark!("("))
            && self.peek_next_token().token_kind == TokenKind::UnknownOperator("...")
            && self
                .token_items
                .get(self.token_offset + 2)
                .is_some_and(|source_token| source_token.is_mark(mark!(")")))
    }

    /// `(...)` after what names a function.
    fn parse_function_value(
        &mut self,
        name_value: ScriptExpression,
    ) -> Result<ScriptExpression, ScriptError> {
        let line_number = self.token_items[self.token_offset.saturating_sub(1)].line_number;
        if let ScriptExpression::ConstantValue(ScriptConstant::TextBytes(name_bytes)) = &name_value
            && find_named_own(name_bytes) == Some(SET_TYPE_FUNCTION)
        {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                "settype(...)".to_string(),
                line_number,
            ));
        }
        for _ in 0..3 {
            self.skip_token();
        }
        self.program_reader.makes_closures = true;
        Ok(ScriptExpression::FunctionValue {
            name_value: Box::new(name_value),
            line_number,
        })
    }

    /// `__FUNCTION__`: the path in a closure's name is that of the place a
    /// compiled program runs in.
    fn create_function_text(&self, line_number: u32) -> ScriptExpression {
        let function_name = self.running_function.as_deref().unwrap_or_default();
        let path_length = self.canonical_path.len();
        let path_offset = (path_length != 0
            && function_name.starts_with("{closure:")
            && !self.program_reader.fixes_place_paths)
            .then(|| {
                function_name
                    .as_bytes()
                    .windows(path_length)
                    .position(|part_bytes| part_bytes == self.canonical_path.as_bytes())
            })
            .flatten();
        let Some(path_offset) = path_offset else {
            return create_text_constant(function_name);
        };
        let name_head = &function_name[..path_offset];
        let path_text = ScriptExpression::PlacePath {
            place_text: self.canonical_path.to_string(),
            added_bytes: function_name.as_bytes()[path_offset + path_length..].to_vec(),
        };
        join_place_text(create_text_constant(name_head), path_text, line_number)
    }

    /// After `function` or `fn`, of a function with no name.
    fn parse_closure(
        &mut self,
        (is_arrow, is_static): (bool, bool),
        line_number: u32,
    ) -> Result<ScriptExpression, ScriptError> {
        let declaration_token = self.token_offset;
        let gives_reference = self.is_mark_next(mark!("&"));
        if gives_reference {
            self.skip_token();
        }
        // PHP's name for it, which its messages show.
        let function_name = match &self.running_function {
            Some(outer_name) if outer_name.starts_with("{closure:") => {
                format!("{{closure:{outer_name}:{line_number}}}")
            }
            Some(outer_name) => format!("{{closure:{outer_name}():{line_number}}}"),
            None => format!("{{closure:{}:{line_number}}}", self.canonical_path),
        };
        let (function_index, is_read_again) = self
            .program_reader
            .find_closure_index(&function_name, (self.file_path, declaration_token));
        let body_form = match is_arrow {
            true => BodyForm::ArrowValue,
            false => BodyForm::ClosureStatements,
        };
        self.enter_nesting(line_number)?;
        let (function_body, value_items) = self.parse_function_body(
            (function_index, &function_name),
            line_number,
            (gives_reference, body_form),
            false,
        )?;
        self.leave_nesting();
        if !is_read_again {
            self.program_reader.function_items[function_index].function_body = Some(function_body);
        }
        self.program_reader.makes_closures = true;
        Ok(ScriptExpression::CreateClosure(Box::new(ClosureCreation {
            function_index,
            value_items,
            line_number,
            is_arrow,
            is_static,
        })))
    }

    /// The value after `=>` of an arrow function, which it returns.
    fn parse_arrow_value(&mut self) -> Result<Vec<ScriptStatement>, ScriptError> {
        let return_value = self.parse_expression()?;
        let line_number = self.token_items[self.token_offset.saturating_sub(1)].line_number;
        let return_value = match self.returned_type {
            // It gives nothing: its value is only worked out.
            Some(TypeSet::VOID_TYPE | TypeSet::NEVER_TYPE) => {
                return Ok(vec![ScriptStatement::EvaluateExpression(return_value)]);
            }
            _ if self.gives_reference => self.share_returned(Some(return_value), line_number)?,
            _ => return_value,
        };
        Ok(vec![ScriptStatement::ReturnValue {
            return_value: Some(return_value),
            line_number,
        }])
    }

    /// `use ($name, &$other)` after a closure's parameters, if it is next.
    fn parse_use_list(&mut self) -> Result<Vec<UseItem>, ScriptError> {
        let mut use_items: Vec<UseItem> = Vec::new();
        if !self.is_word_next(word!("use")) {
            return Ok(use_items);
        }
        self.skip_token();
        self.expect_mark(mark!("("))?;
        loop {
            let is_reference = self.is_mark_next(mark!("&"));
            if is_reference {
                self.skip_token();
            }
            let variable_token = self.take_token();
            let TokenKind::VariableName(variable_name) = &variable_token.token_kind else {
                return Err(self.create_unexpected_error(variable_token, "a variable"));
            };
            use_items.push(UseItem {
                variable_name: variable_name.to_string(),
                is_reference,
                line_number: variable_token.line_number,
            });
            if self.is_mark_next(mark!(",")) {
                self.skip_token();
                if !self.is_mark_next(mark!(")")) {
                    continue;
                }
            }
            self.expect_mark(mark!(")"))?;
            return Ok(use_items);
        }
    }

    /// The values a closure takes along by `use`, in the scope it is made
    /// in.
    fn create_captured(
        &mut self,
        parameter_names: &[String],
        use_items: &[UseItem],
    ) -> Result<Vec<CapturedValue>, ScriptError> {
        let mut value_items = Vec::with_capacity(use_items.len());
        for (use_index, use_item) in use_items.iter().enumerate() {
            let UseItem {
                variable_name,
                is_reference,
                line_number,
            } = use_item;
            let use_mistake = if variable_name == "this" {
                Some("Cannot use $this as lexical variable".to_string())
            } else if SUPERGLOBAL_NAMES.contains(&variable_name.as_bytes()) {
                Some("Cannot use auto-global as lexical variable".to_string())
            } else if parameter_names.contains(variable_name) {
                Some(format!(
                    "Cannot use lexical variable ${variable_name} as a parameter name"
                ))
            } else if use_items[..use_index]
                .iter()
                .any(|earlier_item| earlier_item.variable_name == *variable_name)
            {
                Some(format!("Cannot use variable ${variable_name} twice"))
            } else {
                None
            };
            if let Some(error_message) = use_mistake {
                return Err(self.create_error(
                    ErrorKind::DeclarationMistake,
                    error_message,
                    *line_number,
                ));
            }
            let variable_slot = self.program_reader.find_variable_slot(variable_name);
            value_items.push(CapturedValue::GivenValue(if *is_reference {
                self.program_reader.uses_references = true;
                ScriptExpression::ShareVariable { variable_slot }
            } else {
                ScriptExpression::VariableRead {
                    variable_slot,
                    line_number: *line_number,
                }
            }));
        }
        Ok(value_items)
    }

    /// `<left> |> <right>`: a call of the right side with the left one.
    fn create_pipe(
        &mut self,
        left_value: ScriptExpression,
        right_value: ScriptExpression,
        line_number: u32,
    ) -> Result<ScriptExpression, ScriptError> {
        let argument_list = ArgumentList {
            argument_items: vec![ScriptExpression::PipedValue],
            line_number,
            ..ArgumentList::default()
        };
        // `name(...)` there makes no closure: it is a call of `name`.
        let called_value = match right_value {
            ScriptExpression::FunctionValue { name_value, .. } => *name_value,
            other_value => other_value,
        };
        let piped_call = match &called_value {
            ScriptExpression::ConstantValue(ScriptConstant::TextBytes(name_bytes))
                if let Ok(function_name) = core::str::from_utf8(name_bytes)
                    && find_function_name(function_name).is_none()
                    && !WordKind::find_kind(function_name).is_own_call()
                    && !function_name
                        .bytes()
                        .any(|name_byte| matches!(name_byte, b'\\' | b':')) =>
            {
                self.create_function_call(function_name, argument_list)
            }
            _ => argument_list.create_found_call(called_value),
        };
        Ok(ScriptExpression::PipeValue {
            left_value: Box::new(left_value),
            piped_call: Box::new(piped_call),
        })
    }

    /// Two names PHP's compiler refuses to declare, wherever they are.
    fn check_declared_name(
        &self,
        function_name: &str,
        line_number: u32,
    ) -> Result<(), ScriptError> {
        let error_message = if function_name.eq_ignore_ascii_case("__autoload") {
            "__autoload() is no longer supported, use spl_autoload_register() instead"
        } else if function_name.eq_ignore_ascii_case("assert") {
            "Defining a custom assert() function is not allowed, as the function has special semantics"
        } else {
            return Ok(());
        };
        Err(self.create_error(
            ErrorKind::DeclarationMistake,
            error_message.to_string(),
            line_number,
        ))
    }

    /// The function `function_index` exists from the script's start: a
    /// name that does already, the script's or PHP's, stops it before
    /// anything runs.
    fn start_function(
        &mut self,
        function_name: &str,
        function_index: usize,
        line_number: u32,
    ) -> Result<(), ScriptError> {
        let name_index = self.program_reader.find_function_index(function_name);
        let earlier_function = self
            .program_reader
            .start_index_map
            .insert(name_index, function_index);
        // PHP's words: a function of the script was declared at its first
        // place; one of PHP's own, nowhere.
        let earlier_text = match earlier_function {
            Some(earlier_index) => format!(
                " (previously declared in {}:{})",
                self.canonical_path,
                self.program_reader.declared_line_items[earlier_index].unwrap_or_default()
            ),
            None if is_php_function(function_name) => String::new(),
            None => return Ok(()),
        };
        Err(self.create_error(
            ErrorKind::DeclarationMistake,
            format!("Cannot redeclare function {function_name}(){earlier_text}"),
            line_number,
        ))
    }

    /// `($first, int $second = 2, ...$rest)` after a function's name: the
    /// parameters' names, and what a call needs of each. `...$rest` is no
    /// parameter: it has a name and nothing else. `&` is not on the list.
    fn parse_parameter_list(&mut self) -> Result<ParameterList, ScriptError> {
        self.expect_mark(mark!("("))?;
        let mut parameter_list = ParameterList::default();
        let mut written_parameter_items: Vec<WrittenParameter> = Vec::new();
        loop {
            if self.is_mark_next(mark!(")")) {
                self.skip_token();
                if parameter_list.first_mistake.is_none() {
                    parameter_list.parameter_items = self.settle_parameters(
                        &parameter_list.parameter_names,
                        written_parameter_items,
                    );
                }
                return Ok(parameter_list);
            }
            let line_number = self.find_type_line();
            let written_type = self.parse_written_type("a parameter")?;
            let is_reference = self.is_mark_next(mark!("&"));
            if is_reference {
                self.skip_token();
            }
            let is_rest = self.peek_token().token_kind == TokenKind::UnknownOperator("...");
            if is_rest {
                self.skip_token();
            }
            let parameter_token = self.take_token();
            match &parameter_token.token_kind {
                TokenKind::VariableName(parameter_name) if is_globals_name(parameter_name) => {
                    return Err(self.create_error(
                        ErrorKind::DeclarationMistake,
                        "Cannot re-assign auto-global variable GLOBALS".to_string(),
                        line_number,
                    ));
                }
                TokenKind::VariableName(parameter_name) => {
                    let name_mistake = if parameter_name == "this" {
                        Some(String::from("Cannot use $this as parameter"))
                    } else if parameter_list
                        .parameter_names
                        .iter()
                        .any(|earlier_name| earlier_name == parameter_name)
                    {
                        Some(format!("Redefinition of parameter ${parameter_name}"))
                    } else {
                        None
                    };
                    self.keep_mistake(&mut parameter_list, name_mistake, line_number);
                    parameter_list
                        .parameter_names
                        .push(parameter_name.to_string());
                }
                other_kind => {
                    return Err(self.create_error(
                        ErrorKind::SyntaxMistake,
                        format!(
                            "unexpected {}, expecting a variable",
                            describe_token(other_kind)
                        ),
                        parameter_token.line_number,
                    ));
                }
            }
            if parameter_list.rest_line.is_some() {
                let name_mistake = Some("Only the last parameter can be variadic".to_string());
                self.keep_mistake(&mut parameter_list, name_mistake, line_number);
            } else if is_rest && self.is_mark_next(mark!("=")) {
                let value_mistake =
                    Some("Variadic parameter cannot have a default value".to_string());
                self.keep_mistake(&mut parameter_list, value_mistake, line_number);
            }
            let default_value = if self.is_mark_next(mark!("=")) {
                self.skip_token();
                match self.parse_default_value(line_number) {
                    Err(script_error)
                        if script_error.error_kind == ErrorKind::DeclarationMistake =>
                    {
                        parameter_list.first_mistake.get_or_insert(script_error);
                        None
                    }
                    default_result => Some(default_result?),
                }
            } else {
                None
            };
            if is_rest {
                self.check_rest_type(written_type, line_number)?;
                parameter_list.rest_line.get_or_insert(line_number);
                parameter_list.is_rest_reference = is_reference;
                self.skip_list_comma()?;
                continue;
            }
            let line_number = default_value
                .as_ref()
                .map_or(line_number, |written_default| written_default.line_number);
            let parameter_name = parameter_list
                .parameter_names
                .last()
                .map_or("", String::as_str);
            match WrittenParameter::create_parameter(
                (parameter_name, is_reference),
                written_type,
                default_value,
                line_number,
            ) {
                Ok(written_parameter) => written_parameter_items.push(written_parameter),
                Err(type_mistake) => {
                    self.keep_mistake(&mut parameter_list, Some(type_mistake), line_number);
                }
            }
            self.skip_list_comma()?;
        }
    }

    /// The comma after a parameter, or nothing before the list's end.
    fn skip_list_comma(&mut self) -> Result<(), ScriptError> {
        if self.is_mark_next(mark!(",")) {
            self.skip_token();
        } else if !self.is_mark_next(mark!(")")) {
            return Err(self.create_unexpected_error(self.peek_token(), "\",\" or \")\""));
        }
        Ok(())
    }

    /// The type of `...$rest`: only one that takes every value is on the
    /// list.
    fn check_rest_type(
        &self,
        written_type: Option<WrittenType>,
        line_number: u32,
    ) -> Result<(), ScriptError> {
        let takes_every = written_type.is_none_or(|written_type| {
            written_type
                .settle_type(false)
                .is_ok_and(|type_set| type_set.has_types(TypeSet::MIXED_TYPE))
        });
        if takes_every {
            return Ok(());
        }
        Err(self.create_error(
            ErrorKind::NotSupported,
            "a type of a parameter with \"...\"".to_string(),
            line_number,
        ))
    }

    /// Keeps the first mistake of a parameter list: the function's own
    /// type, after the list, is looked at first.
    fn keep_mistake(
        &self,
        parameter_list: &mut ParameterList,
        mistake_text: Option<String>,
        line_number: u32,
    ) {
        if parameter_list.first_mistake.is_none()
            && let Some(mistake_text) = mistake_text
        {
            parameter_list.first_mistake =
                Some(self.create_error(ErrorKind::DeclarationMistake, mistake_text, line_number));
        }
    }

    /// The error for a type that is not on the list.
    fn refuse_type<Value>(
        &self,
        (typed_thing, line_number): (&str, u32),
        type_text: &str,
    ) -> Result<Value, ScriptError> {
        Err(self.create_error(
            ErrorKind::NotSupported,
            format!("the type {type_text} of {typed_thing}"),
            line_number,
        ))
    }

    /// The error for a class's name, whose first part (none when it starts
    /// with a backslash) was taken.
    fn refuse_class<Value>(
        &mut self,
        type_place: (&str, u32),
        first_part: &str,
    ) -> Result<Value, ScriptError> {
        let mut class_name = String::from(first_part);
        while self.is_name_longer() {
            self.skip_token();
            class_name.push('\\');
            if let TokenKind::NameWord(name_part) = &self.peek_token().token_kind {
                class_name.push_str(name_part);
                self.skip_token();
            }
        }
        self.refuse_type(type_place, &format!("\"{class_name}\" (a class)"))
    }

    /// Whether a backslash and another part of a name follow.
    fn is_name_longer(&self) -> bool {
        matches!(
            self.peek_token().token_kind,
            TokenKind::UnknownOperator("\\")
        )
    }

    /// The line PHP names for a parameter: its type's (after `?`), or its
    /// own.
    fn find_type_line(&self) -> u32 {
        if self.is_mark_next(mark!("?")) {
            self.peek_next_token().line_number
        } else {
            self.peek_token().line_number
        }
    }

    /// `: <type>` after a function's parameters.
    fn parse_returned_type(&mut self, declared_line: u32) -> Result<Option<TypeSet>, ScriptError> {
        if !self.is_mark_next(mark!(":")) {
            return Ok(None);
        }
        self.skip_token();
        let Some(written_type) = self.parse_written_type("a function's result")? else {
            return Err(self.create_unexpected_error(self.peek_token(), "a type"));
        };
        written_type
            .settle_type(false)
            .map(Some)
            .map_err(|type_mistake| {
                self.create_error(ErrorKind::DeclarationMistake, type_mistake, declared_line)
            })
    }

    /// A type, when one comes next: `int`, `?int`, `int|string|null`.
    /// `typed_thing` is what has it, for the message about a type that is
    /// not on the list.
    fn parse_written_type(
        &mut self,
        typed_thing: &str,
    ) -> Result<Option<WrittenType>, ScriptError> {
        let mut written_type = WrittenType {
            is_nullable: self.is_mark_next(mark!("?")),
            ..WrittenType::default()
        };
        if written_type.is_nullable {
            self.skip_token();
        } else if !matches!(
            self.peek_token().token_kind,
            TokenKind::NameWord(_)
                | TokenKind::UnknownOperator("\\")
                | TokenKind::PunctuationMark(mark!("("))
        ) {
            return Ok(None);
        }
        loop {
            let type_token = self.take_token();
            let type_place = (typed_thing, type_token.line_number);
            match &type_token.token_kind {
                TokenKind::NameWord(type_name) => match TypeSet::find_named_type(type_name) {
                    Some(type_set) if !self.is_name_longer() => written_type.add_type(type_set),
                    _ => return self.refuse_class(type_place, type_name),
                },
                TokenKind::UnknownOperator("\\") => {
                    let TokenKind::NameWord(type_name) = &self.peek_token().token_kind else {
                        return Err(self.create_unexpected_error(self.peek_token(), "a type"));
                    };
                    if TypeSet::find_named_type(type_name).is_none()
                        || matches!(
                            self.peek_next_token().token_kind,
                            TokenKind::UnknownOperator("\\")
                        )
                        || [word!("array"), word!("callable")]
                            .contains(&self.peek_token().word_kind)
                    {
                        let first_part = format!("\\{type_name}");
                        self.skip_token();
                        return self.refuse_class(type_place, &first_part);
                    }
                    written_type.keep_mistake(format!(
                        "Type declaration '{}' must be unqualified",
                        type_name.to_ascii_lowercase()
                    ));
                    self.skip_token();
                }
                TokenKind::PunctuationMark(mark!("(")) => {
                    return self.refuse_type(type_place, "\"(...)\" (classes joined with \"&\")");
                }
                _ => return Err(self.create_unexpected_error(type_token, "a type")),
            }
            // `int &$name` is a parameter by reference.
            if self.is_mark_next(mark!("&"))
                && !matches!(
                    self.peek_next_token().token_kind,
                    TokenKind::VariableName(_) | TokenKind::UnknownOperator("...")
                )
            {
                return self.refuse_type(type_place, "with \"&\" (classes)");
            }
            if written_type.is_nullable || !self.is_mark_next(mark!("|")) {
                return Ok(Some(written_type));
            }
            self.skip_token();
        }
    }

    /// After `$name =` in a parameter list: a constant expression, worked
    /// out when a call gives the parameter no value.
    fn parse_default_value(&mut self, parameter_line: u32) -> Result<WrittenDefault, ScriptError> {
        let start_offset = self.token_offset;
        let mut default_value = self.parse_expression()?;
        // PHP names the line of the last constant it reads.
        let value_tokens = &self.token_items[start_offset..self.token_offset];
        let last_constant = value_tokens.iter().rev().find(|source_token| {
            matches!(source_token.token_kind, TokenKind::NameWord(_))
                && find_constant_word(source_token.word_kind).is_none()
                && !source_token.word_kind.is_magic()
        });
        let reads_constant = last_constant.is_some();
        let value_line = last_constant
            .or(value_tokens.first())
            .map_or(parameter_line, |source_token| source_token.line_number);
        if let Err(refusal_text) = default_value.settle_constant_form(value_line) {
            return Err(self.create_error(
                ErrorKind::DeclarationMistake,
                refusal_text.to_string(),
                parameter_line,
            ));
        }
        Ok(WrittenDefault {
            default_value,
            reads_constant,
            line_number: if reads_constant {
                value_line
            } else {
                parameter_line
            },
        })
    }

    /// What a call needs of each parameter, once all are read. One with a
    /// default value before one with none gets a value from each call all
    /// the same: PHP drops its default value, and says so when it reads the
    /// declaration, unless `null` was there to say that its type takes it.
    fn settle_parameters(
        &mut self,
        parameter_names: &[String],
        written_parameter_items: Vec<WrittenParameter>,
    ) -> Vec<FunctionParameter> {
        let last_required = written_parameter_items
            .iter()
            .rposition(|written_parameter| {
                written_parameter.function_parameter.default_value.is_none()
            })
            .unwrap_or(0);
        let function_name = self.running_function.clone().unwrap_or_default();
        let mut parameter_items = Vec::with_capacity(written_parameter_items.len());
        for (parameter_index, written_parameter) in written_parameter_items.into_iter().enumerate()
        {
            let WrittenParameter {
                mut function_parameter,
                takes_null_silently,
            } = written_parameter;
            let parameter_name = &parameter_names[parameter_index];
            let mut give_notice = |error_message| {
                self.notice_items.push(SourceNotice {
                    error_level: E_DEPRECATED,
                    error_message,
                    line_number: function_parameter.line_number,
                });
            };
            if takes_null_silently {
                give_notice(format!(
                    "{function_name}(): Implicitly marking parameter ${parameter_name} as nullable is deprecated, the explicit nullable type must be used instead"
                ));
            }
            if parameter_index < last_required
                && function_parameter.default_value.take().is_some()
                && !takes_null_silently
            {
                give_notice(format!(
                    "{function_name}(): Optional parameter ${parameter_name} declared before required parameter ${} is implicitly treated as a required parameter",
                    parameter_names[last_required],
                ));
            }
            parameter_items.push(function_parameter);
        }
        parameter_items
    }

    /// Whether the next argument is a new element of an array, `$list[]` or
    /// `$list['key'][]`, and nothing else.
    fn is_new_element_next(&self) -> bool {
        if !matches!(self.peek_token().token_kind, TokenKind::VariableName(_))
            || !self.peek_next_token().is_mark(mark!("["))
        {
            return false;
        }
        let mut open_count = 0;
        let mut has_new_element = false;
        let mut is_after_open = false;
        for source_token in &self.token_items[self.token_offset + 1..] {
            if source_token.is_mark(mark!("[")) {
                open_count += 1;
            } else if open_count == 0 {
                return has_new_element
                    && (source_token.is_mark(mark!(",")) || source_token.is_mark(mark!(")")));
            } else if source_token.is_mark(mark!("]")) {
                has_new_element |= is_after_open && open_count == 1;
                open_count -= 1;
            }
            is_after_open = source_token.is_mark(mark!("["));
        }
        false
    }

    /// What [`Self::is_new_element_next`] saw: only a parameter by reference
    /// can have it.
    fn parse_new_element(&mut self) -> Result<ScriptExpression, ScriptError> {
        let element_target = self.parse_walk_target()?;
        self.program_reader.gives_new_elements = true;
        Ok(ScriptExpression::ShareElement {
            element_target: self.note_shared_target(element_target),
            is_argument: true,
        })
    }

    /// A call's values, `(value, name: value)`.
    fn parse_argument_list(&mut self) -> Result<ArgumentList, ScriptError> {
        let call_line = self.token_items[self.token_offset.saturating_sub(1)].line_number;
        self.expect_mark(mark!("("))?;
        let mut argument_list = ArgumentList {
            argument_items: Vec::new(),
            argument_lines: Box::default(),
            name_items: Vec::new(),
            line_number: call_line,
        };
        let mut argument_lines = Vec::new();
        let mut has_spread = false;
        loop {
            if self.is_mark_next(mark!(")")) {
                break;
            }
            let argument_token = self.peek_token();
            if argument_token.token_kind == TokenKind::UnknownOperator("...") {
                self.skip_token();
                if let Some(last_name) = argument_list.name_items.last() {
                    return Err(self.create_error(
                        ErrorKind::DeclarationMistake,
                        "Cannot use argument unpacking after named arguments".to_string(),
                        last_name.line_number,
                    ));
                }
                has_spread = true;
                argument_list
                    .argument_items
                    .push(ScriptExpression::SpreadValue {
                        spread_value: Box::new(self.parse_expression()?),
                        line_number: argument_token.line_number,
                    });
                if self.is_mark_next(mark!(",")) {
                    self.skip_token();
                } else if !self.is_mark_next(mark!(")")) {
                    return Err(self.create_unexpected_error(self.peek_token(), "\",\" or \")\""));
                }
                continue;
            }
            let argument_name = match &argument_token.token_kind {
                TokenKind::NameWord(argument_name)
                    if self.peek_next_token().is_mark(mark!(":")) =>
                {
                    Some(argument_name.to_string())
                }
                _ => None,
            };
            if let Some(argument_name) = argument_name {
                self.skip_token();
                self.skip_token();
                argument_list.name_items.push(ArgumentName {
                    argument_name,
                    line_number: self.peek_token().line_number,
                });
            } else if let Some(last_name) = argument_list.name_items.last() {
                return Err(self.create_error(
                    ErrorKind::DeclarationMistake,
                    "Cannot use positional argument after named argument".to_string(),
                    last_name.line_number,
                ));
            }
            if has_spread {
                let (error_kind, error_message) = if argument_list.name_items.is_empty() {
                    (
                        ErrorKind::DeclarationMistake,
                        "Cannot use positional argument after argument unpacking",
                    )
                } else {
                    (
                        ErrorKind::NotSupported,
                        "an argument given by its name after \"...\"",
                    )
                };
                return Err(self.create_error(
                    error_kind,
                    error_message.to_string(),
                    argument_token.line_number,
                ));
            }
            let argument_value = match self.is_new_element_next() {
                true => self.parse_new_element()?,
                false => self.parse_expression()?,
            };
            argument_list.argument_items.push(argument_value);
            let last_line = self.find_value_line();
            if last_line != call_line || !argument_lines.is_empty() {
                argument_lines.resize(argument_list.argument_items.len() - 1, call_line);
                argument_lines.push(last_line);
            }
            if self.is_mark_next(mark!(",")) {
                self.skip_token();
            } else if !self.is_mark_next(mark!(")")) {
                return Err(self.create_unexpected_error(self.peek_token(), "\",\" or \")\""));
            }
        }
        self.skip_token();
        argument_list.argument_lines = argument_lines.into_boxed_slice();
        Ok(argument_list)
    }

    /// The line of the last value or name read: where PHP is once it has
    /// compiled an expression.
    fn find_value_line(&self) -> u32 {
        self.token_items[..self.token_offset]
            .iter()
            .rev()
            .find(|source_token| {
                ![mark!("("), mark!(")"), mark!("["), mark!("]"), mark!(",")]
                    .into_iter()
                    .any(|mark_kind| source_token.is_mark(mark_kind))
            })
            .map_or(0, |source_token| source_token.line_number)
    }

    /// The first value of `array_push` and the others that change an array:
    /// an element is given as its reference. A variable is changed itself.
    fn share_changed_value(&mut self, argument_list: &mut ArgumentList) -> Result<(), ScriptError> {
        if let [ScriptExpression::SpreadValue { .. }, ..] = argument_list.argument_items[..] {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                String::from("`...` before the array a function changes"),
                argument_list.line_number,
            ));
        }
        let first_named = argument_list.argument_items.len() - argument_list.name_items.len();
        let changed_index = match first_named {
            0 => argument_list
                .name_items
                .iter()
                .position(|argument_name| argument_name.argument_name == "array"),
            _ => Some(0),
        };
        let Some(changed_value) =
            changed_index.map(|changed_index| &mut argument_list.argument_items[changed_index])
        else {
            return Ok(());
        };
        if !matches!(
            find_changed_target(changed_value),
            Some(AssignTarget::TextOffset { .. })
        ) {
            return Ok(());
        }
        let shared_value = core::mem::replace(
            changed_value,
            ScriptExpression::ConstantValue(ScriptConstant::NullValue),
        );
        *changed_value = self.share_expression(shared_value)?;
        Ok(())
    }

    /// After the name of one of nphp's own functions about functions and
    /// constants: `call_user_func`, `function_exists`, `is_callable`,
    /// `func_num_args`, `func_get_arg`, `define`, `defined` or `constant`
    /// (in lower case).
    fn parse_own_call(&mut self, lower_name: &str) -> Result<ScriptExpression, ScriptError> {
        let mut argument_list = self.parse_argument_list()?;
        let has_names = !argument_list.name_items.is_empty();
        argument_list.drop_own_names(lower_name);
        #[cfg(not(nphp_runtime))]
        {
            self.program_reader.may_leave_results |=
                crate::looked_results::is_looked_function(lower_name);
        }
        let changes_array = is_changing_name(lower_name);
        // Moving an array's own pointer changes the array.
        if changes_array || matches!(lower_name, "next" | "prev" | "reset" | "end") {
            self.program_reader.find_unset_scope().changes_in_place = true;
        }
        if changes_array {
            self.share_changed_value(&mut argument_list)?;
        }
        if !argument_list.name_items.is_empty() {
            // `func_num_args` and `func_get_arg` can't be called by name;
            // `settype` with its values in another order isn't built yet.
            if matches!(lower_name, "func_num_args" | "func_get_arg" | "settype") {
                return Err(self.create_error(
                    ErrorKind::NotSupported,
                    format!("a wrong argument name of {lower_name}()"),
                    argument_list.line_number,
                ));
            }
            // A function the script names there may be copied into the call.
            if lower_name == "call_user_func"
                && let [ScriptExpression::ConstantValue(_), ..] = argument_list.argument_items[..]
                && let Some(first_name) = argument_list.name_items.first()
            {
                self.program_reader
                    .found_argument_names
                    .add_name(&first_name.argument_name);
            }
            if lower_name == "sscanf" && argument_list.argument_items.len() > 2 {
                return Err(self.create_error(
                    ErrorKind::NotSupported,
                    "argument names in a call of sscanf() with variables".to_string(),
                    argument_list.line_number,
                ));
            }
            let has_result_name = |parameter_name: &str| {
                argument_list
                    .name_items
                    .iter()
                    .any(|name_item| name_item.argument_name == parameter_name)
            };
            let has_result = match lower_name {
                "str_replace" | "str_ireplace" => {
                    argument_list.argument_items.len() > 3 || has_result_name("count")
                }
                "similar_text" => {
                    argument_list.argument_items.len() > 2 || has_result_name("percent")
                }
                _ => false,
            };
            if has_result {
                return Err(self.create_error(
                    ErrorKind::NotSupported,
                    format!("argument names in a call of {lower_name}() with a variable"),
                    argument_list.line_number,
                ));
            }
            // They work on the variables here, whatever their names are.
            if matches!(lower_name, "compact" | "extract" | "get_defined_vars") {
                self.program_reader.mark_any_variable();
            }
            return Ok(argument_list.create_own_call(lower_name));
        }
        let ArgumentList {
            mut argument_items,
            argument_lines,
            line_number,
            ..
        } = argument_list;
        if let Some(ScriptExpression::SpreadValue {
            line_number: spread_line,
            ..
        }) = argument_items.last()
            && matches!(
                lower_name,
                "func_num_args"
                    | "func_get_arg"
                    | "func_get_args"
                    | "compact"
                    | "extract"
                    | "get_defined_vars"
            )
        {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                format!("\"...\" in a call of {lower_name}()"),
                *spread_line,
            ));
        }
        // How many values the call has isn't known before it runs.
        let argument_count = match argument_items.last() {
            Some(ScriptExpression::SpreadValue { .. }) => usize::MAX,
            _ => argument_items.len(),
        };
        if lower_name == "settype" && argument_count == usize::MAX {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                "\"...\" in a call of settype()".to_string(),
                line_number,
            ));
        }
        // With a wrong number of values, the call is made by name, and
        // stops with PHP's message when it runs.
        let call_by_name = |argument_items: Vec<ScriptExpression>| ScriptExpression::CallByName {
            name_value: Box::new(ScriptExpression::ConstantValue(ScriptConstant::TextBytes(
                lower_name.as_bytes().to_vec(),
            ))),
            argument_items,
            argument_lines: Box::default(),
            find_kind: FindKind::VariableCall,
            is_named: true,
            line_number,
        };
        match (lower_name, argument_count) {
            ("call_user_func", 0) => Ok(call_by_name(argument_items)),
            // With `...$values`, PHP calls it as any function: it makes
            // the call itself.
            ("call_user_func", usize::MAX) => Ok(call_by_name(argument_items)),
            // With names, PHP calls it as any function: it makes the call
            // itself.
            ("call_user_func_array", 2) if !has_names => {
                let name_value = argument_items.remove(0);
                Ok(ScriptExpression::CallByName {
                    name_value: Box::new(name_value),
                    argument_items,
                    argument_lines: Box::default(),
                    find_kind: FindKind::ArrayCall,
                    is_named: false,
                    line_number,
                })
            }
            ("call_user_func_array", _) => Ok(call_by_name(argument_items)),
            ("compact" | "extract" | "get_defined_vars", _) => {
                match self.create_scope_use(lower_name, argument_items, line_number) {
                    Ok(scope_expression) => Ok(scope_expression),
                    Err(argument_items) => Ok(call_by_name(argument_items)),
                }
            }
            ("call_user_func", _) => {
                let name_value = argument_items.remove(0);
                if let ScriptExpression::ConstantValue(ScriptConstant::TextBytes(name_bytes)) =
                    &name_value
                    && find_named_own(name_bytes) == Some(SET_TYPE_FUNCTION)
                {
                    return Err(self.create_error(
                        ErrorKind::NotSupported,
                        "settype() called by call_user_func()".to_string(),
                        line_number,
                    ));
                }
                // PHP lets it call these too, on the variables here.
                if let ScriptExpression::ConstantValue(ScriptConstant::TextBytes(name_bytes)) =
                    &name_value
                    && argument_count != usize::MAX
                    && let Some(own_name) = ["compact", "extract", "get_defined_vars"]
                        .into_iter()
                        .find(|own_name| name_bytes.eq_ignore_ascii_case(own_name.as_bytes()))
                {
                    match self.create_scope_use(own_name, argument_items, line_number) {
                        Ok(scope_expression) => return Ok(scope_expression),
                        Err(given_items) => argument_items = given_items,
                    }
                }
                Ok(ScriptExpression::CallByName {
                    name_value: Box::new(name_value),
                    argument_items,
                    // The first is the function's name.
                    argument_lines: argument_lines.get(1..).unwrap_or_default().into(),
                    find_kind: FindKind::UserCall,
                    is_named: false,
                    line_number,
                })
            }
            ("function_exists" | "is_callable", 1) => Ok(ScriptExpression::CheckFunction {
                checked_value: Box::new(argument_items.remove(0)),
                find_kind: if lower_name == "function_exists" {
                    FindKind::ExistsCheck
                } else {
                    FindKind::CallableCheck
                },
                line_number,
            }),
            ("function_exists" | "is_callable", _) => Ok(call_by_name(argument_items)),
            // PHP makes a string of a number written there as it compiles,
            // whatever `strict_types` says.
            ("defined", 1)
                if let ScriptExpression::ConstantValue(
                    number_constant @ (ScriptConstant::IntegerNumber(_)
                    | ScriptConstant::FloatNumber(_)),
                ) = &argument_items[0]
                    // `NAN` and `INF` are names.
                    && !matches!(number_constant, ScriptConstant::FloatNumber(float_value) if !float_value.is_finite()) =>
            {
                let name_bytes = format_value(
                    view_constant(number_constant),
                    &mut ValueBuffer::default(),
                    &NoticeList::default(),
                )
                .to_vec();
                Ok(call_by_name(vec![ScriptExpression::ConstantValue(
                    ScriptConstant::TextBytes(name_bytes),
                )]))
            }
            // Made by name, by the function's number, which a constant
            // name gives without looking it up.
            (
                "define"
                | "defined"
                | "constant"
                | "error_reporting"
                | "trigger_error"
                | "user_error"
                | "error_log"
                | "set_error_handler"
                | "restore_error_handler"
                | "get_error_handler"
                | "register_shutdown_function"
                | "ini_get"
                | "ini_set"
                | "ini_alter"
                | "ini_restore"
                | "get_cfg_var"
                | "php_ini_loaded_file"
                | "php_ini_scanned_files"
                | "ini_parse_quantity"
                | "memory_get_usage"
                | "memory_get_peak_usage"
                | "memory_reset_peak_usage"
                | "set_time_limit"
                | "count"
                | "sizeof"
                | "current"
                | "pos"
                | "key"
                | "next"
                | "prev"
                | "reset"
                | "end"
                | "get_included_files"
                | "get_required_files"
                | "get_defined_functions"
                | "get_defined_constants",
                _,
            ) => Ok(call_by_name(argument_items)),
            ("func_num_args", 0) => {
                self.mark_argument_list();
                Ok(ScriptExpression::CountArguments { line_number })
            }
            ("func_get_args", 0) => {
                self.mark_argument_list();
                Ok(ScriptExpression::ListArguments { line_number })
            }
            ("func_get_arg", 1) => {
                self.mark_argument_list();
                Ok(ScriptExpression::ReadArgument {
                    position_value: Box::new(argument_items.remove(0)),
                    line_number,
                })
            }
            // A wrong number of values: PHP's error, when the call runs.
            ("func_num_args" | "func_get_args" | "func_get_arg", _) => {
                Ok(call_by_name(argument_items))
            }
            ("sscanf", 3..usize::MAX) => self.create_text_scan(argument_items, line_number),
            ("sscanf", usize::MAX) => Err(self.create_error(
                ErrorKind::NotSupported,
                "\"...\" in a call of sscanf()".to_string(),
                line_number,
            )),
            (_, argument_count)
                if let Some(pair_number) = find_own_number(lower_name)
                    .and_then(|own_number| find_pair_number(own_number, argument_count)) =>
            {
                self.create_pair_call(pair_number, argument_items, line_number)
            }
            ("settype", 2) => {
                let type_value = argument_items.pop().expect("two values");
                let changed_value = argument_items.pop().expect("two values");
                self.create_type_change(changed_value, type_value, line_number)
            }
            (_, 1)
                if let Some(cast_kind) = find_own_number(lower_name).and_then(find_type_cast) =>
            {
                Ok(ScriptExpression::CastValue {
                    cast_kind,
                    inner_value: Box::new(argument_items.remove(0)),
                    line_number,
                })
            }
            _ if crate::value_rules::is_checked_name(lower_name) => {
                Ok(call_by_name(argument_items))
            }
            (_, argument_count) => Err(self.create_error(
                ErrorKind::NotSupported,
                format!("{lower_name}() with {argument_count} values"),
                line_number,
            )),
        }
    }

    /// `sscanf(<string>, <format>, $first, $second)`: the function is also
    /// given what the variables have, and gives an array of how many it
    /// read and what each variable has then, which is taken apart. When
    /// the string and the format are at hand, it is asked first without
    /// what the variables have, and gives `null` unless it read them all.
    fn create_text_scan(
        &mut self,
        mut argument_items: Vec<ScriptExpression>,
        line_number: u32,
    ) -> Result<ScriptExpression, ScriptError> {
        let given_items = argument_items.split_off(2);
        let Some(assign_targets) = find_scan_targets(&given_items) else {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                "sscanf() with these variables".to_string(),
                line_number,
            ));
        };
        let create_plain = |element_value| ArrayElement {
            key_value: None,
            element_value,
            is_spread: false,
            line_number,
        };
        let create_call = |argument_items| {
            create_numbered_call(SCAN_VARIABLES_FUNCTION, argument_items, line_number)
        };
        let create_quiet = create_quiet_read;
        let first_call = argument_items
            .iter()
            .all(|argument_value| {
                matches!(
                    argument_value,
                    ScriptExpression::ConstantValue(_) | ScriptExpression::VariableRead { .. }
                )
            })
            .then(|| {
                let mut first_items: Vec<ScriptExpression> = argument_items
                    .iter()
                    .map(|argument_value| match argument_value {
                        ScriptExpression::ConstantValue(_) => argument_value.clone(),
                        _ => create_quiet(argument_value.clone()),
                    })
                    .collect();
                first_items.push(ScriptExpression::ConstantValue(
                    ScriptConstant::IntegerNumber(given_items.len() as i64),
                ));
                create_call(first_items)
            });
        argument_items.push(ScriptExpression::ArrayLiteral {
            element_items: given_items
                .into_iter()
                // One with no value is `null`, of which PHP says nothing.
                .map(|given_value| create_plain(create_quiet(given_value)))
                .collect(),
            line_number,
        });
        let whole_call = create_call(argument_items);
        let scan_call = match first_call {
            Some(first_call) => ScriptExpression::FallbackValue {
                checked_value: Box::new(first_call),
                other_value: Box::new(whole_call),
            },
            None => whole_call,
        };
        Ok(take_results_apart(scan_call, assign_targets, line_number))
    }

    /// `str_replace(<search>, <replace>, <subject>, $count)`, and the
    /// others that give one variable something: the function gives an array
    /// of its result and of that, which is taken apart.
    fn create_pair_call(
        &mut self,
        pair_number: i64,
        mut argument_items: Vec<ScriptExpression>,
        line_number: u32,
    ) -> Result<ScriptExpression, ScriptError> {
        let last_index = argument_items.len() - 1;
        let Some(assign_targets) = find_scan_targets(&argument_items[last_index..]) else {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                format!(
                    "{}() with this variable",
                    find_own_name(pair_number).unwrap_or_default()
                ),
                line_number,
            ));
        };
        // One with no value is `null`, of which PHP says nothing.
        let given_value = argument_items.remove(last_index);
        argument_items.push(create_quiet_read(given_value));
        Ok(take_results_apart(
            create_numbered_call(pair_number, argument_items, line_number),
            assign_targets,
            line_number,
        ))
    }

    /// `settype($name, <type>)`: the variable gets what the function gives
    /// for its value, and the call is `true`.
    fn create_type_change(
        &mut self,
        changed_value: ScriptExpression,
        type_value: ScriptExpression,
        line_number: u32,
    ) -> Result<ScriptExpression, ScriptError> {
        let create_call = |read_value: ScriptExpression| ScriptExpression::CallByName {
            name_value: Box::new(ScriptExpression::ConstantValue(ScriptConstant::TextBytes(
                b"settype".to_vec(),
            ))),
            argument_items: vec![read_value, type_value.clone()],
            argument_lines: Box::default(),
            find_kind: FindKind::VariableCall,
            is_named: true,
            line_number,
        };
        let changed_target = match &changed_value {
            ScriptExpression::ShareElement { element_target, .. } => Some(element_target.clone()),
            _ => find_changed_target(&changed_value),
        };
        let changed_expression = match changed_target {
            Some(AssignTarget::VariableSlot(variable_slot)) => {
                // One with no value is `null`, of which PHP says nothing.
                let read_value = ScriptExpression::FallbackValue {
                    checked_value: Box::new(changed_value.clone()),
                    other_value: Box::new(ScriptExpression::ConstantValue(
                        ScriptConstant::NullValue,
                    )),
                };
                let create_cast = |cast_kind| {
                    Box::new(ScriptExpression::CastValue {
                        cast_kind,
                        inner_value: Box::new(read_value.clone()),
                        line_number,
                    })
                };
                let written_type = match &type_value {
                    ScriptExpression::ConstantValue(ScriptConstant::TextBytes(type_name)) => {
                        find_written_type(type_name)
                    }
                    _ => None,
                };
                let assigned_value = match written_type {
                    // `NAN` made one of these warns, as no cast does here.
                    None | Some(None | Some(CastKind::ArrayItems)) => {
                        Box::new(create_call(read_value))
                    }
                    // An object that is no string stops with an error, whose
                    // stack trace shows the call.
                    Some(Some(CastKind::TextBytes)) => Box::new(ScriptExpression::ChooseValue {
                        condition_value: Box::new(ScriptExpression::CastValue {
                            cast_kind: CastKind::ObjectTest,
                            inner_value: Box::new(read_value.clone()),
                            line_number,
                        }),
                        chosen_value: Some(Box::new(create_call(read_value.clone()))),
                        other_value: create_cast(CastKind::TextBytes),
                        line_number,
                    }),
                    Some(Some(cast_kind)) => create_cast(cast_kind),
                };
                ScriptExpression::AssignVariable {
                    variable_slot,
                    assigned_value,
                    line_number,
                }
            }
            Some(element_target)
                if matches!(
                    &element_target,
                    AssignTarget::TextOffset { base_target, .. }
                        if matches!(**base_target, AssignTarget::VariableSlot(_))
                ) =>
            {
                create_call(ScriptExpression::ShareElement {
                    element_target,
                    is_argument: false,
                })
            }
            _ => {
                return Err(self.create_error(
                    ErrorKind::NotSupported,
                    "settype() of what is no variable and no element of one".to_string(),
                    line_number,
                ));
            }
        };
        Ok(ScriptExpression::CastValue {
            cast_kind: CastKind::AnyTest,
            inner_value: Box::new(changed_expression),
            line_number,
        })
    }

    /// A call of `compact`, `extract` or `get_defined_vars`; its values
    /// back when it has a wrong number of them.
    fn create_scope_use(
        &mut self,
        lower_name: &str,
        argument_items: Vec<ScriptExpression>,
        line_number: u32,
    ) -> Result<ScriptExpression, Vec<ScriptExpression>> {
        let (scope_use, count_range) = match lower_name {
            "compact" => (ScopeUse::CollectNames, 1..=usize::MAX),
            "extract" => (ScopeUse::ExtractArray, 1..=3),
            _ => (ScopeUse::ListVariables, 0..=0),
        };
        if !count_range.contains(&argument_items.len()) {
            return Err(argument_items);
        }
        if scope_use == ScopeUse::CollectNames
            && let Some(written_names) = find_written_names(&argument_items)
        {
            return Ok(ScriptExpression::CompactNames {
                name_items: written_names
                    .into_iter()
                    .map(|variable_name| {
                        let variable_slot = self.program_reader.find_named_slot(&variable_name);
                        (variable_name, variable_slot)
                    })
                    .collect(),
                line_number,
            });
        }
        self.program_reader.mark_any_variable();
        Ok(ScriptExpression::UseScope {
            scope_use,
            argument_items,
            line_number,
        })
    }

    /// The scope asks for the values of its call.
    fn mark_argument_list(&mut self) {
        self.program_reader
            .scope_items
            .last_mut()
            .expect("the script's scope is always there")
            .keeps_argument_list = true;
    }

    /// After a function's name: `(value, value)`. The function may be
    /// declared later, or by no file at all.
    fn parse_function_call(
        &mut self,
        function_name: &str,
    ) -> Result<ScriptExpression, ScriptError> {
        let argument_list = self.parse_argument_list()?;
        Ok(self.create_function_call(function_name, argument_list))
    }

    /// A call of a function of the script's, with these values.
    fn create_function_call(
        &mut self,
        function_name: &str,
        argument_list: ArgumentList,
    ) -> ScriptExpression {
        let ArgumentList {
            argument_items,
            argument_lines,
            name_items,
            line_number,
        } = argument_list;
        let function_index = self.program_reader.find_function_index(function_name);
        let script_function = &mut self.program_reader.function_items[function_index];
        script_function.is_called = true;
        script_function.is_spread_called |= matches!(
            argument_items.last(),
            Some(ScriptExpression::SpreadValue { .. })
        );
        let written_name =
            (script_function.find_first_name() != function_name).then(|| function_name.into());
        let first_call = &mut self.program_reader.first_call_items[function_index];
        if first_call.is_none() {
            *first_call = Some(CallPlace {
                file_name: self.file_name.to_string(),
                line_number,
            });
        }
        add_argument_names(
            ScriptExpression::CallFunction {
                function_index,
                written_name,
                argument_items,
                argument_lines,
                line_number,
            },
            name_items,
        )
    }
}

/// What a function's code is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BodyForm {
    /// `function name() { ... }`
    StatementList,
    /// `function () use ($name) { ... }`
    ClosureStatements,
    /// `fn () => <value>`
    ArrowValue,
}

/// A variable of `use (...)`.
struct UseItem {
    variable_name: String,
    is_reference: bool,
    line_number: u32,
}

/// What a call gives: its values, `(value, name: value)`.
#[derive(Default)]
struct ArgumentList {
    argument_items: Vec<ScriptExpression>,
    /// The line each of them ends on, when one is not on the call's.
    argument_lines: Box<[u32]>,
    /// The names of the last of them, in order.
    name_items: Vec<ArgumentName>,
    /// The line of the call's start (the function's name, or the variable
    /// that names it), which PHP names for the call.
    line_number: u32,
}

impl ArgumentList {
    /// The first names, those that give a parameter of nphp's own function
    /// `lower_name` its value where a value with no name would: they change
    /// nothing, so they go. Not those of the functions that PHP runs with
    /// no call when their values have no names: with one, a stack trace
    /// shows the call.
    fn drop_own_names(&mut self, lower_name: &str) {
        if matches!(
            lower_name,
            "count" | "sizeof" | "defined" | "call_user_func" | "array_key_exists"
        ) {
            return;
        }
        let first_named = self.argument_items.len() - self.name_items.len();
        let own_parameters = find_own_parameters(lower_name);
        let settled_count = self
            .name_items
            .iter()
            .zip(own_parameters.get(first_named..).unwrap_or_default())
            .take_while(|(argument_name, own_parameter)| {
                argument_name.argument_name == own_parameter.parameter_name
                    && own_parameter.default_value != OwnDefault::RestValues
            })
            .count();
        self.name_items.drain(..settled_count);
    }

    /// A call of nphp's own function `lower_name`, which the script names,
    /// with these values.
    fn create_own_call(self, lower_name: &str) -> ScriptExpression {
        self.create_call(create_text_constant(lower_name), true)
    }

    /// A call of the function `name_value` names, with these values.
    fn create_found_call(self, name_value: ScriptExpression) -> ScriptExpression {
        self.create_call(name_value, false)
    }

    fn create_call(self, name_value: ScriptExpression, is_named: bool) -> ScriptExpression {
        add_argument_names(
            ScriptExpression::CallByName {
                name_value: Box::new(name_value),
                argument_items: self.argument_items,
                argument_lines: self.argument_lines,
                find_kind: FindKind::VariableCall,
                is_named,
                line_number: self.line_number,
            },
            self.name_items,
        )
    }
}

/// A call whose last values have these names (none, most often).
fn add_argument_names(
    call_expression: ScriptExpression,
    name_items: Vec<ArgumentName>,
) -> ScriptExpression {
    if name_items.is_empty() {
        return call_expression;
    }
    ScriptExpression::NamedCall(Box::new(NamedCall {
        call_expression,
        name_items,
    }))
}

/// The value of a constant of an extension, as if the script wrote it.
pub fn create_extension_constant(constant_value: ConstantValue) -> ScriptConstant {
    match constant_value {
        ConstantValue::NullValue => ScriptConstant::NullValue,
        ConstantValue::BooleanValue(boolean_value) => ScriptConstant::BooleanValue(boolean_value),
        ConstantValue::IntegerNumber(integer_value) => ScriptConstant::IntegerNumber(integer_value),
        ConstantValue::FloatNumber(float_value) => ScriptConstant::FloatNumber(float_value),
        ConstantValue::TextBytes(text_bytes) => ScriptConstant::TextBytes(text_bytes.to_vec()),
    }
}

/// What a call gives, which may be a reference.
fn create_shared_call(
    call_expression: ScriptExpression,
    shared_use: SharedUse,
    line_number: u32,
) -> ScriptExpression {
    ScriptExpression::SharedCall(Box::new(SharedCall {
        call_expression,
        shared_use,
        line_number,
    }))
}

/// Whether it calls a function of PHP's by its name.
fn is_own_call(call_value: &ScriptExpression) -> bool {
    match call_value {
        ScriptExpression::CallByName { name_value, .. } => {
            matches!(**name_value, ScriptExpression::ConstantValue(_))
        }
        ScriptExpression::NamedCall(named_call) => is_own_call(&named_call.call_expression),
        _ => false,
    }
}

/// A string written in the script.
fn create_text_constant(text_value: &str) -> ScriptExpression {
    ScriptExpression::ConstantValue(ScriptConstant::TextBytes(text_value.as_bytes().to_vec()))
}

/// How tightly operators bind: `+` and `-`, then `*`, `/` and `%`.
/// How tightly each operator binds, as in PHP 8: `||`, then `&&`, then
/// `==` and the like, then `<` and the like, then `.` (below `+` and `-`).
/// `or`, `xor` and `and`, below every other operator.
const WORD_OR_LEVEL: u8 = 1;
const WORD_XOR_LEVEL: u8 = 2;
const WORD_AND_LEVEL: u8 = 3;
const OR_LEVEL: u8 = 1;
const AND_LEVEL: u8 = 2;
const BIT_OR_LEVEL: u8 = 3;
const BIT_XOR_LEVEL: u8 = 4;
const BIT_AND_LEVEL: u8 = 5;
const EQUALITY_LEVEL: u8 = 6;
const ORDER_LEVEL: u8 = 7;
const PIPE_LEVEL: u8 = 8;
const JOIN_LEVEL: u8 = 9;
const SHIFT_LEVEL: u8 = 10;
const ADDITION_LEVEL: u8 = 11;
const MULTIPLICATION_LEVEL: u8 = 12;

/// An operator written as a word.
#[derive(Debug, Clone, Copy)]
enum WordOperator {
    /// `and` and `or`, which leave their right side alone when the left
    /// one decides.
    ShortLogic(LogicOperator),
    /// `xor`
    LogicXor,
}

/// `[<key>]` after a value; `[]` has no key.
struct OffsetKey {
    key_value: Option<ScriptExpression>,
    /// Where the key ends: the line PHP names.
    line_number: u32,
}

/// An operator that gives a variable a value.
#[derive(Debug, Clone, Copy)]
enum AssignKind {
    /// `=`
    SetAlways,
    /// `+=`, `.=` and the others that work on the variable's value.
    CombineWith(CombineOperator),
    /// `??=`
    FillEmpty,
}

/// An operator between two values.
#[derive(Debug, Clone, Copy)]
enum BinaryOperator {
    ArithmeticOperation(ArithmeticOperator),
    /// `.`
    JoinMark,
    /// `|>`
    PipeMark,
    ComparisonOperation(ComparisonOperator),
    LogicOperation(LogicOperator),
}

/// `true`, `false` or `null`, in any case, as PHP reads them.
fn find_constant_word(word_kind: WordKind) -> Option<ScriptConstant> {
    if word_kind == word!("true") {
        Some(ScriptConstant::BooleanValue(true))
    } else if word_kind == word!("false") {
        Some(ScriptConstant::BooleanValue(false))
    } else if word_kind == word!("null") {
        Some(ScriptConstant::NullValue)
    } else {
        None
    }
}

/// Which include a word is.
fn find_include_kind(word_kind: WordKind) -> Option<IncludeKind> {
    if word_kind == word!("include") {
        Some(IncludeKind::IncludeEach)
    } else if word_kind == word!("include_once") {
        Some(IncludeKind::IncludeOnce)
    } else if word_kind == word!("require") {
        Some(IncludeKind::RequireEach)
    } else if word_kind == word!("require_once") {
        Some(IncludeKind::RequireOnce)
    } else {
        None
    }
}

fn describe_token(token_kind: &TokenKind) -> String {
    match token_kind {
        TokenKind::InlineText(_) => "text outside the PHP tags".to_string(),
        TokenKind::CloseTag => "\"?>\"".to_string(),
        TokenKind::VariableName(variable_name) => format!("variable \"${variable_name}\""),
        TokenKind::IntegerLiteral(integer_value) => format!("number {integer_value}"),
        TokenKind::FloatLiteral(float_value) => format!("number {float_value}"),
        TokenKind::NameWord(name_word) => format!("\"{name_word}\""),
        TokenKind::QuotedString(_) | TokenKind::TemplateStart => "a string in quotes".to_string(),
        TokenKind::TemplateText(_) | TokenKind::TemplateOffset(_) => {
            "the text of a string".to_string()
        }
        TokenKind::TemplateCurly => "\"{$\"".to_string(),
        TokenKind::TemplateDollar(_) => "\"${\"".to_string(),
        TokenKind::TemplateEnd => "the end of a string".to_string(),
        TokenKind::PunctuationMark(mark_kind) => format!("\"{}\"", mark_kind.find_text()),
        TokenKind::UnknownOperator(operator_text) => format!("\"{operator_text}\""),
        TokenKind::CastMark(cast_name) => format!("\"({cast_name})\""),
        TokenKind::FileEnd => "end of file".to_string(),
    }
}

/// The names `compact` is given when they are all written in the script,
/// each a variable's that the scope can have in a slot.
fn find_written_names(argument_items: &[ScriptExpression]) -> Option<Vec<String>> {
    argument_items
        .iter()
        .map(|argument_value| match argument_value {
            ScriptExpression::ConstantValue(ScriptConstant::TextBytes(name_bytes))
                if name_bytes != b"this"
                    && !is_globals_name(core::str::from_utf8(name_bytes).ok()?)
                    && matches!(find_text_key(name_bytes), ArrayKey::TextKey(_)) =>
            {
                String::from_utf8(name_bytes.clone()).ok()
            }
            _ => None,
        })
        .collect()
}

/// Whether the variable is `$GLOBALS`, which is not one of its scope's.
#[inline(always)]
fn is_globals_name(variable_name: &str) -> bool {
    variable_name.len() == GLOBALS_NAME.len() && variable_name.as_bytes() == GLOBALS_NAME
}

/// A variable, with the keys after it, as what an operator changes; the
/// value back when it isn't one.
fn create_assign_target(
    primary_value: ScriptExpression,
    mut key_items: Vec<OffsetKey>,
) -> Result<(AssignTarget, u32), (ScriptExpression, Vec<OffsetKey>)> {
    let (base_target, base_line) = match primary_value {
        ScriptExpression::VariableRead {
            variable_slot,
            line_number,
        } => (AssignTarget::VariableSlot(variable_slot), line_number),
        ScriptExpression::VariableByName {
            name_value,
            line_number,
        } => (
            AssignTarget::NamedVariable {
                name_value,
                line_number,
            },
            line_number,
        ),
        other_value => return Err((other_value, key_items)),
    };
    let Some(last_key) = key_items.last_mut() else {
        return Ok((base_target, base_line));
    };
    let line_number = last_key.line_number;
    Ok((
        AssignTarget::TextOffset {
            base_target: Box::new(base_target),
            key_items: key_items
                .into_iter()
                .map(|offset_key| offset_key.key_value)
                .collect(),
            line_number,
        },
        line_number,
    ))
}

/// `<left> . <right>`; a text joined to `__FILE__` or `__DIR__` (in a
/// compiled program) is kept with the path, which is joined with it once,
/// when the program starts, rather than at each turn of a loop. Joining
/// two strings gives no warning, so nothing else changes.
fn join_place_text(
    left_value: ScriptExpression,
    right_value: ScriptExpression,
    line_number: u32,
) -> ScriptExpression {
    match (left_value, right_value) {
        (
            ScriptExpression::PlacePath {
                place_text,
                mut added_bytes,
            },
            ScriptExpression::ConstantValue(ScriptConstant::TextBytes(text_bytes)),
        ) => {
            added_bytes.extend_from_slice(&text_bytes);
            ScriptExpression::PlacePath {
                place_text,
                added_bytes,
            }
        }
        (left_value, right_value) => ScriptExpression::JoinValues {
            left_value: Box::new(left_value),
            right_value: Box::new(right_value),
            line_number,
        },
    }
}

/// The text of a path written with fixed parts only: texts, `__FILE__`,
/// `__DIR__`, and `.` between them (`__DIR__ . '/lib/part.php'`), so that
/// an `include` of it is read before the script runs and compiled in.
fn find_fixed_text(path_value: &ScriptExpression) -> Option<Vec<u8>> {
    match path_value {
        ScriptExpression::ConstantValue(ScriptConstant::TextBytes(text_bytes)) => {
            Some(text_bytes.clone())
        }
        ScriptExpression::PlacePath {
            place_text,
            added_bytes,
        } => Some([place_text.as_bytes(), added_bytes].concat()),
        ScriptExpression::JoinValues {
            left_value,
            right_value,
            ..
        } => {
            let mut joined_bytes = find_fixed_text(left_value)?;
            joined_bytes.extend_from_slice(&find_fixed_text(right_value)?);
            Some(joined_bytes)
        }
        _ => None,
    }
}

/// The path of the file `file_name` in the folder of `file_path`.
/// The path of a file an include names, from the path of the file that
/// includes: as it is when absolute, otherwise in that file's folder.
pub fn resolve_include_path(including_path: &str, include_name: &str) -> String {
    if include_name.starts_with('/') {
        include_name.to_string()
    } else {
        join_folder_path(including_path, include_name)
    }
}

/// The name messages give a file an include names, from the name of the
/// file that includes (`lib/tax.php` for `tax.php` included by
/// `lib/main.php`).
pub fn name_include_file(including_name: &str, include_name: &str) -> String {
    resolve_include_path(including_name, include_name)
}

/// A file's path with every link and `..` followed; its own path when it
/// can't be found.
pub fn find_canonical_path(file_path: &str) -> String {
    follow_path(file_path).unwrap_or_else(|| file_path.to_string())
}

/// A file's path with every link and `..` followed; `None` when it can't
/// be found.
#[cfg(not(nphp_runtime))]
pub fn follow_path(file_path: &str) -> Option<String> {
    // Three calls of Linux's; the standard library takes one for each
    // folder of the path, but needs no `/proc`.
    crate::source_files::follow_path(file_path).or_else(|| {
        std::fs::canonicalize(file_path)
            .ok()
            .map(|canonical_path| canonical_path.to_string_lossy().into_owned())
    })
}

#[cfg(nphp_runtime)]
pub fn follow_path(file_path: &str) -> Option<String> {
    crate::source_files::follow_path(file_path)
}

/// The folder of a file, as PHP's `__DIR__` gives it (`/` for a file at
/// the root, `.` for a name with no folder).
pub fn find_folder_path(file_path: &str) -> &str {
    match file_path.rfind('/') {
        Some(0) => "/",
        Some(slash_offset) => &file_path[..slash_offset],
        None => ".",
    }
}

pub fn join_folder_path(file_path: &str, file_name: &str) -> String {
    match file_path.rfind('/') {
        Some(slash_offset) => format!("{}/{file_name}", &file_path[..slash_offset]),
        None => file_name.to_string(),
    }
}

/// A file's bytes, refusing one over 64 MiB; the error is the reason, for
/// a message.
pub fn read_file_bytes(file_path: &str) -> Result<Vec<u8>, String> {
    crate::source_files::read_file_bytes(file_path)
}

/// The call of one of nphp's own functions that no name finds.
fn create_numbered_call(
    function_number: i64,
    argument_items: Vec<ScriptExpression>,
    line_number: u32,
) -> ScriptExpression {
    ScriptExpression::CallByName {
        name_value: Box::new(ScriptExpression::ConstantValue(
            ScriptConstant::IntegerNumber(function_number),
        )),
        argument_items,
        argument_lines: Box::default(),
        find_kind: FindKind::VariableCall,
        is_named: true,
        line_number,
    }
}

/// A variable's value, `null` when it has none.
fn create_quiet_read(read_value: ScriptExpression) -> ScriptExpression {
    ScriptExpression::FallbackValue {
        checked_value: Box::new(read_value),
        other_value: Box::new(ScriptExpression::ConstantValue(ScriptConstant::NullValue)),
    }
}

/// The first element of the array a call gives, once the others were given
/// to the variables.
fn take_results_apart(
    source_call: ScriptExpression,
    assign_targets: Vec<AssignTarget>,
    line_number: u32,
) -> ScriptExpression {
    let pattern_items = core::iter::once(None)
        .chain(assign_targets.into_iter().map(|assign_target| {
            Some(PatternElement {
                key_value: None,
                element_target: assign_target,
                line_number,
            })
        }))
        .collect();
    ScriptExpression::ReadOffset {
        container_value: Box::new(ScriptExpression::TakeApart {
            pattern_items,
            source_value: Box::new(source_call),
            line_number,
        }),
        key_value: Box::new(ScriptExpression::ConstantValue(
            ScriptConstant::IntegerNumber(0),
        )),
        line_number,
    }
}

#[cfg(test)]
mod script_reader_tests {
    use super::{is_php_constant, is_php_function, read_script_source};

    /// The lists of PHP's names are sorted, so each of their names is
    /// found by halving them, and only those.
    #[test]
    fn find_every_php_name() {
        for function_name in crate::name_lists::FUNCTION_NAMES.lines() {
            assert!(is_php_function(function_name), "{function_name}");
            assert!(
                is_php_function(&function_name.to_ascii_uppercase()),
                "{function_name}"
            );
        }
        for constant_name in crate::name_lists::CONSTANT_NAMES.lines() {
            assert!(is_php_constant(constant_name.as_bytes()), "{constant_name}");
        }
        assert!(!is_php_function("add_tax") && !is_php_constant(b"TAX_PERCENT"));
        assert!(!is_php_constant(b"php_eol"));
    }

    /// Scripts made of random pieces of PHP never panic the reader.
    #[test]
    fn never_panics_on_random_scripts() {
        let mut random_state: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut advance_random = move || {
            random_state ^= random_state << 13;
            random_state ^= random_state >> 7;
            random_state ^= random_state << 17;
            random_state
        };
        const PIECE_ITEMS: &[&str] = &[
            "$a",
            "$b",
            "1",
            "9223372036854775807",
            "=",
            "+",
            "<",
            "++",
            "(",
            ")",
            "{",
            "}",
            ";",
            ",",
            "for",
            "echo",
            "rand",
            "include",
            "'x.php'",
            "?>",
            "<?php ",
            "\n",
            "-",
            "if",
            "strlen",
            "function",
            "f",
            "$a,",
            "\"",
            "'",
        ];
        for _ in 0..20_000 {
            let piece_count = advance_random() % 30;
            let mut source_text = String::from("<?php ");
            for _ in 0..piece_count {
                source_text.push_str(PIECE_ITEMS[(advance_random() as usize) % PIECE_ITEMS.len()]);
                source_text.push(' ');
            }
            let _ = read_script_source(source_text.as_bytes(), "/nonexistent-nphp-folder/t.php");
        }
    }
}
