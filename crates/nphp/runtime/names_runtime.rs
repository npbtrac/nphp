//! The runtime's piece for names known only while the script runs:
//! routines written in Rust with no standard library, which `build.rs`
//! compiles and links at [`native_layout::NAMES_RUNTIME_ADDRESS`]. Only a
//! program whose script finds variables or functions by name carries
//! it, so every other program stays as small as it was.
//!
//! - [`variable_names`]: `$$name` and `${...}`;
//! - [`function_names`]: `$name(...)`, `call_user_func`,
//!   `function_exists`, `is_callable`, `func_num_args`, `func_get_arg`.

#![no_std]

#[path = "../src/native_layout.rs"]
#[allow(dead_code)]
mod native_layout;
#[path = "text_heap.rs"]
#[allow(dead_code)]
mod text_heap;
#[path = "../src/value_rules.rs"]
#[allow(dead_code)]
mod value_rules;
#[path = "value_cells.rs"]
#[allow(dead_code)]
mod value_cells;
#[path = "runtime_support.rs"]
mod runtime_support;
#[path = "variable_names.rs"]
mod variable_names;
#[path = "function_names.rs"]
mod function_names;
