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
//! `-`, `+` and `~` before a value; `<` as a `for` loop's condition; `++`
//! and `--` before and after a variable;
//! `for (start; left < right; step) { ... }`; `rand(min, max)`; `echo`
//! with one value; and `include('name')` of a file in the same folder.
//!
//! Hostile input: a file over [`MAX_FILE_SIZE`] is refused, nesting
//! deeper than [`MAX_NESTING_DEPTH`] (parentheses, `+` chains, loops,
//! `=` chains) is refused, and so is a file that includes itself, directly
//! or not, so no script can overflow the stack or loop while it is read.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::php_messages::E_DEPRECATED;
use crate::script_error::{ErrorKind, ScriptError};
use crate::script_program::{
    AssignTarget, CombineOperator, ConditionBranch, FunctionBody, IncludeKind, LogicOperator,
    NameMap, ScriptConstant, ScriptExpression, ScriptFile, ScriptFunction, ScriptProgram,
    ScriptStatement, TemplatePart, UnsetScope,
};
use crate::source_lexer::{
    SourceNotice, SourceToken, SourceTokens, TemplateKey, TokenKind, read_source_tokens,
};
use crate::value_rules::{
    ArithmeticOperator, CastKind, ComparisonOperator, FindKind, StepDirection, ValueView,
    find_sorted_line,
};

/// The largest file nphp reads: 64 MiB.
pub const MAX_FILE_SIZE: u64 = 64 * 1024 * 1024;

/// How deep expressions, loops and includes may nest.
pub const MAX_NESTING_DEPTH: u32 = 1000;

/// How deep includes may nest (each is also a level of
/// [`MAX_NESTING_DEPTH`]).
pub const MAX_INCLUDE_DEPTH: usize = 64;

/// The names of PHP 8.5.13's built-in functions, in lower case, sorted:
/// what `php -n` lists with `get_defined_functions()`. A call to one of
/// them that nphp doesn't have is refused before the script runs, where a
/// call to a function no file declares stops the script when it is
/// reached, as in PHP; a script can't declare a function of the same name.
const PHP_FUNCTION_NAMES: &str = include_str!("php_function_names.txt");
/// The names of PHP 8.5.13's own constants (`PHP_EOL`, `E_ALL`), sorted:
/// what `php -n` lists with `get_defined_constants()`. They exist, so
/// `define` can't make them, and nphp doesn't have their values yet.
const PHP_CONSTANT_NAMES: &str = include_str!("php_constant_names.txt");
/// PHP's magic constants, which are not constants a script can read by
/// their names (in lower case).
const MAGIC_CONSTANT_NAMES: [&str; 9] = [
    "__line__",
    "__file__",
    "__dir__",
    "__function__",
    "__class__",
    "__trait__",
    "__method__",
    "__namespace__",
    "__property__",
];

/// PHP's keywords, which nphp names as keywords when it refuses them.
const PHP_KEYWORD_ITEMS: &[&str] = &[
    "abstract",
    "and",
    "array",
    "as",
    "break",
    "callable",
    "case",
    "catch",
    "class",
    "clone",
    "const",
    "continue",
    "declare",
    "default",
    "die",
    "do",
    "else",
    "elseif",
    "empty",
    "enddeclare",
    "endfor",
    "endforeach",
    "endif",
    "endswitch",
    "endwhile",
    "enum",
    "eval",
    "exit",
    "extends",
    "false",
    "final",
    "finally",
    "fn",
    "foreach",
    "function",
    "global",
    "goto",
    "if",
    "implements",
    "include_once",
    "instanceof",
    "insteadof",
    "interface",
    "isset",
    "list",
    "match",
    "namespace",
    "new",
    "null",
    "or",
    "parent",
    "print",
    "private",
    "protected",
    "public",
    "readonly",
    "require",
    "require_once",
    "return",
    "self",
    "static",
    "switch",
    "throw",
    "trait",
    "true",
    "try",
    "unset",
    "use",
    "var",
    "while",
    "xor",
    "yield",
];

/// Reads the script at `script_path` (named `file_name` in messages)
/// and every file it includes.
#[cfg(not(nphp_runtime))]
pub fn read_script_program(
    script_path: &std::path::Path,
    file_name: &str,
) -> Result<ScriptProgram, ScriptError> {
    let mut program_reader = ProgramReader::create_reader();
    let script_path = script_path.to_string_lossy();
    let source_bytes = read_file_bytes(&script_path).map_err(|error_text| {
        ScriptError::create_error(ErrorKind::FileProblem, error_text, file_name, 0)
    })?;
    program_reader.load_file(&script_path, file_name, &source_bytes)?;
    program_reader.finish_program()
}

/// Reads the script in `source_bytes` alone, for tests.
#[cfg(test)]
pub fn read_script_source(
    source_bytes: &[u8],
    file_name: &str,
) -> Result<ScriptProgram, ScriptError> {
    let mut program_reader = ProgramReader::create_reader();
    program_reader.load_file(file_name, file_name, source_bytes)?;
    program_reader.finish_program()
}

/// Reads the code `eval` runs (`code_bytes`, named `code_name` in
/// messages, as in `main.php(3) : eval()'d code`), which starts in PHP
/// mode. Its top level is the scope that runs `eval`, whose variables are
/// `variable_names`: they are its first ones, by slot, and it finds
/// variables by name. Its path, `code_path`, is its `__FILE__`, as in
/// `/site/main.php(3) : eval()'d code`: its folder is the file's, where an
/// `include` in it looks.
pub fn read_eval_code(
    code_bytes: &[u8],
    code_name: &str,
    code_path: &str,
    variable_names: &[String],
) -> Result<ScriptProgram, ScriptError> {
    let mut source_bytes = b"<?php ".to_vec();
    source_bytes.extend_from_slice(code_bytes);
    let mut program_reader = ProgramReader::create_reader();
    // Its path names no file, and the file's part is already its real
    // path: nothing to look for on the disk.
    program_reader.is_path_canonical = true;
    read_arriving_code(
        program_reader,
        &source_bytes,
        (code_name, code_path),
        variable_names,
    )
}

/// Reads a file an include with a worked-out path names (at
/// `file_path`, named `file_name` in messages), when the include runs:
/// as [`read_eval_code`], but the file starts outside the tags, as every
/// file does.
pub fn read_included_code(
    source_bytes: &[u8],
    file_name: &str,
    file_path: &str,
    variable_names: &[String],
) -> Result<ScriptProgram, ScriptError> {
    read_arriving_code(
        ProgramReader::create_reader(),
        source_bytes,
        (file_name, file_path),
        variable_names,
    )
}

/// Code that arrives while the script runs, whose top level is the scope
/// that runs it (with `variable_names`, found by name too).
fn read_arriving_code(
    mut program_reader: ProgramReader,
    source_bytes: &[u8],
    (code_name, code_path): (&str, &str),
    variable_names: &[String],
) -> Result<ScriptProgram, ScriptError> {
    program_reader.is_eval_code = true;
    for variable_name in variable_names {
        program_reader.find_variable_slot(variable_name);
    }
    program_reader.shared_variable_count = variable_names.len();
    program_reader.named_shared_items = vec![false; variable_names.len()];
    program_reader.scope_items[0].finds_variables_by_name = true;
    program_reader.load_file(code_path, code_name, source_bytes)?;
    program_reader.finish_program()
}

/// Whether PHP 8.5.13 has a built-in function of this name, in any case.
pub fn is_php_constant(constant_name: &[u8]) -> bool {
    find_sorted_line(PHP_CONSTANT_NAMES, constant_name)
}

pub fn is_php_function(function_name: &str) -> bool {
    find_sorted_line(
        PHP_FUNCTION_NAMES,
        function_name.to_ascii_lowercase().as_bytes(),
    )
}

