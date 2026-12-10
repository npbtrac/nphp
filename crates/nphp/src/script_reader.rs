//! The front end both modes share: reads a script and every file it
//! includes, checks that they use only what nphp understands, and gives
//! the [`ScriptProgram`]. A script is refused here, before any of it
//! runs, with one message for both modes.
//!
//! What nphp understands (dev-docs/00-overview.md has the table):
//! text outside `<?php ... ?>`; whole numbers and floats in decimal;
//! `true`, `false`, `null`; `$name` and `=`; `+`, `-`, `*`, `/`, `%`, and
//! `-` before a value; `<` as a `for` loop's condition; `$name++` and
//! `$name--`;
//! `for (start; left < right; step) { ... }`; `rand(min, max)`; `echo`
//! with one value; and `include('name')` of a file in the same folder.
//!
//! Hostile input: a file over [`MAX_FILE_SIZE`] is refused, nesting
//! deeper than [`MAX_NESTING_DEPTH`] (parentheses, `+` chains, loops,
//! `=` chains) is refused, and so is a file that includes itself, directly
//! or not, so no script can overflow the stack or loop while it is read.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::script_error::{ErrorKind, ScriptError};
use crate::script_program::{
    ConditionBranch, LogicOperator, ScriptConstant, ScriptExpression, ScriptFile, ScriptProgram,
    ScriptStatement,
};
use crate::source_lexer::{SourceToken, TokenKind, read_source_tokens};
use crate::value_rules::{ArithmeticOperator, ComparisonOperator, StepDirection};

/// The largest file nphp reads: 64 MiB.
pub const MAX_FILE_SIZE: u64 = 64 * 1024 * 1024;

/// How deep expressions, loops and includes may nest.
pub const MAX_NESTING_DEPTH: u32 = 1000;

/// How deep includes may nest (each is also a level of
/// [`MAX_NESTING_DEPTH`]).
pub const MAX_INCLUDE_DEPTH: usize = 64;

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
pub fn read_script_program(
    script_path: &Path,
    file_name: &str,
) -> Result<ScriptProgram, ScriptError> {
    let mut program_reader = ProgramReader::default();
    let source_bytes = read_file_bytes(script_path).map_err(|error_text| {
        ScriptError::create_error(ErrorKind::FileProblem, error_text, file_name, 0)
    })?;
    program_reader.load_file(script_path, file_name, &source_bytes)?;
    Ok(ScriptProgram {
        file_items: program_reader
            .file_items
            .into_iter()
            .map(|file_item| file_item.expect("every file is read before the program is"))
            .collect(),
        variable_names: program_reader.variable_names,
    })
}

/// Reads the script in `source_bytes` alone, for tests.
#[cfg(test)]
pub fn read_script_source(
    source_bytes: &[u8],
    file_name: &str,
) -> Result<ScriptProgram, ScriptError> {
    let mut program_reader = ProgramReader::default();
    program_reader.load_file(Path::new(file_name), file_name, source_bytes)?;
    Ok(ScriptProgram {
        file_items: program_reader.file_items.into_iter().flatten().collect(),
        variable_names: program_reader.variable_names,
    })
}

#[derive(Default)]
struct ProgramReader {
    /// The files, by index; `None` while a file is being read.
    file_items: Vec<Option<ScriptFile>>,
    variable_names: Vec<String>,
    variable_slot_map: HashMap<String, usize>,
    /// Each file read so far, by path.
    file_index_map: HashMap<PathBuf, usize>,
    /// The files being read, the script first: an include of one of them
    /// would never end.
    reading_path_items: Vec<PathBuf>,
}

impl ProgramReader {
    /// Reads one file and the files it includes; gives its index.
    fn load_file(
        &mut self,
        file_path: &Path,
        file_name: &str,
        source_bytes: &[u8],
    ) -> Result<usize, ScriptError> {
        let token_items = read_source_tokens(source_bytes, file_name)?;
        let file_index = self.file_items.len();
        self.file_items.push(None);
        self.file_index_map
            .insert(file_path.to_path_buf(), file_index);
        self.reading_path_items.push(file_path.to_path_buf());
        let mut file_parser = FileParser {
            token_items,
            token_offset: 0,
            file_path,
            file_name,
            nesting_depth: self.reading_path_items.len() as u32,
            program_reader: self,
        };
        let statement_list = file_parser.parse_statement_list(false)?;
        self.reading_path_items.pop();
        self.file_items[file_index] = Some(ScriptFile {
            file_name: file_name.to_string(),
            statement_list,
        });
        Ok(file_index)
    }

