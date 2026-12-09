//! Interpreter mode: runs a [`ScriptProgram`] as PHP 8.5 would, writing
//! what it prints to `output_sink`.

use std::io::Write;

use crate::random_source::RandomSource;
use crate::script_error::{ErrorKind, ScriptError};
use crate::script_program::{ScriptExpression, ScriptProgram, ScriptStatement};

/// Why a run stopped early.
#[derive(Debug)]
pub enum RunStop {
    /// The script stopped with an error; what it printed before stays
    /// printed.
    ScriptFailure(ScriptError),
    /// The output can't be written (a closed pipe, a full disk).
    OutputFailure(std::io::Error),
}

/// Runs `script_program`, printing to `output_sink`.
pub fn run_script_program(
    script_program: &ScriptProgram,
    random_source: &mut RandomSource,
    output_sink: &mut dyn Write,
) -> Result<(), RunStop> {
    let mut script_interpreter = ScriptInterpreter {
        script_program,
        variable_values: vec![None; script_program.variable_names.len()],
        random_source,
        output_sink,
    };
    script_interpreter.run_file(0)
}

struct ScriptInterpreter<'run> {
    script_program: &'run ScriptProgram,
    /// Each variable's value, by slot; `None` before it has one.
    variable_values: Vec<Option<i64>>,
    random_source: &'run mut RandomSource,
    output_sink: &'run mut dyn Write,
}

impl ScriptInterpreter<'_> {
    fn run_file(&mut self, file_index: usize) -> Result<(), RunStop> {
        let script_program = self.script_program;
        let script_file = &script_program.file_items[file_index];
        self.run_statement_list(&script_file.statement_list, file_index)
    }

    fn run_statement_list(
        &mut self,
        statement_list: &[ScriptStatement],
        file_index: usize,
    ) -> Result<(), RunStop> {
        for script_statement in statement_list {
            self.run_statement(script_statement, file_index)?;
        }
        Ok(())
    }

    fn run_statement(
        &mut self,
        script_statement: &ScriptStatement,
        file_index: usize,
    ) -> Result<(), RunStop> {
        match script_statement {
            ScriptStatement::PrintText(text_bytes) => self.write_output(text_bytes),
            ScriptStatement::EchoValue(echo_value) => {
                let echo_number = self.evaluate_expression(echo_value, file_index)?;
                let mut number_buffer = create_number_buffer();
                let number_text = format_integer(echo_number, &mut number_buffer);
                self.write_output(number_text)
            }
            ScriptStatement::EvaluateExpression(script_expression) => {
                self.evaluate_expression(script_expression, file_index)?;
                Ok(())
            }
            ScriptStatement::ForLoop {
                start_expression,
                condition_left,
                condition_right,
                step_expression,
                body_list,
            } => {
                self.evaluate_expression(start_expression, file_index)?;
                loop {
                    let left_number = self.evaluate_expression(condition_left, file_index)?;
                    let right_number = self.evaluate_expression(condition_right, file_index)?;
                    if left_number >= right_number {
                        return Ok(());
                    }
                    self.run_statement_list(body_list, file_index)?;
                    self.evaluate_expression(step_expression, file_index)?;
                }
            }
        }
    }

    fn evaluate_expression(
        &mut self,
        script_expression: &ScriptExpression,
        file_index: usize,
    ) -> Result<i64, RunStop> {
        match script_expression {
            ScriptExpression::IntegerValue(integer_value) => Ok(*integer_value),
            ScriptExpression::VariableRead {
                variable_slot,
                line_number,
            } => self.read_variable(*variable_slot, file_index, *line_number),
            ScriptExpression::AssignVariable {
                variable_slot,
                assigned_value,
            } => {
                let assigned_number = self.evaluate_expression(assigned_value, file_index)?;
                self.variable_values[*variable_slot] = Some(assigned_number);
                Ok(assigned_number)
            }
            ScriptExpression::AddValues {
                left_value,
                right_value,
                line_number,
            } => {
                let left_number = self.evaluate_expression(left_value, file_index)?;
                let right_number = self.evaluate_expression(right_value, file_index)?;
                left_number.checked_add(right_number).ok_or_else(|| {
                    self.create_failure(
                        format!("the sum {left_number} + {right_number} is too large for a 64-bit whole number"),
                        file_index,
                        *line_number,
                    )
                })
            }
            ScriptExpression::IncrementVariable {
                variable_slot,
                line_number,
            } => {
                let old_number = self.read_variable(*variable_slot, file_index, *line_number)?;
                let new_number = old_number.checked_add(1).ok_or_else(|| {
                    self.create_failure(
                        format!(
                            "${}++ is too large for a 64-bit whole number",
                            self.script_program.variable_names[*variable_slot]
                        ),
                        file_index,
                        *line_number,
                    )
                })?;
                self.variable_values[*variable_slot] = Some(new_number);
                Ok(old_number)
            }
            ScriptExpression::RandomNumber {
                minimum_value,
                maximum_value,
            } => {
                let minimum_number = self.evaluate_expression(minimum_value, file_index)?;
                let maximum_number = self.evaluate_expression(maximum_value, file_index)?;
                Ok(self
                    .random_source
                    .pick_number(minimum_number, maximum_number))
            }
            ScriptExpression::IncludeFile {
                file_index: include_index,
            } => {
                self.run_file(*include_index)?;
                Ok(1)
            }
        }
    }

    fn read_variable(
        &self,
        variable_slot: usize,
        file_index: usize,
        line_number: u32,
    ) -> Result<i64, RunStop> {
        self.variable_values[variable_slot].ok_or_else(|| {
            self.create_failure(
                format!(
                    "the variable ${} is read before it has a value",
                    self.script_program.variable_names[variable_slot]
                ),
                file_index,
                line_number,
            )
        })
    }

    fn create_failure(
        &self,
        error_message: String,
        file_index: usize,
        line_number: u32,
    ) -> RunStop {
        RunStop::ScriptFailure(ScriptError::create_error(
            ErrorKind::RunFailure,
            error_message,
            &self.script_program.file_items[file_index].file_name,
            line_number,
        ))
    }

    fn write_output(&mut self, output_bytes: &[u8]) -> Result<(), RunStop> {
        self.output_sink
            .write_all(output_bytes)
            .map_err(RunStop::OutputFailure)
    }
}

