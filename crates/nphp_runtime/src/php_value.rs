//! A PHP value.

use crate::php_array::PhpArray;
use crate::php_object::ObjectHandle;
use crate::php_reference::PhpReference;
use crate::php_resource::ResourceHandle;
use crate::php_string::PhpString;

/// Any PHP value, as stored in a variable, an array element or an object
/// property.
///
/// Cloning is cheap for every kind: strings, arrays and objects are shared
/// by reference counting. Strings and arrays are copied only when a shared
/// one is changed (copy-on-write); objects are never copied (PHP objects
/// are handles: `$b = $a` makes both refer to the same object).
///
/// [`PhpValue::Reference`] appears only where PHP allows references: in a
/// variable, an array element or a property that was bound with `&`. A
/// reference never holds another reference.
#[derive(Debug, Clone, Default)]
pub enum PhpValue {
    #[default]
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(PhpString),
    Array(PhpArray),
    Object(ObjectHandle),
    Reference(PhpReference),
    /// A resource (an open file, a stream context, ...).
    Resource(ResourceHandle),
    /// A typed property that has no value yet (php-src's `IS_UNDEF` in a
    /// property slot). It only ever appears in an object's property
    /// table, where it keeps the property's place.
    Uninitialized,
}

impl PhpValue {
    /// The value itself, looking through a reference. Cheap: it clones a
    /// handle, not the data.
    pub fn resolve_reference(&self) -> PhpValue {
        match self {
            PhpValue::Reference(php_reference) => php_reference.get_value(),
            other_value => other_value.clone(),
        }
    }

    /// Drops a copy the engine made for its own use, which PHP never makes
    /// (php-src's `zval_ptr_dtor_nogc`): when other copies stay, the value
    /// doesn't become a possible root of the cycle collector. The last
    /// copy is freed as usual.
    pub fn drop_engine_copy(self) {
        match self {
            PhpValue::Array(php_array) => php_array.drop_engine_copy(),
            PhpValue::Object(object_handle) => object_handle.drop_engine_copy(),
            PhpValue::Reference(php_reference) => php_reference.drop_engine_copy(),
            other_value => drop(other_value),
        }
    }

    /// The value itself, looking through a reference, from a copy the
    /// engine made for itself (dropped as [`Self::drop_engine_copy`]
    /// does).
    pub fn into_resolved_value(self) -> PhpValue {
        match self {
            PhpValue::Reference(php_reference) => {
                let plain_value = php_reference.get_value();
                php_reference.drop_engine_copy();
                plain_value
            }
            plain_value => plain_value,
        }
    }

    pub fn is_reference(&self) -> bool {
        matches!(self, PhpValue::Reference(_))
    }

    /// The type name `gettype()`-style messages use in PHP 8: "null",
    /// "bool", "int", "float", "string", "array", or the class name.
    pub fn get_type_name(&self) -> String {
        match self {
            PhpValue::Null | PhpValue::Uninitialized => "null".to_string(),
            PhpValue::Bool(_) => "bool".to_string(),
            PhpValue::Int(_) => "int".to_string(),
            PhpValue::Float(_) => "float".to_string(),
            PhpValue::String(_) => "string".to_string(),
            PhpValue::Array(_) => "array".to_string(),
            PhpValue::Object(object_handle) => object_handle.get_display_class_name(),
            PhpValue::Resource(_) => "resource".to_string(),
            PhpValue::Reference(php_reference) => php_reference.get_value().get_type_name(),
        }
    }
}

/// A copy of a value the engine holds for a moment, dropped with
/// [`PhpValue::drop_engine_copy`] when it goes.
pub struct EngineCopy {
    copied_value: PhpValue,
}

impl EngineCopy {
    pub fn create_copy(copied_value: PhpValue) -> Self {
        Self { copied_value }
    }

    pub fn get_value(&self) -> &PhpValue {
        &self.copied_value
    }
}

impl Drop for EngineCopy {
    fn drop(&mut self) {
        std::mem::take(&mut self.copied_value).drop_engine_copy();
    }
}

impl From<bool> for PhpValue {
    fn from(bool_value: bool) -> Self {
        PhpValue::Bool(bool_value)
    }
}

impl From<i64> for PhpValue {
    fn from(int_value: i64) -> Self {
        PhpValue::Int(int_value)
    }
}

impl From<f64> for PhpValue {
    fn from(float_value: f64) -> Self {
        PhpValue::Float(float_value)
    }
}

impl From<&str> for PhpValue {
    fn from(text_slice: &str) -> Self {
        PhpValue::String(PhpString::from(text_slice))
    }
}

impl From<PhpString> for PhpValue {
    fn from(string_value: PhpString) -> Self {
        PhpValue::String(string_value)
    }
}

impl From<PhpArray> for PhpValue {
    fn from(array_value: PhpArray) -> Self {
        PhpValue::Array(array_value)
    }
}