    fn find_variable_slot(&mut self, variable_name: &str) -> usize {
        if let Some(&variable_slot) = self.variable_slot_map.get(variable_name) {
            return variable_slot;
        }
        let variable_slot = self.variable_names.len();
        self.variable_names.push(variable_name.to_string());
        self.variable_slot_map
            .insert(variable_name.to_string(), variable_slot);
        variable_slot
    }
}

struct FileParser<'reader> {
    token_items: Vec<SourceToken>,
    token_offset: usize,
    file_path: &'reader Path,
    file_name: &'reader str,
    /// How deep the parser is in nested expressions, loops and includes.
    nesting_depth: u32,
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
        let error_message = if PHP_KEYWORD_ITEMS.contains(&lower_name.as_str()) {
            format!("the keyword \"{name_word}\"")
        } else if self.peek_next_token().token_kind == TokenKind::PunctuationMark("(") {
            format!("the function \"{name_word}()\" (only rand() is)")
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
            TokenKind::NameWord(name_word) if name_word.eq_ignore_ascii_case("while") => {
                self.take_token();
                self.enter_nesting(source_token.line_number)?;
                let condition_value = self.parse_condition()?;
                let body_list = self.parse_block("while")?;
                self.leave_nesting();
                Ok(vec![ScriptStatement::WhileLoop {
                    condition_value,
                    body_list,
                }])
            }
            _ => {
                let script_expression = self.parse_expression()?;
                self.expect_statement_end()?;
                Ok(vec![ScriptStatement::EvaluateExpression(script_expression)])
            }
        }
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
            return self.parse_statement_list(true);
        }
        let error_message = if self.peek_token().token_kind == TokenKind::UnknownOperator(":") {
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
        let body_list = if self.is_mark_next("{") {
            self.take_token();
            self.parse_statement_list(true)?
        } else {
            self.parse_statement()?
        };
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

    /// An expression: `$name = <expression>`, or an addition.
    fn parse_expression(&mut self) -> Result<ScriptExpression, ScriptError> {
        let line_number = self.peek_token().line_number;
        self.enter_nesting(line_number)?;
        let script_expression =
            if matches!(self.peek_token().token_kind, TokenKind::VariableName(_))
                && self.peek_next_token().token_kind == TokenKind::PunctuationMark("=")
            {
                let TokenKind::VariableName(variable_name) = self.take_token().token_kind else {
                    unreachable!("checked just above");
                };
                self.take_token();
                let variable_slot = self.program_reader.find_variable_slot(&variable_name);
                let assigned_value = self.parse_expression()?;
                ScriptExpression::AssignVariable {
                    variable_slot,
                    assigned_value: Box::new(assigned_value),
                }
            } else {
                self.parse_binary(OR_LEVEL)?
            };
        self.leave_nesting();
        Ok(script_expression)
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
            // `a < b < c` and `a == b == c` are syntax errors in PHP.
            if matches!(binary_operator, BinaryOperator::ComparisonOperation(_))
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
            "!=" => comparison_sign(ComparisonOperator::NotEqual, EQUALITY_LEVEL),
            "===" => comparison_sign(ComparisonOperator::IsIdentical, EQUALITY_LEVEL),
            "!==" => comparison_sign(ComparisonOperator::NotIdentical, EQUALITY_LEVEL),
            "<" => comparison_sign(ComparisonOperator::IsLess, ORDER_LEVEL),
            "<=" => comparison_sign(ComparisonOperator::IsLessOrEqual, ORDER_LEVEL),
            ">" => comparison_sign(ComparisonOperator::IsGreater, ORDER_LEVEL),
            ">=" => comparison_sign(ComparisonOperator::IsGreaterOrEqual, ORDER_LEVEL),
            "." => Some((BinaryOperator::JoinMark, JOIN_LEVEL)),
            "+" => arithmetic_sign(ArithmeticOperator::AddOperator, ADDITION_LEVEL),
            "-" => arithmetic_sign(ArithmeticOperator::SubtractOperator, ADDITION_LEVEL),
            "*" => arithmetic_sign(ArithmeticOperator::MultiplyOperator, MULTIPLICATION_LEVEL),
            "/" => arithmetic_sign(ArithmeticOperator::DivideOperator, MULTIPLICATION_LEVEL),
            "%" => arithmetic_sign(ArithmeticOperator::ModuloOperator, MULTIPLICATION_LEVEL),
            _ => None,
        }
    }

    /// `-<value>` (PHP's `<value> * -1`), or a value.
    fn parse_unary(&mut self) -> Result<ScriptExpression, ScriptError> {
        if self.is_mark_next("!") {
            let not_line = self.take_token().line_number;
            self.enter_nesting(not_line)?;
            let negated_value = self.parse_unary()?;
            self.leave_nesting();
            return Ok(ScriptExpression::NotValue(Box::new(negated_value)));
        }
        if !self.is_mark_next("-") {
            return self.parse_postfix();
        }
        let minus_line = self.take_token().line_number;
        self.enter_nesting(minus_line)?;
        let negated_value = self.parse_unary()?;
        self.leave_nesting();
        Ok(ScriptExpression::ArithmeticValue {
            arithmetic_operator: ArithmeticOperator::MultiplyOperator,
            left_value: Box::new(negated_value),
            right_value: Box::new(ScriptExpression::ConstantValue(
                ScriptConstant::IntegerNumber(-1),
            )),
            line_number: minus_line,
        })
    }

    /// A value, and `++` or `--` after a variable.
    fn parse_postfix(&mut self) -> Result<ScriptExpression, ScriptError> {
        let primary_value = self.parse_primary()?;
        let step_direction = if self.is_mark_next("++") {
            StepDirection::StepUp
        } else if self.is_mark_next("--") {
            StepDirection::StepDown
        } else {
            return Ok(primary_value);
        };
        let step_token = self.take_token();
        match primary_value {
            ScriptExpression::VariableRead {
                variable_slot,
                line_number,
            } => Ok(ScriptExpression::StepVariable {
                variable_slot,
                step_direction,
                line_number,
            }),
            _ => Err(self.create_error(
                ErrorKind::SyntaxMistake,
                format!(
                    "unexpected {} after something that is not a variable",
                    describe_token(&step_token.token_kind)
                ),
                step_token.line_number,
            )),
        }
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
            TokenKind::VariableName(variable_name) => Ok(ScriptExpression::VariableRead {
                variable_slot: self.program_reader.find_variable_slot(&variable_name),
                line_number,
            }),
            TokenKind::PunctuationMark("(") => {
                let inner_value = self.parse_expression()?;
                self.expect_mark(")")?;
                Ok(inner_value)
            }
            TokenKind::PunctuationMark(step_mark @ ("++" | "--")) => Err(self.create_error(
                ErrorKind::NotSupported,
                format!("\"{step_mark}\" before a variable (only after one)"),
                line_number,
            )),
            TokenKind::PunctuationMark("+") => Err(self.create_error(
                ErrorKind::NotSupported,
                "\"+\" before a value".to_string(),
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
            TokenKind::NameWord(name_word) if name_word.eq_ignore_ascii_case("include") => {
                self.parse_include(line_number)
            }
            _ => {
                // Put it back, to name it with the next token in view.
                self.token_offset = start_offset;
                Err(self.create_unexpected_error(&source_token, "a value"))
            }
        }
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
        // PHP names the line of the call's `)` for a wrong argument.
        let line_number = self.peek_token().line_number;
        self.expect_mark(")")?;
        Ok(ScriptExpression::RandomNumber {
            minimum_value: Box::new(minimum_value),
            maximum_value: Box::new(maximum_value),
            line_number,
        })
    }

    /// After `include`: `('name')` or `'name'`. The file is read now, so
    /// that it is checked before anything runs.
    fn parse_include(&mut self, line_number: u32) -> Result<ScriptExpression, ScriptError> {
        let has_parenthesis = self.is_mark_next("(");
        if has_parenthesis {
            self.take_token();
        }
        let TokenKind::QuotedString(name_bytes) = self.peek_token().token_kind.clone() else {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                "include() of anything but a file name in quotes".to_string(),
                line_number,
            ));
        };
        self.take_token();
        if has_parenthesis {
            self.expect_mark(")")?;
        }
        // PHP reads `include ('a') + 1` as the include of `('a') + 1`.
        if self.peek_binary_operator().is_some() {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                "include() of anything but a file name in quotes".to_string(),
                line_number,
            ));
        }
        let include_name = String::from_utf8_lossy(&name_bytes).into_owned();
        let is_plain_name = !include_name.is_empty()
            && include_name != "."
            && include_name != ".."
            && !include_name.contains(['/', '\0'])
            && include_name.as_bytes() == name_bytes.as_slice();
        if !is_plain_name {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                format!(
                    "include() of \"{}\" (only a file name in the same folder is)",
                    include_name.escape_debug()
                ),
                line_number,
            ));
        }
        let include_path = self
            .file_path
            .parent()
            .unwrap_or_else(|| Path::new(""))
            .join(&include_name);
        if self
            .program_reader
            .reading_path_items
            .contains(&include_path)
        {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                format!("include() of \"{include_name}\", which is already being included (an include that never ends)"),
                line_number,
            ));
        }
        if let Some(&file_index) = self.program_reader.file_index_map.get(&include_path) {
            return Ok(ScriptExpression::IncludeFile { file_index });
        }
        if self.program_reader.reading_path_items.len() >= MAX_INCLUDE_DEPTH {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                format!("includes nested deeper than {MAX_INCLUDE_DEPTH} files"),
                line_number,
            ));
        }
        let source_bytes = read_file_bytes(&include_path).map_err(|error_text| {
            self.create_error(
                ErrorKind::FileProblem,
                format!("include(\"{include_name}\"): {error_text}"),
                line_number,
            )
        })?;
        let include_file_name = match self.file_name.rfind('/') {
            Some(slash_offset) => format!("{}/{include_name}", &self.file_name[..slash_offset]),
            None => include_name.clone(),
        };
        self.enter_nesting(line_number)?;
        let file_index =
            self.program_reader
                .load_file(&include_path, &include_file_name, &source_bytes)?;
        self.leave_nesting();
        Ok(ScriptExpression::IncludeFile { file_index })
    }
}

