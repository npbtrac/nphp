//! Why a script is refused or stops: one message for both modes, naming
//! the file and the line.

use alloc::string::{String, ToString};
use core::fmt;

/// What went wrong, which decides the message's label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// The script uses something that is not on the list of what nphp
    /// understands; it is refused before any of it runs.
    NotSupported,
    /// The script has a mistake in its syntax; refused the same way.
    SyntaxMistake,
    /// A file can't be read (the script, or a file it includes).
    FileProblem,
    /// The script breaks a rule PHP checks before it runs: a function
    /// declared twice, two parameters with one name.
    DeclarationMistake,
    /// The script stopped while it ran: an addition that overflows, or a
    /// variable read before it has a value.
    RunFailure,
}

/// An error with its place: `nphp: not supported: the operator "-" in
/// loop_sum.php on line 4`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptError {
    pub error_kind: ErrorKind,
    pub error_message: String,
    /// The file as nphp names it: the script as given on the command
    /// line, or an included file's path from there.
    pub file_name: String,
    /// Counted from 1; 0 when the error has no line (a file that can't
    /// be read).
    pub line_number: u32,
}

impl ScriptError {
    pub fn create_error(
        error_kind: ErrorKind,
        error_message: impl Into<String>,
        file_name: &str,
        line_number: u32,
    ) -> ScriptError {
        ScriptError {
            error_kind,
            error_message: error_message.into(),
            file_name: file_name.to_string(),
            line_number,
        }
    }

    /// The label before the message: `not supported`, `syntax error`, ...
    pub fn describe_kind(&self) -> &'static str {
        match self.error_kind {
            ErrorKind::NotSupported => "not supported",
            ErrorKind::SyntaxMistake => "syntax error",
            ErrorKind::FileProblem => "cannot read a file",
            ErrorKind::DeclarationMistake => "fatal error",
            ErrorKind::RunFailure => "error",
        }
    }
}

impl fmt::Display for ScriptError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "nphp: {}: {} in {}",
            self.describe_kind(),
            self.error_message,
            self.file_name
        )?;
        if self.line_number > 0 {
            write!(formatter, " on line {}", self.line_number)?;
        }
        Ok(())
    }
}
