//! The output of code from `eval` in a compiled program, which the
//! program's own routine writes.

/// The output can't be written: never given, since the program's routine
/// stops it when writing fails.
#[derive(Debug)]
pub struct OutputError;
