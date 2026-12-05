//! The nphp virtual machine: runs bytecode from `nphp_compiler` on the
//! values of `nphp_runtime`, with PHP's operators, warnings and errors.

pub mod builtin_registry;
pub mod element_access;
pub mod error_output;
pub mod execution_timer;
pub mod script_runner;
pub mod slow_trace;
pub mod unit_cache;
pub mod unit_check;
pub mod value_operation;

pub use error_output::VmSetting;
pub use script_runner::{RunOutcome, run_script, run_script_with_file_access};