/// Room for the longest 64-bit number, `-9223372036854775808`.
fn create_number_buffer() -> [u8; 20] {
    [0; 20]
}

/// Writes `integer_value` in decimal at the end of `number_buffer`.
fn format_integer(integer_value: i64, number_buffer: &mut [u8; 20]) -> &[u8] {
    let mut remaining_value = integer_value.unsigned_abs();
    let mut start_offset = number_buffer.len();
    loop {
        start_offset -= 1;
        number_buffer[start_offset] = b'0' + (remaining_value % 10) as u8;
        remaining_value /= 10;
        if remaining_value == 0 {
            break;
        }
    }
    if integer_value < 0 {
        start_offset -= 1;
        number_buffer[start_offset] = b'-';
    }
    &number_buffer[start_offset..]
}

#[cfg(test)]
mod script_interpreter_tests {
    use super::{RunStop, format_integer, run_script_program};
    use crate::random_source::RandomSource;
    use crate::script_reader::read_script_source;

    fn run_source_text(source_text: &str) -> Result<String, String> {
        let script_program = read_script_source(source_text.as_bytes(), "t.php")
            .map_err(|script_error| script_error.to_string())?;
        let mut output_bytes = Vec::new();
        let mut random_source = RandomSource::create_from_seed(1);
        match run_script_program(&script_program, &mut random_source, &mut output_bytes) {
            Ok(()) => Ok(String::from_utf8(output_bytes).expect("utf-8")),
            Err(RunStop::ScriptFailure(script_error)) => Err(script_error.to_string()),
            Err(RunStop::OutputFailure(io_error)) => Err(io_error.to_string()),
        }
    }

    #[test]
    fn formats_every_kind_of_number() {
        let mut number_buffer = [0; 20];
        for integer_value in [0, 7, -7, 10, 1234567890, i64::MAX, i64::MIN] {
            assert_eq!(
                format_integer(integer_value, &mut number_buffer),
                integer_value.to_string().as_bytes()
            );
        }
    }

    /// Each answer is what `php -n` 8.5.13 prints for the same script.
    #[test]
    fn runs_like_php() {
        assert_eq!(
            run_source_text(
                "A<?php echo 1 ?>\nB<?php\techo 2;?>\r\nC<?PHP ECHO 3;\nFOR ($i = 0; $i < 2; $i++) { Echo $i; }\n$j = 5; echo $j++; echo $j;\necho RAND(3, 3);\n$k = 7 ?>\nD<?php echo $k;"
            ),
            Ok("A1B2C301563D7".into())
        );
        assert_eq!(
            run_source_text("<?php $a = $b = 4; echo $a + $b + (1 + 2);"),
            Ok("11".into())
        );
        assert_eq!(
            run_source_text("<?php for ($i = 0; $i < 3; $i++) echo $i; echo $i;"),
            Ok("0123".into())
        );
        assert_eq!(
            run_source_text("<?php for ($i = 5; $i < 3; $i++) { echo $i; }"),
            Ok("".into())
        );
        assert_eq!(
            run_source_text("<?php for ($i = 0; $i < 2; $i++) { ?>x<?php }"),
            Ok("xx".into())
        );
        assert_eq!(
            run_source_text("<?php echo 9223372036854775807; echo -1 ;").unwrap_err(),
            "nphp: not supported: the operator \"-\" in t.php on line 1"
        );
    }

    #[test]
    fn stops_where_php_would_go_on() {
        assert_eq!(run_source_text("<?php\n$a = 9223372036854775807;\necho 1;\necho $a + 1;"), Err("nphp: error: the sum 9223372036854775807 + 1 is too large for a 64-bit whole number in t.php on line 4".into()));
        assert_eq!(
            run_source_text("<?php\n$a = 9223372036854775807; $a++;"),
            Err(
                "nphp: error: $a++ is too large for a 64-bit whole number in t.php on line 2"
                    .into()
            )
        );
        assert_eq!(
            run_source_text("<?php\n\necho $nope;"),
            Err(
                "nphp: error: the variable $nope is read before it has a value in t.php on line 3"
                    .into()
            )
        );
        assert_eq!(
            run_source_text("<?php $n++;"),
            Err(
                "nphp: error: the variable $n is read before it has a value in t.php on line 1"
                    .into()
            )
        );
    }
}
