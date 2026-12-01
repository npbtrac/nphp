//! The nphp compiler: turns a PHP syntax tree into bytecode that the VM
//! (`nphp_vm`) runs. See [`bytecode`] for the instruction set.

pub mod bytecode;
pub mod script_compiler;

pub use bytecode::{CompiledFunction, CompiledScript};
pub use script_compiler::{CompileError, compile_script};
