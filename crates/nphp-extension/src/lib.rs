//! The interface between nphp and its extensions (epic 34, story 1): the
//! only thing an extension can name of nphp. `dev-docs/10-extensions.md`
//! says step by step how an extension is added.
//!
//! An extension is a crate with no standard library and no unsafe code,
//! which depends on this one alone. It describes what it adds to PHP
//! ([`Extension`]): functions, constants and settings, and what it keeps
//! for a request. nphp builds it twice, into itself for interpreter mode
//! and as a piece of compiled programs, and does from the descriptions
//! all that is the same for every function of PHP: the number of values,
//! their types and conversions, names, default values, errors.
//!
//! The same code runs in both modes, so an extension gives the same
//! output in both. It holds no value of nphp's but through
//! [`OwnedText`], [`OwnedArray`] and [`OwnedValue`], sees no string or
//! array but through [`ArgumentValue`] and [`ArrayReader`], and gets no
//! memory but from [`FunctionCall`], which counts it for `memory_limit`.
//!
//! `crates/nphp/extension_interface.txt` lists all that is offered here;
//! a test compares the two.

#![no_std]
#![deny(unsafe_op_in_unsafe_fn, missing_docs)]

mod argument_values;
mod function_call;
mod given_values;
mod item_descriptions;

/// nphp's side: what nphp calls and what it gives this crate. An
/// extension has no use for it: all of it is unsafe to use, and an
/// extension has no unsafe code.
#[doc(hidden)]
pub mod engine_side;

pub use argument_values::{ArgumentValue, ArrayKey, ArrayReader, ArrayWalk};
#[doc(hidden)]
pub use function_call::create_raw;
pub use function_call::{FunctionCall, LoadedExtension, MessageLevel, StopKind};
pub use given_values::{CallStop, FunctionResult, GivenValue, OwnedArray, OwnedText, OwnedValue};
pub use item_descriptions::{
    ConstantDescription, ConstantValue, DefaultValue, Extension, FunctionBody, FunctionDescription,
    ParameterDescription, SettingAccess, SettingDescription, SettingRule, ValueType,
};