/// The variables of one scope: the script's own, or a function's.
#[derive(Default)]
struct VariableScope {
    variable_names: Vec<String>,
    variable_slot_map: NameMap<String, usize>,
    /// The function whose scope it is; `None` for the script's.
    scope_function: Option<usize>,
    /// Whether the scope finds a variable by name (`$$name`).
    finds_variables_by_name: bool,
    /// Which of its variables can lose their values.
    unset_scope: UnsetScope,
    /// Whether the scope asks for the values of its call
    /// (`func_num_args`, `func_get_arg`).
    keeps_argument_list: bool,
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
    /// Where each declared function's declaration is: its file's path and
    /// its token, by the function's index. Several scopes that include a
    /// file read its declarations again, and find them here.
    /// Where each function is declared: its file, its place in the
    /// file, and its line.
    declaration_place_map: NameMap<usize, (String, usize, u32)>,
    /// The files being read, the script first: an include of one of them
    /// would never end.
    reading_path_items: Vec<String>,
    /// Whether a file has `eval` in it.
    uses_eval: bool,
    /// Whether the program is code that arrives while the script runs
    /// (from `eval`, or an include with a worked-out path).
    is_eval_code: bool,
    /// Whether the path of the first file is already its real path (code
    /// from `eval`), so that it needs no look on the disk.
    is_path_canonical: bool,
    /// For code that arrives while the script runs: how many of the top
    /// scope's variables are the scope's that runs it, and which of them
    /// the code names (by slot).
    shared_variable_count: usize,
    named_shared_items: Vec<bool>,
    /// Whether the code's top scope can reach any of its variables: by
    /// name, or by code that arrives while it runs.
    reaches_any_variable: bool,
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
    fn finish_program(mut self) -> Result<ScriptProgram, ScriptError> {
        for (script_function, first_call) in self.function_items.iter().zip(&self.first_call_items)
        {
            if script_function.function_body.is_none()
                && let Some(call_place) = first_call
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
        let script_scope = self.scope_items.swap_remove(0);
        Ok(ScriptProgram {
            file_items: self
                .file_items
                .into_iter()
                .map(|file_item| file_item.expect("every file is read before the program is"))
                .collect(),
            variable_names: script_scope.variable_names,
            function_items: self.function_items,
            finds_variables_by_name: script_scope.finds_variables_by_name,
            unset_scope: script_scope.unset_scope,
            uses_eval: self.uses_eval || self.is_eval_code,
            shared_slot_items: (self.is_eval_code && !self.reaches_any_variable).then(|| {
                (0..self.shared_variable_count as u32)
                    .filter(|&slot_index| self.named_shared_items[slot_index as usize])
                    .collect()
            }),
        })
    }

    /// The index of the function `function_name` (any case), named for
    /// the first time when it is new.
    fn find_function_index(&mut self, function_name: &str) -> usize {
        let lower_name = function_name.to_ascii_lowercase();
        if let Some(&function_index) = self.function_index_map.get(&lower_name) {
            return function_index;
        }
        let function_index = self.function_items.len();
        self.function_items.push(ScriptFunction {
            function_name: function_name.to_string(),
            function_body: None,
        });
        self.first_call_items.push(None);
        self.function_index_map.insert(lower_name, function_index);
        function_index
    }

    /// Reads one file and the files it includes; gives its index.
    fn load_file(
        &mut self,
        file_path: &str,
        file_name: &str,
        source_bytes: &[u8],
    ) -> Result<usize, ScriptError> {
        let SourceTokens {
            token_items,
            notice_items,
        } = read_source_tokens(source_bytes, file_name)?;
        let canonical_path = if self.is_path_canonical && self.file_items.is_empty() {
            file_path.to_string()
        } else {
            find_canonical_path(file_path)
        };
        let file_index = self.file_items.len();
        let frame_function = self.find_scope_function();
        self.file_items.push(None);
        self.file_index_map
            .insert((file_path.to_string(), frame_function), file_index);
        self.reading_path_items.push(file_path.to_string());
        let mut file_parser = FileParser {
            token_items,
            token_offset: 0,
            file_path,
            file_name,
            canonical_path: &canonical_path,
            file_index,
            nesting_depth: self.reading_path_items.len() as u32,
            block_depth: 0,
            is_in_function: false,
            declared_function_items: Vec::new(),
            notice_items,
            program_reader: self,
        };
        let statement_list = file_parser.parse_statement_list(false)?;
        let declared_function_items = file_parser.declared_function_items;
        let notice_items = file_parser.notice_items;
        self.reading_path_items.pop();
        self.file_items[file_index] = Some(ScriptFile {
            file_name: file_name.to_string(),
            file_path: file_path.to_string(),
            canonical_path,
            statement_list,
            frame_function,
            declared_function_items,
            notice_items,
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
        let variable_scope = self
            .scope_items
            .last_mut()
            .expect("the script's scope is always there");
        if let Some(&variable_slot) = variable_scope.variable_slot_map.get(variable_name) {
            if self.scope_items.len() == 1
                && let Some(named_shared) = self.named_shared_items.get_mut(variable_slot)
            {
                *named_shared = true;
            }
            return variable_slot;
        }
        let variable_slot = variable_scope.variable_names.len();
        variable_scope
            .variable_names
            .push(variable_name.to_string());
        variable_scope
            .variable_slot_map
            .insert(variable_name.to_string(), variable_slot);
        variable_slot
    }
}

struct FileParser<'reader> {
    token_items: Vec<SourceToken>,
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
    /// Whether the parser is in a function's body.
    is_in_function: bool,
    /// The functions the file declares, with their lines.
    declared_function_items: Vec<(usize, u32)>,
    /// What PHP warns about in how the file is written, so far.
    notice_items: Vec<SourceNotice>,
    program_reader: &'reader mut ProgramReader,
}

impl FileParser<'_> {
    fn peek_token(&self) -> &SourceToken {
        // The last token is always FileEnd, and nothing moves past it.
        &self.token_items[self.token_offset.min(self.token_items.len() - 1)]
    }

    fn peek_next_token(&self) -> &SourceToken {
        &self.token_items[(self.token_offset + 1).min(self.token_items.len() - 1)]
    }

    /// The line of the value just read, as PHP counts it: of its last
    /// token, not counting the `)` that close it.
    fn find_value_end_line(&self) -> u32 {
        self.token_items[..self.token_offset]
            .iter()
            .rev()
            .find(|source_token| source_token.token_kind != TokenKind::PunctuationMark(")"))
            .map_or(0, |source_token| source_token.line_number)
    }

    fn take_token(&mut self) -> SourceToken {
        let source_token = self.peek_token().clone();
        if self.token_offset < self.token_items.len() - 1 {
            self.token_offset += 1;
        }
        source_token
    }

    fn is_mark_next(&self, mark_text: &str) -> bool {
        matches!(self.peek_token().token_kind, TokenKind::PunctuationMark(next_mark) if next_mark == mark_text)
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
            TokenKind::PunctuationMark("[") if expected_text == "a value" => self.create_error(
                ErrorKind::NotSupported,
                "the operator \"[\"".to_string(),
                line_number,
            ),
            TokenKind::UnknownOperator(operator_text) => self.create_error(
                ErrorKind::NotSupported,
                format!("the operator \"{operator_text}\""),
                line_number,
            ),
            TokenKind::NameWord(name_word) => self.create_name_error(name_word, line_number),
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
        let lower_name = name_word.to_ascii_lowercase();
        if matches!(lower_name.as_str(), "and" | "or" | "xor") {
            return self.create_error(
                ErrorKind::SyntaxMistake,
                format!("unexpected \"{name_word}\", expecting a value"),
                line_number,
            );
        }
        let error_message = if PHP_KEYWORD_ITEMS.contains(&lower_name.as_str()) {
            format!("the keyword \"{name_word}\"")
        } else if self.peek_next_token().token_kind == TokenKind::PunctuationMark("(") {
            format!("the function \"{name_word}()\" here")
        } else {
            format!("the name \"{name_word}\"")
        };
        self.create_error(ErrorKind::NotSupported, error_message, line_number)
    }

    fn expect_mark(&mut self, mark_text: &str) -> Result<SourceToken, ScriptError> {
        if self.is_mark_next(mark_text) {
            Ok(self.take_token())
        } else {
            Err(self.create_unexpected_error(self.peek_token(), &format!("\"{mark_text}\"")))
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

    /// Statements up to the end of the file, or up to a `}` when
    /// `is_in_block`.
    fn parse_statement_list(
        &mut self,
        is_in_block: bool,
    ) -> Result<Vec<ScriptStatement>, ScriptError> {
        let mut statement_list = Vec::new();
        loop {
            let source_token = self.peek_token().clone();
            match &source_token.token_kind {
                TokenKind::FileEnd if !is_in_block => return Ok(statement_list),
                TokenKind::FileEnd => {
                    return Err(self.create_error(
                        ErrorKind::SyntaxMistake,
                        "unexpected end of file, expecting \"}\"".to_string(),
                        source_token.line_number,
                    ));
                }
                TokenKind::PunctuationMark("}") if is_in_block => {
                    self.take_token();
                    return Ok(statement_list);
                }
                _ => statement_list.extend(self.parse_statement()?),
            }
        }
    }

    /// One statement, as the statements it stands for: none for an empty
    /// one (`;`, or `?>` alone), one `echo` for each value of an `echo`.
    fn parse_statement(&mut self) -> Result<Vec<ScriptStatement>, ScriptError> {
        let source_token = self.peek_token().clone();
        if matches!(&source_token.token_kind, TokenKind::NameWord(name_word)
                if !PHP_KEYWORD_ITEMS.contains(&name_word.to_ascii_lowercase().as_str()))
            && self.peek_next_token().token_kind == TokenKind::PunctuationMark(":")
        {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                "a label (for goto)".to_string(),
                source_token.line_number,
            ));
        }
        match &source_token.token_kind {
            TokenKind::InlineText(text_bytes) => {
                let text_bytes = text_bytes.clone();
                self.take_token();
                Ok(vec![ScriptStatement::PrintText(text_bytes)])
            }
            TokenKind::CloseTag | TokenKind::PunctuationMark(";") => {
                self.take_token();
                Ok(Vec::new())
            }
            TokenKind::PunctuationMark("{") => Err(self.create_error(
                ErrorKind::NotSupported,
                "a block of statements outside if, while or for".to_string(),
                source_token.line_number,
            )),
            TokenKind::NameWord(name_word) if name_word.eq_ignore_ascii_case("echo") => {
                self.take_token();
                let mut echo_items = Vec::new();
                loop {
                    let echo_value = self.parse_expression()?;
                    // PHP names the line of the value's last token.
                    let line_number =
                        self.token_items[self.token_offset.saturating_sub(1)].line_number;
                    echo_items.push(ScriptStatement::EchoValue {
                        echo_value,
                        line_number,
                    });
                    if !self.is_mark_next(",") {
                        break;
                    }
                    self.take_token();
                }
                self.expect_statement_end()?;
                Ok(echo_items)
            }
            TokenKind::NameWord(name_word) if name_word.eq_ignore_ascii_case("for") => {
                self.take_token();
                Ok(vec![self.parse_for_loop(source_token.line_number)?])
            }
            TokenKind::NameWord(name_word) if name_word.eq_ignore_ascii_case("if") => {
                self.take_token();
                Ok(vec![self.parse_if_branch(source_token.line_number)?])
            }
            TokenKind::NameWord(name_word)
                if name_word.eq_ignore_ascii_case("function")
                    && self.peek_next_token().token_kind != TokenKind::PunctuationMark("(") =>
            {
                self.take_token();
                self.parse_function_declaration(source_token.line_number)?;
                Ok(Vec::new())
            }
            TokenKind::NameWord(name_word) if name_word.eq_ignore_ascii_case("return") => {
                self.take_token();
                Ok(vec![self.parse_return()?])
            }
            TokenKind::NameWord(name_word) if name_word.eq_ignore_ascii_case("unset") => {
                self.take_token();
                let statement_list = self.parse_unset()?;
                self.expect_statement_end()?;
                Ok(statement_list)
            }
            TokenKind::CastMark("void") => {
                self.take_token();
                let script_expression = self.parse_expression()?;
                self.expect_statement_end()?;
                Ok(vec![ScriptStatement::EvaluateExpression(script_expression)])
            }
            TokenKind::NameWord(name_word) if name_word.eq_ignore_ascii_case("while") => {
                self.take_token();
                self.enter_nesting(source_token.line_number)?;
                let condition_value = self.parse_condition()?;
                let body_list = self.parse_block("while")?;
                self.leave_nesting();
                Ok(vec![ScriptStatement::WhileLoop {
                    condition_value,
                    body_list,
                    line_number: source_token.line_number,
                }])
            }
            _ => {
                let script_expression = self.parse_expression()?;
                self.expect_statement_end()?;
                Ok(vec![ScriptStatement::EvaluateExpression(script_expression)])
            }
        }
    }

    /// After `unset`: `(<variable>, <variable>)`, as one statement each.
    fn parse_unset(&mut self) -> Result<Vec<ScriptStatement>, ScriptError> {
        self.expect_mark("(")?;
        let mut statement_list = Vec::new();
        loop {
            let (assign_target, line_number) = self.parse_unset_target()?;
            match &assign_target {
                AssignTarget::VariableSlot(variable_slot) => {
                    self.program_reader
                        .find_unset_scope()
                        .slot_items
                        .insert(*variable_slot);
                }
                AssignTarget::NamedVariable { .. } => self.program_reader.mark_any_unset(),
                // Only a character, which PHP refuses to take out.
                AssignTarget::TextOffset { .. } => {}
            }
            statement_list.push(ScriptStatement::UnsetVariable {
                assign_target,
                line_number,
            });
            if self.is_mark_next(",") {
                self.take_token();
                if !self.is_mark_next(")") {
                    continue;
                }
            }
            self.expect_mark(")")?;
            return Ok(statement_list);
        }
    }

    /// A variable `unset` names, with its offsets, and its line.
    fn parse_unset_target(&mut self) -> Result<(AssignTarget, u32), ScriptError> {
        let start_token = self.peek_token().clone();
        let refuse_target = |file_parser: &Self, error_message: &str| {
            file_parser.create_error(
                ErrorKind::DeclarationMistake,
                error_message.to_string(),
                start_token.line_number,
            )
        };
        let is_bare_value = !self.is_mark_next("(");
        if matches!(
            start_token.token_kind,
            TokenKind::IntegerLiteral(_)
                | TokenKind::FloatLiteral(_)
                | TokenKind::PunctuationMark("++" | "--" | ")" | ",")
        ) {
            return Err(self.create_unexpected_error(&start_token, "a variable"));
        }
        let primary_value = self.parse_primary()?;
        let key_items = self.parse_key_list()?;
        if self.is_mark_next("(") {
            // `unset($name())`: of what a call gives.
            self.parse_argument_list()?;
            return Err(if self.is_mark_next("[") {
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
        create_assign_target(primary_value, key_items).map_err(|(written_value, key_items)| {
            let is_call = matches!(
                written_value,
                ScriptExpression::CallFunction { .. } | ScriptExpression::CallByName { .. }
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
                (false, true) => self.create_unexpected_error(&start_token, "a variable"),
                (false, false) => {
                    refuse_target(self, "Cannot use temporary expression in write context")
                }
            }
        })
    }

    /// After `isset`: `(<variable>, <variable>)`.
    fn parse_isset(&mut self) -> Result<ScriptExpression, ScriptError> {
        let start_line = self.expect_mark("(")?.line_number;
        self.enter_nesting(start_line)?;
        let mut checked_items = Vec::new();
        loop {
            let line_number = self.peek_token().line_number;
            let checked_value = self.parse_expression()?;
            if !matches!(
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
            if self.is_mark_next(",") {
                self.take_token();
                if !self.is_mark_next(")") {
                    continue;
                }
            }
            self.expect_mark(")")?;
            self.leave_nesting();
            return Ok(ScriptExpression::CheckPresent { checked_items });
        }
    }

    /// After `empty`: `(<value>)`.
    fn parse_empty(&mut self) -> Result<ScriptExpression, ScriptError> {
        self.expect_mark("(")?;
        let checked_value = self.parse_expression()?;
        self.expect_mark(")")?;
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
            TokenKind::PunctuationMark(";") | TokenKind::CloseTag => None,
            _ => Some(self.parse_expression()?),
        };
        // PHP names the line of the value's last token.
        let line_number = self.token_items[self.token_offset.saturating_sub(1)].line_number;
        self.expect_statement_end()?;
        Ok(ScriptStatement::ReturnValue {
            return_value,
            line_number,
        })
    }

    /// `;` or `?>`, which ends a statement too.
    fn expect_statement_end(&mut self) -> Result<(), ScriptError> {
        match self.peek_token().token_kind {
            TokenKind::PunctuationMark(";") | TokenKind::CloseTag => {
                self.take_token();
                Ok(())
            }
            _ => Err(self.create_unexpected_error(self.peek_token(), "\";\"")),
        }
    }

    /// After `for`: `(start; left < right; step)` and the body.
    /// After `if`: `(condition) { ... }`, then any number of
    /// `elseif (condition) { ... }` or `else if (condition) { ... }`, and
    /// at most one `else { ... }`.
    fn parse_if_branch(&mut self, line_number: u32) -> Result<ScriptStatement, ScriptError> {
        self.enter_nesting(line_number)?;
        let mut branch_items = Vec::new();
        let mut else_list = Vec::new();
        loop {
            let condition_value = self.parse_condition()?;
            let body_list = self.parse_block("if")?;
            branch_items.push(ConditionBranch {
                condition_value,
                body_list,
            });
            if self.is_word_next("elseif") {
                self.take_token();
                continue;
            }
            if !self.is_word_next("else") {
                break;
            }
            self.take_token();
            if self.is_word_next("if") {
                self.take_token();
                continue;
            }
            else_list = self.parse_block("else")?;
            break;
        }
        self.leave_nesting();
        Ok(ScriptStatement::IfBranch {
            branch_items,
            else_list,
        })
    }

    /// `(condition)` after `if`, `elseif` or `while`.
    fn parse_condition(&mut self) -> Result<ScriptExpression, ScriptError> {
        self.expect_mark("(")?;
        let condition_value = self.parse_expression()?;
        self.expect_mark(")")?;
        Ok(condition_value)
    }

    /// `{ ... }` after `if`, `else` or `while`; the forms without braces
    /// and with `:` are not on the list.
    fn parse_block(&mut self, keyword_text: &str) -> Result<Vec<ScriptStatement>, ScriptError> {
        if self.is_mark_next("{") {
            self.take_token();
            self.block_depth += 1;
            let statement_list = self.parse_statement_list(true)?;
            self.block_depth -= 1;
            return Ok(statement_list);
        }
        let error_message = if self.peek_token().token_kind == TokenKind::PunctuationMark(":") {
            format!("{keyword_text} with \":\" (only with {{ }})")
        } else {
            format!("{keyword_text} without {{ }}")
        };
        Err(self.create_error(
            ErrorKind::NotSupported,
            error_message,
            self.peek_token().line_number,
        ))
    }

    fn is_word_next(&self, keyword_text: &str) -> bool {
        matches!(&self.peek_token().token_kind, TokenKind::NameWord(name_word) if name_word.eq_ignore_ascii_case(keyword_text))
    }

    fn parse_for_loop(&mut self, line_number: u32) -> Result<ScriptStatement, ScriptError> {
        self.enter_nesting(line_number)?;
        self.expect_mark("(")?;
        let start_expression = self.parse_loop_part("start")?;
        self.expect_loop_part_end(";")?;
        if self.is_mark_next(";") {
            return Err(self.create_loop_part_error("condition"));
        }
        let condition_value = self.parse_loop_part("condition")?;
        self.expect_loop_part_end(";")?;
        let step_expression = self.parse_loop_part("step")?;
        self.expect_loop_part_end(")")?;
        self.block_depth += 1;
        let body_list = if self.is_mark_next("{") {
            self.take_token();
            self.parse_statement_list(true)?
        } else if self.is_mark_next(":") {
            self.parse_block("for")?
        } else {
            self.parse_statement()?
        };
        self.block_depth -= 1;
        self.leave_nesting();
        Ok(ScriptStatement::ForLoop {
            start_expression,
            condition_value,
            step_expression,
            body_list,
        })
    }

    fn parse_loop_part(&mut self, part_name: &str) -> Result<ScriptExpression, ScriptError> {
        if self.is_mark_next(";") || self.is_mark_next(")") {
            return Err(self.create_loop_part_error(part_name));
        }
        // `(void)` may come before a value that isn't used.
        if part_name != "condition" && self.peek_token().token_kind == TokenKind::CastMark("void") {
            self.take_token();
        }
        self.parse_expression()
    }

    fn create_loop_part_error(&self, part_name: &str) -> ScriptError {
        self.create_error(
            ErrorKind::NotSupported,
            format!("a for loop with no {part_name}"),
            self.peek_token().line_number,
        )
    }

    fn expect_loop_part_end(&mut self, mark_text: &str) -> Result<(), ScriptError> {
        if self.is_mark_next(",") {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                "more than one expression in a part of a for loop".to_string(),
                self.peek_token().line_number,
            ));
        }
        self.expect_mark(mark_text).map(|_| ())
    }

    /// An expression, one level of nesting deeper.
    fn parse_expression(&mut self) -> Result<ScriptExpression, ScriptError> {
        let line_number = self.peek_token().line_number;
        self.enter_nesting(line_number)?;
        let script_expression = self.parse_word_logic(WORD_OR_LEVEL)?;
        self.leave_nesting();
        Ok(script_expression)
    }

    /// Values joined by `or`, `xor` and `and`, which bind less tightly
    /// than anything else, giving a value included: `$a = true and false`
    /// gives `$a` `true`.
    fn parse_word_logic(&mut self, min_level: u8) -> Result<ScriptExpression, ScriptError> {
        let start_depth = self.nesting_depth;
        let mut left_value = self.parse_choice()?;
        while let Some((word_operator, operator_level)) = self.peek_word_operator()
            && operator_level >= min_level
        {
            let operator_line = self.take_token().line_number;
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
                    if is_boolean_value(&left_side) && is_boolean_value(&right_side) =>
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
        if self.is_word_next("or") {
            let logic_operator = WordOperator::ShortLogic(LogicOperator::LogicalOr);
            Some((logic_operator, WORD_OR_LEVEL))
        } else if self.is_word_next("xor") {
            Some((WordOperator::LogicXor, WORD_XOR_LEVEL))
        } else if self.is_word_next("and") {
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
        let start_depth = self.nesting_depth;
        let start_line = self.peek_token().line_number;
        let mut left_value = self.parse_fallback()?;
        // Whether the choice before this one has a chosen value.
        let mut last_choice: Option<bool> = None;
        while self.is_mark_next("?") {
            let condition_line = self.find_value_end_line();
            let choice_line = self.take_token().line_number;
            self.enter_nesting(choice_line)?;
            let chosen_value = if self.is_mark_next(":") {
                None
            } else {
                Some(Box::new(self.parse_expression()?))
            };
            self.expect_mark(":")?;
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
        if !self.is_mark_next("??") {
            return Ok(checked_value);
        }
        let fallback_line = self.take_token().line_number;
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
        let start_depth = self.nesting_depth;
        let mut left_value = self.parse_unary()?;
        while let Some((binary_operator, operator_level)) = self.peek_binary_operator() {
            if operator_level < min_level {
                break;
            }
            let operator_line = self.take_token().line_number;
            // Each operator is a level deeper for the left side.
            if let Err(nesting_error) = self.enter_nesting(operator_line) {
                self.nesting_depth = start_depth;
                return Err(nesting_error);
            }
            let right_value = self.parse_binary(operator_level + 1)?;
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
                    }
                }
                BinaryOperator::JoinMark => ScriptExpression::JoinValues {
                    left_value: Box::new(left_value),
                    right_value: Box::new(right_value),
                    line_number: operator_line,
                },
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
            "||" => Some((
                BinaryOperator::LogicOperation(LogicOperator::LogicalOr),
                OR_LEVEL,
            )),
            "&&" => Some((
                BinaryOperator::LogicOperation(LogicOperator::LogicalAnd),
                AND_LEVEL,
            )),
            "==" => comparison_sign(ComparisonOperator::IsEqual, EQUALITY_LEVEL),
            "<=>" => arithmetic_sign(ArithmeticOperator::OrderOperator, EQUALITY_LEVEL),
            "!=" | "<>" => comparison_sign(ComparisonOperator::NotEqual, EQUALITY_LEVEL),
            "===" => comparison_sign(ComparisonOperator::IsIdentical, EQUALITY_LEVEL),
            "!==" => comparison_sign(ComparisonOperator::NotIdentical, EQUALITY_LEVEL),
            "<" => comparison_sign(ComparisonOperator::IsLess, ORDER_LEVEL),
            "<=" => comparison_sign(ComparisonOperator::IsLessOrEqual, ORDER_LEVEL),
            ">" => comparison_sign(ComparisonOperator::IsGreater, ORDER_LEVEL),
            ">=" => comparison_sign(ComparisonOperator::IsGreaterOrEqual, ORDER_LEVEL),
            "|" => arithmetic_sign(ArithmeticOperator::BitOrOperator, BIT_OR_LEVEL),
            "^" => arithmetic_sign(ArithmeticOperator::BitXorOperator, BIT_XOR_LEVEL),
            "&" => arithmetic_sign(ArithmeticOperator::BitAndOperator, BIT_AND_LEVEL),
            "." => Some((BinaryOperator::JoinMark, JOIN_LEVEL)),
            "<<" => arithmetic_sign(ArithmeticOperator::ShiftLeftOperator, SHIFT_LEVEL),
            ">>" => arithmetic_sign(ArithmeticOperator::ShiftRightOperator, SHIFT_LEVEL),
            "+" => arithmetic_sign(ArithmeticOperator::AddOperator, ADDITION_LEVEL),
            "-" => arithmetic_sign(ArithmeticOperator::SubtractOperator, ADDITION_LEVEL),
            "*" => arithmetic_sign(ArithmeticOperator::MultiplyOperator, MULTIPLICATION_LEVEL),
            "/" => arithmetic_sign(ArithmeticOperator::DivideOperator, MULTIPLICATION_LEVEL),
            "%" => arithmetic_sign(ArithmeticOperator::ModuloOperator, MULTIPLICATION_LEVEL),
            _ => None,
        }
    }

    /// `!<value>`, `@<value>`, `-<value>` (PHP's `<value> * -1`),
    /// `+<value>` (`<value> * 1`), `~<value>`, or a value with `**`
    /// after it (which binds tighter: `-2 ** 2` is `-(2 ** 2)`).
    fn parse_unary(&mut self) -> Result<ScriptExpression, ScriptError> {
        if self.is_mark_next("!") {
            let not_line = self.take_token().line_number;
            self.enter_nesting(not_line)?;
            let negated_value = self.parse_unary()?;
            self.leave_nesting();
            return Ok(ScriptExpression::NotValue(Box::new(negated_value)));
        }
        if self.is_mark_next("@") {
            let silence_line = self.take_token().line_number;
            self.enter_nesting(silence_line)?;
            let silenced_value = self.parse_unary()?;
            self.leave_nesting();
            return Ok(ScriptExpression::SilencedValue(Box::new(silenced_value)));
        }
        if let TokenKind::CastMark(cast_name) = self.peek_token().token_kind {
            let cast_line = self.take_token().line_number;
            return self.parse_cast(cast_name, cast_line);
        }
        let (arithmetic_operator, right_number) = match self.peek_token().token_kind {
            TokenKind::PunctuationMark("-") => (ArithmeticOperator::MultiplyOperator, -1),
            TokenKind::PunctuationMark("+") => (ArithmeticOperator::MultiplyOperator, 1),
            TokenKind::PunctuationMark("~") => (ArithmeticOperator::BitNotOperator, 0),
            _ => return self.parse_power(),
        };
        let sign_line = self.take_token().line_number;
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
        })
    }

    /// A value, and `** <value>` after it: `**` groups from the right
    /// (`2 ** 3 ** 2` is `2 ** 9`), and its right side may have a sign
    /// (`2 ** -1`).
    fn parse_power(&mut self) -> Result<ScriptExpression, ScriptError> {
        let base_value = self.parse_postfix()?;
        if !self.is_mark_next("**") {
            return Ok(base_value);
        }
        let power_line = self.take_token().line_number;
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
        })
    }

    /// A value, `++` or `--` after a variable, or a variable given a
    /// value. Giving a value is itself a value, wherever one can be:
    /// `!$found = find_item()` is `!($found = find_item())`, as in PHP.
    fn parse_postfix(&mut self) -> Result<ScriptExpression, ScriptError> {
        // `($name) = 1` is a syntax error in PHP, `($name)[0] = 1` is not.
        let is_bare_value = !self.is_mark_next("(");
        let takes_offset = !matches!(
            &self.peek_token().token_kind,
            TokenKind::IntegerLiteral(_)
                | TokenKind::FloatLiteral(_)
                | TokenKind::PunctuationMark("++" | "--")
        ) && !self.is_word_next("isset")
            && !self.is_word_next("empty");
        let primary_value = self.parse_primary()?;
        let key_items = if takes_offset {
            self.parse_key_list()?
        } else {
            Vec::new()
        };
        let can_change = is_bare_value || !key_items.is_empty();
        let (primary_value, key_items) = if let Some(assign_kind) =
            self.peek_assign_kind().filter(|_| can_change)
        {
            let operator_line = self.peek_token().line_number;
            match create_assign_target(primary_value, key_items) {
                Ok((assign_target, line_number)) => {
                    return self.parse_assignment(assign_target, assign_kind, line_number);
                }
                Err((written_value, key_items)) if !key_items.is_empty() => {
                    let is_call = matches!(
                        written_value,
                        ScriptExpression::CallFunction { .. } | ScriptExpression::CallByName { .. }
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
        let step_direction = if self.is_mark_next("++") {
            StepDirection::StepUp
        } else if self.is_mark_next("--") {
            StepDirection::StepDown
        } else {
            let read_value = self.read_key_list(primary_value, key_items)?;
            return self.parse_value_tail(read_value);
        };
        let step_token = self.take_token();
        let target_parts = if can_change {
            create_assign_target(primary_value, key_items).ok()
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

    /// The offsets and calls after a value: `$name(...)`, `$name(...)[0]`,
    /// `$$name(...)`. A call by name is of what a variable holds.
    fn parse_value_tail(
        &mut self,
        mut inner_value: ScriptExpression,
    ) -> Result<ScriptExpression, ScriptError> {
        if matches!(
            inner_value,
            ScriptExpression::VariableRead { .. }
                | ScriptExpression::VariableByName { .. }
                | ScriptExpression::ReadOffset { .. }
        ) && self.is_mark_next("(")
        {
            let (argument_items, line_number) = self.parse_argument_list()?;
            inner_value = ScriptExpression::CallByName {
                name_value: Box::new(inner_value),
                argument_items,
                find_kind: FindKind::VariableCall,
                line_number,
            };
            let key_items = self.parse_key_list()?;
            inner_value = self.read_key_list(inner_value, key_items)?;
        }
        Ok(inner_value)
    }

    /// `[<key>]`, as many as there are.
    fn parse_key_list(&mut self) -> Result<Vec<OffsetKey>, ScriptError> {
        let mut key_items = Vec::new();
        let start_depth = self.nesting_depth;
        while self.is_mark_next("[") {
            let start_line = self.take_token().line_number;
            // Each offset is a level deeper for what is before it.
            self.enter_nesting(start_line)?;
            let key_value = if self.is_mark_next("]") {
                None
            } else {
                Some(self.parse_expression()?)
            };
            let line_number = if key_value.is_some() {
                self.find_value_end_line()
            } else {
                start_line
            };
            self.expect_mark("]")?;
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
            let part_value = match part_token.token_kind {
                TokenKind::TemplateEnd => break,
                TokenKind::TemplateText(text_bytes) => {
                    // The text has the line of the variable before it.
                    part_items.push(TemplatePart {
                        part_value: ScriptExpression::ConstantValue(ScriptConstant::TextBytes(
                            text_bytes,
                        )),
                        line_number: text_line,
                    });
                    before_line = line_number;
                    continue;
                }
                TokenKind::VariableName(variable_name) => {
                    let variable_value = self.create_variable_read(&variable_name, line_number);
                    self.parse_template_offset(variable_value, line_number)
                }
                TokenKind::TemplateCurly => {
                    let part_value = self.parse_template_code()?;
                    self.expect_mark("}")?;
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
                    self.expect_mark("}")?;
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
                    return Err(self.create_unexpected_error(&part_token, "the end of a string"));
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
        self.take_token();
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
        while self.is_mark_next("(") {
            let call_line = self.peek_token().line_number;
            self.enter_nesting(call_line)?;
            part_value = self.parse_value_tail(part_value)?;
            self.leave_nesting();
            if self.is_mark_next("(") {
                return Err(self.create_error(
                    ErrorKind::NotSupported,
                    "a call of what a call gives".to_string(),
                    call_line,
                ));
            }
        }
        Ok(part_value)
    }

    fn create_variable_read(&mut self, variable_name: &str, line_number: u32) -> ScriptExpression {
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
            "=" => return Some(AssignKind::SetAlways),
            "??=" => return Some(AssignKind::FillEmpty),
            ".=" => return Some(AssignKind::CombineWith(CombineOperator::JoinText)),
            "+=" => ArithmeticOperator::AddOperator,
            "-=" => ArithmeticOperator::SubtractOperator,
            "*=" => ArithmeticOperator::MultiplyOperator,
            "/=" => ArithmeticOperator::DivideOperator,
            "%=" => ArithmeticOperator::ModuloOperator,
            "**=" => ArithmeticOperator::PowerOperator,
            "&=" => ArithmeticOperator::BitAndOperator,
            "|=" => ArithmeticOperator::BitOrOperator,
            "^=" => ArithmeticOperator::BitXorOperator,
            "<<=" => ArithmeticOperator::ShiftLeftOperator,
            ">>=" => ArithmeticOperator::ShiftRightOperator,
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
        let operator_line = self.take_token().line_number;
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

    /// After `++` or `--`: the variable it changes first.
    fn parse_prefix_step(
        &mut self,
        step_direction: StepDirection,
    ) -> Result<ScriptExpression, ScriptError> {
        let variable_token = self.peek_token().clone();
        if !matches!(
            variable_token.token_kind,
            TokenKind::VariableName(_) | TokenKind::PunctuationMark("$")
        ) {
            return Err(self.create_unexpected_error(&variable_token, "a variable"));
        }
        let primary_value = self.parse_primary()?;
        let key_items = self.parse_key_list()?;
        let Ok((assign_target, line_number)) = create_assign_target(primary_value, key_items)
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
        match source_token.token_kind {
            TokenKind::IntegerLiteral(integer_value) => Ok(ScriptExpression::ConstantValue(
                ScriptConstant::IntegerNumber(integer_value),
            )),
            TokenKind::FloatLiteral(float_value) => Ok(ScriptExpression::ConstantValue(
                ScriptConstant::FloatNumber(float_value),
            )),
            TokenKind::QuotedString(text_bytes) => Ok(ScriptExpression::ConstantValue(
                ScriptConstant::TextBytes(text_bytes),
            )),
            TokenKind::TemplateStart => self.parse_template(line_number),
            TokenKind::VariableName(variable_name) => Ok(ScriptExpression::VariableRead {
                variable_slot: self.program_reader.find_variable_slot(&variable_name),
                line_number,
            }),
            TokenKind::PunctuationMark("(") => {
                let inner_value = self.parse_expression()?;
                self.expect_mark(")")?;
                Ok(inner_value)
            }
            TokenKind::PunctuationMark("$") => self.parse_variable_by_name(line_number),
            TokenKind::PunctuationMark("++") => self.parse_prefix_step(StepDirection::StepUp),
            TokenKind::PunctuationMark("--") => self.parse_prefix_step(StepDirection::StepDown),
            TokenKind::PunctuationMark("&") => Err(self.create_error(
                ErrorKind::NotSupported,
                "a reference (\"&\")".to_string(),
                line_number,
            )),
            TokenKind::NameWord(name_word)
                if self.peek_token().token_kind != TokenKind::PunctuationMark("(")
                    && find_constant_word(&name_word).is_some() =>
            {
                Ok(ScriptExpression::ConstantValue(
                    find_constant_word(&name_word).expect("checked just above"),
                ))
            }
            TokenKind::NameWord(name_word) if name_word.eq_ignore_ascii_case("rand") => {
                self.parse_rand_call(line_number)
            }
            TokenKind::NameWord(name_word) if IncludeKind::find_kind(&name_word).is_some() => {
                let include_kind = IncludeKind::find_kind(&name_word).expect("checked just above");
                self.parse_include(line_number, include_kind)
            }
            TokenKind::NameWord(name_word)
                if name_word.eq_ignore_ascii_case("isset") && self.is_mark_next("(") =>
            {
                self.parse_isset()
            }
            TokenKind::NameWord(name_word)
                if name_word.eq_ignore_ascii_case("empty") && self.is_mark_next("(") =>
            {
                self.parse_empty()
            }
            TokenKind::NameWord(name_word)
                if name_word.eq_ignore_ascii_case("eval") && self.is_mark_next("(") =>
            {
                self.parse_eval(line_number)
            }
            TokenKind::NameWord(name_word)
                if (name_word.eq_ignore_ascii_case("function")
                    || name_word.eq_ignore_ascii_case("fn"))
                    && self.peek_token().token_kind == TokenKind::PunctuationMark("(") =>
            {
                Err(self.create_error(
                    ErrorKind::NotSupported,
                    "a function without a name".to_string(),
                    line_number,
                ))
            }
            TokenKind::NameWord(name_word)
                if self.peek_token().token_kind == TokenKind::PunctuationMark("(")
                    && OWN_CALL_NAMES.contains(&name_word.to_ascii_lowercase().as_str()) =>
            {
                self.parse_own_call(&name_word.to_ascii_lowercase())
            }
            TokenKind::NameWord(name_word)
                if self.peek_token().token_kind == TokenKind::PunctuationMark("(")
                    && !is_reserved_word(&name_word) =>
            {
                self.parse_function_call(&name_word)
            }
            TokenKind::NameWord(name_word)
                if matches!(
                    name_word.to_ascii_lowercase().as_str(),
                    "__file__" | "__dir__" | "__line__"
                ) =>
            {
                Ok(match name_word.to_ascii_lowercase().as_str() {
                    "__file__" => ScriptExpression::PlacePath {
                        place_text: self.canonical_path.to_string(),
                    },
                    "__dir__" => ScriptExpression::PlacePath {
                        place_text: find_folder_path(self.canonical_path).to_string(),
                    },
                    _ => ScriptExpression::ConstantValue(ScriptConstant::IntegerNumber(i64::from(
                        line_number,
                    ))),
                })
            }
            TokenKind::NameWord(name_word)
                if !is_reserved_word(&name_word)
                    && !MAGIC_CONSTANT_NAMES.contains(&name_word.to_ascii_lowercase().as_str())
                    && !matches!(
                        self.peek_token().token_kind,
                        TokenKind::PunctuationMark("(") | TokenKind::UnknownOperator("::" | "\\")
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
                        ValueView::NullValue | ValueView::BooleanValue(_) => {
                            unreachable!("no constant of numbers is one")
                        }
                    }));
                }
                if is_php_constant(name_word.as_bytes()) {
                    return Err(self.create_error(
                        ErrorKind::NotSupported,
                        format!("the constant {name_word}"),
                        line_number,
                    ));
                }
                Ok(ScriptExpression::ReadConstant {
                    constant_name: name_word,
                    line_number,
                })
            }
            _ => {
                // Put it back, to name it with the next token in view.
                self.token_offset = start_offset;
                Err(self.create_unexpected_error(&source_token, "a value"))
            }
        }
    }

    /// After a `$` that a `$` or `{` follows: `$name`, `$$name` and so on,
    /// or `{<value>}`, whose value is a variable's name.
    fn parse_variable_by_name(
        &mut self,
        line_number: u32,
    ) -> Result<ScriptExpression, ScriptError> {
        self.enter_nesting(line_number)?;
        let name_value = if self.is_mark_next("{") {
            self.take_token();
            let name_value = self.parse_expression()?;
            self.expect_mark("}")?;
            name_value
        } else {
            // `$$$name` is `${${$name}}`.
            let name_offset = self.token_offset;
            let name_token = self.take_token();
            match name_token.token_kind {
                TokenKind::VariableName(variable_name) => ScriptExpression::VariableRead {
                    variable_slot: self.program_reader.find_variable_slot(&variable_name),
                    line_number: name_token.line_number,
                },
                TokenKind::PunctuationMark("$") => {
                    self.parse_variable_by_name(name_token.line_number)?
                }
                _ => {
                    self.token_offset = name_offset;
                    return Err(self.create_unexpected_error(&name_token, "a variable"));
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
        self.expect_mark("(")?;
        self.enter_nesting(line_number)?;
        let code_value = self.parse_expression()?;
        self.leave_nesting();
        self.expect_mark(")")?;
        self.program_reader.uses_eval = true;
        self.program_reader.mark_any_variable();
        self.program_reader.mark_any_unset();
        Ok(ScriptExpression::EvalCode {
            code_value: Box::new(code_value),
            line_number,
        })
    }

    /// After `rand`: `(min, max)`.
    fn parse_rand_call(&mut self, line_number: u32) -> Result<ScriptExpression, ScriptError> {
        let refuse_count = |file_parser: &Self| {
            file_parser.create_error(
                ErrorKind::NotSupported,
                "rand() with other than two values".to_string(),
                line_number,
            )
        };
        self.expect_mark("(")?;
        if self.is_mark_next(")") {
            return Err(refuse_count(self));
        }
        let minimum_value = self.parse_expression()?;
        if self.is_mark_next(")") {
            return Err(refuse_count(self));
        }
        self.expect_mark(",")?;
        let maximum_value = self.parse_expression()?;
        if self.is_mark_next(",") {
            return Err(refuse_count(self));
        }
        // PHP names the line where the call starts.
        self.expect_mark(")")?;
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
    /// itself without end, or that can't be read now).
    fn parse_include(
        &mut self,
        line_number: u32,
        include_kind: IncludeKind,
    ) -> Result<ScriptExpression, ScriptError> {
        self.enter_nesting(line_number)?;
        let path_value = self.parse_expression()?;
        self.leave_nesting();
        if let Some(name_bytes) = find_fixed_text(&path_value)
            && let Ok(include_name) = core::str::from_utf8(&name_bytes)
            && !include_name.is_empty()
            && !include_name.contains('\0')
            && let Some(file_index) =
                self.read_fixed_include(include_name, include_kind, line_number)?
        {
            return Ok(ScriptExpression::IncludeFile {
                file_index,
                include_kind,
                line_number,
            });
        }
        self.program_reader.uses_eval = true;
        self.program_reader.mark_any_variable();
        self.program_reader.mark_any_unset();
        Ok(ScriptExpression::IncludePath {
            path_value: Box::new(path_value),
            include_kind,
            line_number,
        })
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
        let Ok(source_bytes) = read_file_bytes(&include_path) else {
            return Ok(None);
        };
        let include_file_name = name_include_file(self.file_name, include_name);
        self.enter_nesting(line_number)?;
        let file_index =
            self.program_reader
                .load_file(&include_path, &include_file_name, &source_bytes)?;
        self.leave_nesting();
        Ok(Some(file_index))
    }

    /// After `function`: `name($first, $second) { ... }`, at the top level
    /// of a file. The script's own functions exist from its start; an
    /// included file's, from the moment its `include` runs.
    fn parse_function_declaration(&mut self, line_number: u32) -> Result<(), ScriptError> {
        let name_token = self.peek_token().clone();
        let declaration_place = (self.file_path.to_string(), self.token_offset, line_number);
        let function_name = match &name_token.token_kind {
            TokenKind::PunctuationMark("&") => {
                return Err(self.create_error(
                    ErrorKind::NotSupported,
                    "a function that gives a reference (\"&\")".to_string(),
                    name_token.line_number,
                ));
            }
            TokenKind::NameWord(name_word) if !is_reserved_word(name_word) => name_word.clone(),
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
        self.take_token();
        if self.block_depth > 0 || self.is_in_function {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                "a function declared inside if, while, for or another function".to_string(),
                line_number,
            ));
        }
        let function_index = self.program_reader.find_function_index(&function_name);
        // The same declaration, read again for another scope that includes
        // its file, is the same function.
        let earlier_place = self
            .program_reader
            .declaration_place_map
            .get(&function_index);
        let is_read_again = earlier_place.is_some_and(|(earlier_path, earlier_offset, _)| {
            (earlier_path, *earlier_offset) == (&declaration_place.0, declaration_place.1)
        });
        if let Some((earlier_path, _, _)) = earlier_place
            && !is_read_again
            && *earlier_path != declaration_place.0
        {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                format!("the function {function_name}() declared in two files"),
                line_number,
            ));
        }
        if (earlier_place.is_some() && !is_read_again) || is_php_function(&function_name) {
            // PHP's words: a function of the script was declared at its
            // first place; one of PHP's own, nowhere.
            let earlier_text = match earlier_place {
                Some((earlier_path, _, earlier_line)) if !is_read_again => format!(
                    " (previously declared in {}:{earlier_line})",
                    find_canonical_path(earlier_path)
                ),
                _ => String::new(),
            };
            return Err(self.create_error(
                ErrorKind::DeclarationMistake,
                format!("Cannot redeclare function {function_name}(){earlier_text}"),
                line_number,
            ));
        }
        self.program_reader
            .declaration_place_map
            .insert(function_index, declaration_place);
        self.declared_function_items
            .push((function_index, line_number));
        let parameter_names = self.parse_parameter_list()?;
        if self.peek_token().token_kind == TokenKind::PunctuationMark(":") {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                "a type of a function's result".to_string(),
                self.peek_token().line_number,
            ));
        }
        self.expect_mark("{")?;
        self.enter_nesting(line_number)?;
        let mut function_scope = VariableScope {
            scope_function: Some(function_index),
            ..VariableScope::default()
        };
        for parameter_name in &parameter_names {
            function_scope
                .variable_slot_map
                .insert(parameter_name.clone(), function_scope.variable_names.len());
            function_scope.variable_names.push(parameter_name.clone());
        }
        self.program_reader.scope_items.push(function_scope);
        self.is_in_function = true;
        let body_result = self.parse_statement_list(true);
        self.is_in_function = false;
        let function_scope = self
            .program_reader
            .scope_items
            .pop()
            .expect("the function's scope was pushed");
        let statement_list = body_result?;
        self.leave_nesting();
        if is_read_again {
            return Ok(());
        }
        let script_function = &mut self.program_reader.function_items[function_index];
        // The name as the declaration writes it.
        script_function.function_name = function_name;
        script_function.function_body = Some(FunctionBody {
            file_index: self.file_index,
            parameter_count: parameter_names.len(),
            variable_names: function_scope.variable_names,
            statement_list,
            finds_variables_by_name: function_scope.finds_variables_by_name,
            unset_scope: function_scope.unset_scope,
            keeps_argument_list: function_scope.keeps_argument_list,
        });
        Ok(())
    }

    /// `($first, $second)` after a function's name: the parameters'
    /// names. Default values, types, `&` and `...` are not on the list.
    fn parse_parameter_list(&mut self) -> Result<Vec<String>, ScriptError> {
        self.expect_mark("(")?;
        let mut parameter_names: Vec<String> = Vec::new();
        loop {
            if self.is_mark_next(")") {
                self.take_token();
                return Ok(parameter_names);
            }
            let parameter_token = self.take_token();
            let parameter_line = parameter_token.line_number;
            let refusal_text = match &parameter_token.token_kind {
                TokenKind::VariableName(parameter_name) => {
                    if parameter_names.contains(parameter_name) {
                        return Err(self.create_error(
                            ErrorKind::DeclarationMistake,
                            format!("Redefinition of parameter ${parameter_name}"),
                            parameter_line,
                        ));
                    }
                    parameter_names.push(parameter_name.clone());
                    None
                }
                TokenKind::PunctuationMark("&") => Some("a parameter by reference (\"&\")"),
                TokenKind::UnknownOperator("...") => Some("a parameter with \"...\""),
                TokenKind::PunctuationMark("?") | TokenKind::NameWord(_) => {
                    Some("a type of a parameter")
                }
                other_kind => {
                    return Err(self.create_error(
                        ErrorKind::SyntaxMistake,
                        format!(
                            "unexpected {}, expecting a variable",
                            describe_token(other_kind)
                        ),
                        parameter_line,
                    ));
                }
            };
            if let Some(refusal_text) = refusal_text {
                return Err(self.create_error(
                    ErrorKind::NotSupported,
                    refusal_text.to_string(),
                    parameter_line,
                ));
            }
            if self.is_mark_next("=") {
                return Err(self.create_error(
                    ErrorKind::NotSupported,
                    "a default value of a parameter".to_string(),
                    self.peek_token().line_number,
                ));
            }
            if self.is_mark_next(",") {
                self.take_token();
            } else if !self.is_mark_next(")") {
                return Err(self.create_unexpected_error(self.peek_token(), "\",\" or \")\""));
            }
        }
    }

    /// A call's values, `(value, value)`; gives them and the line of the
    /// call's start (the function's name, or the variable that names
    /// it), which PHP names for the call.
    fn parse_argument_list(&mut self) -> Result<(Vec<ScriptExpression>, u32), ScriptError> {
        let call_line = self.token_items[self.token_offset.saturating_sub(1)].line_number;
        self.expect_mark("(")?;
        let mut argument_items = Vec::new();
        loop {
            if self.is_mark_next(")") {
                break;
            }
            let argument_token = self.peek_token().clone();
            if argument_token.token_kind == TokenKind::UnknownOperator("...") {
                return Err(self.create_error(
                    ErrorKind::NotSupported,
                    "\"...\" in a call".to_string(),
                    argument_token.line_number,
                ));
            }
            if matches!(argument_token.token_kind, TokenKind::NameWord(_))
                && self.peek_next_token().token_kind == TokenKind::PunctuationMark(":")
            {
                return Err(self.create_error(
                    ErrorKind::NotSupported,
                    "an argument given by name".to_string(),
                    argument_token.line_number,
                ));
            }
            argument_items.push(self.parse_expression()?);
            if self.is_mark_next(",") {
                self.take_token();
            } else if !self.is_mark_next(")") {
                return Err(self.create_unexpected_error(self.peek_token(), "\",\" or \")\""));
            }
        }
        self.take_token();
        Ok((argument_items, call_line))
    }

    /// After the name of one of nphp's own functions about functions and
    /// constants: `call_user_func`, `function_exists`, `is_callable`,
    /// `func_num_args`, `func_get_arg`, `define`, `defined` or `constant`
    /// (in lower case).
    fn parse_own_call(&mut self, lower_name: &str) -> Result<ScriptExpression, ScriptError> {
        let (mut argument_items, line_number) = self.parse_argument_list()?;
        // With a wrong number of values, the call is made by name, and
        // stops with PHP's message when it runs.
        let call_by_name = |argument_items: Vec<ScriptExpression>| ScriptExpression::CallByName {
            name_value: Box::new(ScriptExpression::ConstantValue(ScriptConstant::TextBytes(
                lower_name.as_bytes().to_vec(),
            ))),
            argument_items,
            find_kind: FindKind::VariableCall,
            line_number,
        };
        match (lower_name, argument_items.len()) {
            ("call_user_func", 0) => Ok(call_by_name(argument_items)),
            ("call_user_func", _) => {
                let name_value = argument_items.remove(0);
                Ok(ScriptExpression::CallByName {
                    name_value: Box::new(name_value),
                    argument_items,
                    find_kind: FindKind::UserCall,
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
                | "set_time_limit",
                _,
            ) => Ok(call_by_name(argument_items)),
            ("func_num_args", 0) => {
                self.mark_argument_list();
                Ok(ScriptExpression::CountArguments { line_number })
            }
            ("func_get_arg", 1) => {
                self.mark_argument_list();
                Ok(ScriptExpression::ReadArgument {
                    position_value: Box::new(argument_items.remove(0)),
                    line_number,
                })
            }
            (_, argument_count) => Err(self.create_error(
                ErrorKind::NotSupported,
                format!("{lower_name}() with {argument_count} values"),
                line_number,
            )),
        }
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
        let (argument_items, line_number) = self.parse_argument_list()?;
        let function_index = self.program_reader.find_function_index(function_name);
        let first_call = &mut self.program_reader.first_call_items[function_index];
        if first_call.is_none() {
            *first_call = Some(CallPlace {
                file_name: self.file_name.to_string(),
                line_number,
            });
        }
        Ok(ScriptExpression::CallFunction {
            function_index,
            argument_items,
            line_number,
        })
    }
}

/// nphp's own functions about functions and constants, which the reader
/// reads itself.
const OWN_CALL_NAMES: [&str; 28] = [
    "call_user_func",
    "function_exists",
    "is_callable",
    "func_num_args",
    "func_get_arg",
    "define",
    "defined",
    "constant",
    "error_reporting",
    "trigger_error",
    "user_error",
    "error_log",
    "set_error_handler",
    "restore_error_handler",
    "get_error_handler",
    "register_shutdown_function",
    "ini_get",
    "ini_set",
    "ini_alter",
    "ini_restore",
    "get_cfg_var",
    "php_ini_loaded_file",
    "php_ini_scanned_files",
    "ini_parse_quantity",
    "memory_get_usage",
    "memory_get_peak_usage",
    "memory_reset_peak_usage",
    "set_time_limit",
];

/// A word PHP keeps for itself, which can't name a function: a keyword,
/// or `true`, `false` and `null`.
fn is_reserved_word(name_word: &str) -> bool {
    let lower_name = name_word.to_ascii_lowercase();
    PHP_KEYWORD_ITEMS.contains(&lower_name.as_str())
        || matches!(
            lower_name.as_str(),
            "echo" | "for" | "include" | "include_once" | "require" | "require_once"
        )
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
const JOIN_LEVEL: u8 = 8;
const SHIFT_LEVEL: u8 = 9;
const ADDITION_LEVEL: u8 = 10;
const MULTIPLICATION_LEVEL: u8 = 11;

/// Whether an expression gives `true` or `false`, whatever its values.
fn is_boolean_value(script_expression: &ScriptExpression) -> bool {
    matches!(
        script_expression,
        ScriptExpression::CompareValues { .. }
            | ScriptExpression::LogicValue { .. }
            | ScriptExpression::NotValue(_)
            | ScriptExpression::CheckPresent { .. }
            | ScriptExpression::CheckEmpty(_)
            | ScriptExpression::CastValue {
                cast_kind: CastKind::BooleanValue,
                ..
            }
            | ScriptExpression::ConstantValue(ScriptConstant::BooleanValue(_))
    )
}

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
    ComparisonOperation(ComparisonOperator),
    LogicOperation(LogicOperator),
}

/// `true`, `false` or `null`, in any case, as PHP reads them.
fn find_constant_word(name_word: &str) -> Option<ScriptConstant> {
    match name_word.to_ascii_lowercase().as_str() {
        "true" => Some(ScriptConstant::BooleanValue(true)),
        "false" => Some(ScriptConstant::BooleanValue(false)),
        "null" => Some(ScriptConstant::NullValue),
        _ => None,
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
        TokenKind::PunctuationMark(mark_text) => format!("\"{mark_text}\""),
        TokenKind::UnknownOperator(operator_text) => format!("\"{operator_text}\""),
        TokenKind::CastMark(cast_name) => format!("\"({cast_name})\""),
        TokenKind::FileEnd => "end of file".to_string(),
    }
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

/// The text of a path written with fixed parts only: texts, `__FILE__`,
/// `__DIR__`, and `.` between them (`__DIR__ . '/lib/part.php'`), so that
/// an `include` of it is read before the script runs and compiled in.
fn find_fixed_text(path_value: &ScriptExpression) -> Option<Vec<u8>> {
    match path_value {
        ScriptExpression::ConstantValue(ScriptConstant::TextBytes(text_bytes)) => {
            Some(text_bytes.clone())
        }
        ScriptExpression::PlacePath { place_text } => Some(place_text.as_bytes().to_vec()),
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
#[cfg(not(nphp_runtime))]
pub fn find_canonical_path(file_path: &str) -> String {
    std::fs::canonicalize(file_path)
        .map(|canonical_path| canonical_path.to_string_lossy().into_owned())
        .unwrap_or_else(|_| file_path.to_string())
}

#[cfg(nphp_runtime)]
pub fn find_canonical_path(file_path: &str) -> String {
    crate::source_files::find_canonical_path(file_path)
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

/// A file's bytes, refusing one over [`MAX_FILE_SIZE`]; the error is the
/// reason, for a message.
#[cfg(not(nphp_runtime))]
pub fn read_file_bytes(file_path: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let source_file = std::fs::File::open(file_path).map_err(describe_io_error)?;
    // A folder or a device is not read (PHP doesn't); a file or a pipe
    // is.
    if let Ok(file_metadata) = source_file.metadata()
        && !file_metadata.is_file()
        && !std::os::unix::fs::FileTypeExt::is_fifo(&file_metadata.file_type())
    {
        return Err(if file_metadata.is_dir() {
            "it is a folder"
        } else {
            "it is not a file"
        }
        .to_string());
    }
    let mut source_bytes = Vec::new();
    source_file
        .take(MAX_FILE_SIZE + 1)
        .read_to_end(&mut source_bytes)
        .map_err(describe_io_error)?;
    if source_bytes.len() as u64 > MAX_FILE_SIZE {
        return Err(format!(
            "the file is larger than {} MiB",
            MAX_FILE_SIZE / 1024 / 1024
        ));
    }
    Ok(source_bytes)
}

#[cfg(not(nphp_runtime))]
fn describe_io_error(io_error: std::io::Error) -> String {
    match io_error.kind() {
        std::io::ErrorKind::NotFound => "no such file".to_string(),
        std::io::ErrorKind::PermissionDenied => "permission denied".to_string(),
        std::io::ErrorKind::IsADirectory => "it is a folder".to_string(),
        _ if io_error.raw_os_error() == Some(36) => "the path is too long".to_string(),
        // As a compiled program words it (`runtime/source_files.rs`).
        _ => "it can't be read".to_string(),
    }
}

/// A file's bytes, read with Linux's calls: a compiled program reads the
/// files code from `eval` includes when it runs.
#[cfg(nphp_runtime)]
pub fn read_file_bytes(file_path: &str) -> Result<Vec<u8>, String> {
    crate::source_files::read_file_bytes(file_path)
}

#[cfg(test)]
mod script_reader_tests {
    use super::{
        PHP_CONSTANT_NAMES, PHP_FUNCTION_NAMES, is_php_constant, is_php_function,
        read_script_source,
    };

    /// The lists of PHP's names are sorted, so each of their names is
    /// found by halving them, and only those.
    #[test]
    fn find_every_php_name() {
        for function_name in PHP_FUNCTION_NAMES.lines() {
            assert!(is_php_function(function_name), "{function_name}");
            assert!(
                is_php_function(&function_name.to_ascii_uppercase()),
                "{function_name}"
            );
        }
        for constant_name in PHP_CONSTANT_NAMES.lines() {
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