/// How tightly operators bind: `+` and `-`, then `*`, `/` and `%`.
/// How tightly each operator binds, as in PHP 8: `||`, then `&&`, then
/// `==` and the like, then `<` and the like, then `.` (below `+` and `-`).
const OR_LEVEL: u8 = 1;
const AND_LEVEL: u8 = 2;
const EQUALITY_LEVEL: u8 = 3;
const ORDER_LEVEL: u8 = 4;
const JOIN_LEVEL: u8 = 5;
const ADDITION_LEVEL: u8 = 6;
const MULTIPLICATION_LEVEL: u8 = 7;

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
        TokenKind::QuotedString(_) => "a string in quotes".to_string(),
        TokenKind::PunctuationMark(mark_text) => format!("\"{mark_text}\""),
        TokenKind::UnknownOperator(operator_text) => format!("\"{operator_text}\""),
        TokenKind::FileEnd => "end of file".to_string(),
    }
}

/// A file's bytes, refusing one over [`MAX_FILE_SIZE`]; the error is the
/// reason, for a message.
fn read_file_bytes(file_path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let source_file = std::fs::File::open(file_path).map_err(describe_io_error)?;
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

fn describe_io_error(io_error: std::io::Error) -> String {
    match io_error.kind() {
        std::io::ErrorKind::NotFound => "no such file".to_string(),
        std::io::ErrorKind::PermissionDenied => "permission denied".to_string(),
        std::io::ErrorKind::IsADirectory => "it is a folder".to_string(),
        _ => io_error.to_string(),
    }
}

#[cfg(test)]
mod script_reader_tests {
    use super::read_script_source;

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
