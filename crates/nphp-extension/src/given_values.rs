//! The values a function makes and gives back.

use crate::argument_values::ArgumentValue;
use crate::engine_side::{self, RawValue};

/// What a function gives: a value, or the end of the script.
pub type FunctionResult = Result<GivenValue, CallStop>;

/// The script stops with the error a [`crate::FunctionCall`] was told
/// of: only its functions make one.
pub struct CallStop {
    /// nphp's own.
    pub(crate) stop_number: u64,
}

impl CallStop {
    /// The end nphp knows by this number.
    ///
    /// # Safety
    /// nphp keeps what the number stands for.
    #[doc(hidden)]
    pub unsafe fn from_number(stop_number: u64) -> CallStop {
        CallStop { stop_number }
    }

    /// nphp's number of it.
    #[doc(hidden)]
    pub fn find_number(&self) -> u64 {
        self.stop_number
    }
}

/// A value a function gives back, or puts in an array.
pub enum GivenValue {
    /// `null`.
    NullValue,
    /// `true` or `false`.
    BooleanValue(bool),
    /// A whole number.
    IntegerNumber(i64),
    /// A float.
    FloatNumber(f64),
    /// A string, an array, or a value kept.
    HeldValue(OwnedValue),
}

impl From<bool> for GivenValue {
    #[inline(always)]
    fn from(boolean_value: bool) -> GivenValue {
        GivenValue::BooleanValue(boolean_value)
    }
}

impl From<i64> for GivenValue {
    #[inline(always)]
    fn from(integer_value: i64) -> GivenValue {
        GivenValue::IntegerNumber(integer_value)
    }
}

impl From<f64> for GivenValue {
    #[inline(always)]
    fn from(float_value: f64) -> GivenValue {
        GivenValue::FloatNumber(float_value)
    }
}

impl From<OwnedText> for GivenValue {
    #[inline(always)]
    fn from(owned_text: OwnedText) -> GivenValue {
        GivenValue::HeldValue(owned_text.0)
    }
}

impl From<OwnedArray> for GivenValue {
    #[inline(always)]
    fn from(owned_array: OwnedArray) -> GivenValue {
        GivenValue::HeldValue(owned_array.0)
    }
}

impl From<OwnedValue> for GivenValue {
    #[inline(always)]
    fn from(owned_value: OwnedValue) -> GivenValue {
        GivenValue::HeldValue(owned_value)
    }
}

/// A use of one of nphp's values: a string and an array are shared, not
/// copied, and freed with their last use.
#[repr(transparent)]
pub struct OwnedValue(RawValue);

impl OwnedValue {
    /// The use of a value nphp hands over.
    ///
    /// # Safety
    /// It is one use of a value of nphp's, whose release is now this
    /// one's.
    #[doc(hidden)]
    #[inline(always)]
    pub unsafe fn from_raw(raw_value: RawValue) -> OwnedValue {
        OwnedValue(raw_value)
    }

    /// The use of the value, handed back to nphp.
    #[doc(hidden)]
    #[inline(always)]
    pub fn into_raw(self) -> RawValue {
        // Safety: the bytes are read once; `self` is forgotten.
        let raw_value = unsafe { core::ptr::read(&self.0) };
        core::mem::forget(self);
        raw_value
    }

    pub(crate) fn find_raw_mut(&mut self) -> &mut RawValue {
        &mut self.0
    }

    /// The value, to look at.
    #[inline]
    pub fn view_value(&self) -> ArgumentValue<'_> {
        // Safety: the use keeps the value alive.
        unsafe { engine_side::nphp_host_view_value(&self.0) }
    }
}

impl Clone for OwnedValue {
    /// One use more: nothing is copied.
    fn clone(&self) -> OwnedValue {
        // Safety: the use keeps the value alive.
        OwnedValue(unsafe { engine_side::nphp_host_share_value(&self.0) })
    }
}

impl Drop for OwnedValue {
    #[inline]
    fn drop(&mut self) {
        // Safety: the use ends here, once.
        unsafe { engine_side::nphp_host_release_value(&mut self.0) };
    }
}

/// A string a function made ([`crate::FunctionCall::create_text`]).
#[derive(Clone)]
#[repr(transparent)]
pub struct OwnedText(pub(crate) OwnedValue);

impl OwnedText {
    /// Its bytes.
    #[inline]
    pub fn find_bytes(&self) -> &[u8] {
        match self.0.view_value() {
            ArgumentValue::TextBytes(text_bytes) => text_bytes,
            _ => &[],
        }
    }
}

/// An array a function made ([`crate::FunctionCall::create_array`]).
#[derive(Clone)]
#[repr(transparent)]
pub struct OwnedArray(pub(crate) OwnedValue);

impl OwnedArray {
    /// Its elements, to look at.
    #[inline]
    pub fn read_items(&self) -> crate::ArrayReader<'_> {
        match self.0.view_value() {
            ArgumentValue::ArrayItems(array_reader) => array_reader,
            // Safety: 0 is an empty array.
            _ => unsafe { crate::ArrayReader::from_address(0) },
        }
    }
}
