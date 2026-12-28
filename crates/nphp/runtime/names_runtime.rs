//! The runtime's piece for names known only while the script runs:
//! routines written in Rust with no standard library, which `build.rs`
//! compiles and links at [`native_layout::NAMES_RUNTIME_ADDRESS`]. Only a
//! program whose script finds variables, functions or constants by name carries
//! it, so every other program stays as small as it was.
//!
//! - [`variable_names`]: `$$name` and `${...}`;
//! - [`function_names`]: `$name(...)`, `call_user_func`,
//!   `function_exists`, `is_callable`, `func_num_args`, `func_get_arg`;
//! - [`named_arguments`]: `name(size: 1)`, for a function found by name;
//! - [`constant_names`]: `define`, `defined`, `constant`, and a constant
//!   read by its name.

#![no_std]

#[path = "../src/name_lists.rs"]
#[allow(dead_code)]
mod name_lists;
#[path = "../src/native_layout.rs"]
#[allow(dead_code)]
mod native_layout;
#[path = "text_heap.rs"]
#[allow(dead_code)]
mod text_heap;
#[path = "../src/value_rules.rs"]
#[allow(dead_code)]
mod value_rules;
#[path = "../src/value_types.rs"]
#[allow(dead_code)]
mod value_types;
#[path = "../src/script_clock.rs"]
#[allow(dead_code)]
mod script_clock;
#[path = "../src/script_memory.rs"]
#[allow(dead_code)]
mod script_memory;
#[path = "../src/php_messages.rs"]
#[allow(dead_code)]
mod php_messages;
#[path = "../src/php_settings.rs"]
#[allow(dead_code)]
mod php_settings;
#[path = "extension_links.rs"]
#[allow(dead_code)]
mod extension_links;
#[path = "program_settings.rs"]
#[allow(dead_code)]
mod program_settings;
#[path = "site_places.rs"]
#[allow(dead_code)]
mod site_places;
#[path = "error_handlers.rs"]
#[allow(dead_code)]
mod error_handlers;
#[path = "../src/array_blocks.rs"]
#[allow(dead_code)]
mod array_blocks;
#[path = "../src/closure_blocks.rs"]
#[allow(dead_code)]
mod closure_blocks;
#[path = "../src/item_scans.rs"]
#[allow(dead_code)]
mod item_scans;
#[path = "../src/reference_blocks.rs"]
#[allow(dead_code)]
mod reference_blocks;
#[path = "../src/walk_records.rs"]
#[allow(dead_code)]
mod walk_records;
#[path = "../src/scope_rules.rs"]
#[allow(dead_code)]
mod scope_rules;
#[path = "included_files.rs"]
#[allow(dead_code)]
mod included_files;
#[path = "../src/array_paths.rs"]
#[allow(dead_code)]
mod array_paths;
#[path = "array_items.rs"]
#[allow(dead_code)]
mod array_items;
#[path = "pointer_uses.rs"]
mod pointer_uses;
#[path = "../src/key_texts.rs"]
#[allow(dead_code)]
mod key_texts;
#[path = "../src/name_hasher.rs"]
#[allow(dead_code)]
mod name_hasher;
#[path = "named_calls.rs"]
#[allow(dead_code)]
mod named_calls;
#[path = "value_cells.rs"]
#[allow(dead_code)]
mod value_cells;
#[path = "runtime_support.rs"]
mod runtime_support;
#[path = "variable_names.rs"]
mod variable_names;
#[path = "scope_uses.rs"]
mod scope_uses;
#[path = "closure_calls.rs"]
#[allow(dead_code)]
mod closure_calls;
#[path = "function_names.rs"]
mod function_names;
#[path = "named_arguments.rs"]
mod named_arguments;
#[path = "constant_names.rs"]
mod constant_names;
