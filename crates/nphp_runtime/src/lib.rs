//! The runtime of nphp: the data structures every PHP value lives in, and
//! PHP's rules for converting and comparing them.
//!
//! The design decisions are explained in plain words in
//! `dev-docs/06-runtime.md`. In short:
//!
//! - a [`PhpValue`] is null, bool, int, float, string, array, object or
//!   resource, or
//!   a [`PhpReference`] (`&$x`) to a shared cell holding one of those;
//! - strings are bytes ([`PhpString`]), not UTF-8;
//! - arrays ([`PhpArray`]) are ordered hash maps, copied only on the first
//!   write after being shared (copy-on-write), with a compact "packed" form
//!   for lists;
//! - memory is reference counted, so destructors run the moment the last
//!   reference goes away, as in PHP;
//! - everything is single-threaded: one request runs on one thread.

pub mod allocation_counter;
pub mod cycle_collector;
pub mod fast_hash;
pub mod float_format;
pub mod int_arithmetic;
pub mod numeric_string;
pub mod php_array;
pub mod php_object;
pub mod php_reference;
pub mod php_resource;
pub mod php_string;
pub mod php_value;
pub mod request_memory;
pub mod runtime_diagnostic;
pub mod value_comparison;
pub mod value_conversion;

pub use php_array::{ArrayKey, PhpArray};
pub use php_object::{LazyKind, LazyState, ObjectHandle};
pub use php_reference::PhpReference;
pub use php_resource::ResourceHandle;
pub use php_string::PhpString;
pub use php_value::PhpValue;
pub use runtime_diagnostic::{DiagnosticLevel, RuntimeDiagnostic};
pub use value_conversion::RuntimeSetting;
