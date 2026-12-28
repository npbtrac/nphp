//! A call of a function of an extension, as the function sees it: its
//! values, and all that nphp does for it.

use core::fmt::Arguments;
use core::marker::PhantomData;
use core::ptr::NonNull;

use crate::argument_values::{ArgumentValue, ArrayKey, ArrayReader};
use crate::engine_side::{self, CallHost, RawValue};
use crate::given_values::{CallStop, GivenValue, OwnedArray, OwnedText, OwnedValue};

/// How serious a message is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MessageLevel {
    /// `Warning:`
    WarningMessage,
    /// `Notice:`
    NoticeMessage,
    /// `Deprecated:`
    DeprecatedMessage,
}

/// The class of the error a script stops with. (A script can't catch one
/// yet.)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StopKind {
    /// `Error`
    PlainError,
    /// `TypeError`
    TypeError,
    /// `ValueError`
    ValueError,
    /// `ArgumentCountError`
    ArgumentCountError,
}

/// An extension nphp has, for `get_loaded_extensions` and the like.
#[derive(Clone, Copy)]
pub struct LoadedExtension {
    /// Its name, as PHP writes it.
    pub extension_name: &'static str,
    /// Its functions that nphp has, in PHP's order.
    pub function_names: &'static [&'static str],
}

/// A call of a function, with what the extension keeps for the request.
///
/// The values are as the function's description says: converted, and a
/// value the call left out is its default. `read_text` and the like of a
/// parameter whose type doesn't say so is a mistake of the extension and
/// stops nphp.
pub struct FunctionCall<'call, RequestState: 'static> {
    /// One for each parameter but `...$values`.
    argument_items: &'call [ArgumentValue<'call>],
    call_host: CallHost,
    state_kind: PhantomData<RequestState>,
}

impl<'call, RequestState: Default + 'static> FunctionCall<'call, RequestState> {
    /// The most parameters a function has.
    pub const MOST_PARAMETERS: usize = 12;

    /// A call nphp runs.
    ///
    /// # Safety
    /// `argument_items` are as the function's description says; they and
    /// `call_host` stay as they are while the function runs.
    #[doc(hidden)]
    #[inline(always)]
    pub unsafe fn create_call(
        argument_items: &'call [ArgumentValue<'call>],
        call_host: CallHost,
    ) -> FunctionCall<'call, RequestState> {
        FunctionCall {
            argument_items,
            call_host,
            state_kind: PhantomData,
        }
    }

    /// The values of `...$values`.
    fn find_rest(&self) -> &'call [&'call RawValue] {
        // Safety: the call runs, and the values stay while it does.
        unsafe { engine_side::nphp_host_read_rest(self.call_host) }
    }

    /// How many values the call gave, `...$values` and those before a
    /// value given by name included.
    #[inline(always)]
    pub fn count_given(&self) -> usize {
        // Safety: the call runs.
        unsafe { engine_side::nphp_host_count_given(self.call_host) }
    }

    /// The value of a parameter, by its index from 0.
    #[inline(always)]
    pub fn read_argument(&self, argument_index: usize) -> ArgumentValue<'call> {
        self.argument_items[argument_index]
    }

    /// The bytes of a parameter that is a `string`.
    #[inline(always)]
    pub fn read_text(&self, argument_index: usize) -> &'call [u8] {
        match self.argument_items[argument_index] {
            ArgumentValue::TextBytes(text_bytes) => text_bytes,
            _ => refuse_reading(),
        }
    }

    /// The bytes of a parameter that is a `?string`.
    #[inline(always)]
    pub fn read_optional_text(&self, argument_index: usize) -> Option<&'call [u8]> {
        match self.argument_items[argument_index] {
            ArgumentValue::NullValue => None,
            _ => Some(self.read_text(argument_index)),
        }
    }

    /// The number of a parameter that is an `int`.
    #[inline(always)]
    pub fn read_integer(&self, argument_index: usize) -> i64 {
        match self.argument_items[argument_index] {
            ArgumentValue::IntegerNumber(integer_value) => integer_value,
            _ => refuse_reading(),
        }
    }

    /// The number of a parameter that is a `?int`.
    #[inline(always)]
    pub fn read_optional_integer(&self, argument_index: usize) -> Option<i64> {
        match self.argument_items[argument_index] {
            ArgumentValue::NullValue => None,
            _ => Some(self.read_integer(argument_index)),
        }
    }

    /// The number of a parameter that is a `float`.
    #[inline(always)]
    pub fn read_float(&self, argument_index: usize) -> f64 {
        match self.argument_items[argument_index] {
            ArgumentValue::FloatNumber(float_value) => float_value,
            _ => refuse_reading(),
        }
    }

    /// A parameter that is a `bool`.
    #[inline(always)]
    pub fn read_boolean(&self, argument_index: usize) -> bool {
        match self.argument_items[argument_index] {
            ArgumentValue::BooleanValue(boolean_value) => boolean_value,
            _ => refuse_reading(),
        }
    }

    /// The elements of a parameter that is an `array`.
    #[inline(always)]
    pub fn read_array(&self, argument_index: usize) -> ArrayReader<'call> {
        match self.argument_items[argument_index] {
            ArgumentValue::ArrayItems(array_reader) => array_reader,
            _ => refuse_reading(),
        }
    }

    /// How many values `...$values` has.
    #[inline(always)]
    pub fn count_rest(&self) -> usize {
        self.find_rest().len()
    }

    /// A value of `...$values`, by its index there from 0; `null` past
    /// the last.
    #[inline]
    pub fn read_rest(&self, rest_index: usize) -> ArgumentValue<'call> {
        match self.find_rest().get(rest_index) {
            // Safety: the value stays as it is while the function runs.
            Some(raw_value) => unsafe { engine_side::nphp_host_view_value(raw_value) },
            None => ArgumentValue::NullValue,
        }
    }

    /// The value of a parameter to give back or to keep: one use more, no
    /// copy. (A default value is made again.)
    pub fn share_argument(&mut self, argument_index: usize) -> GivenValue {
        match self.argument_items[argument_index] {
            ArgumentValue::NullValue => GivenValue::NullValue,
            ArgumentValue::BooleanValue(boolean_value) => GivenValue::BooleanValue(boolean_value),
            ArgumentValue::IntegerNumber(integer_value) => GivenValue::IntegerNumber(integer_value),
            ArgumentValue::FloatNumber(float_value) => GivenValue::FloatNumber(float_value),
            ArgumentValue::TextBytes(_)
            | ArgumentValue::ArrayItems(_)
            | ArgumentValue::ClosureItem => {
                // Safety: a string, an array or a closure of the call that runs.
                GivenValue::HeldValue(unsafe {
                    OwnedValue::from_raw(engine_side::nphp_host_share_argument(
                        self.call_host,
                        argument_index,
                    ))
                })
            }
        }
    }

    /// A value of `...$values` to give back or to keep.
    pub fn share_rest(&mut self, rest_index: usize) -> GivenValue {
        match self.find_rest().get(rest_index) {
            // Safety: the value is alive while the function runs.
            Some(raw_value) => GivenValue::HeldValue(unsafe {
                OwnedValue::from_raw(engine_side::nphp_host_share_value(raw_value))
            }),
            None => GivenValue::NullValue,
        }
    }

    /// A string of these bytes.
    #[inline]
    pub fn create_text(&mut self, text_bytes: &[u8]) -> Result<OwnedText, CallStop> {
        self.create_filled_text(text_bytes.len(), |new_bytes| {
            new_bytes.copy_from_slice(text_bytes);
            text_bytes.len()
        })
    }

    /// A string of at most `most_length` bytes: `fill_bytes` writes them
    /// in the string's own memory, zeros or anything before, and gives how
    /// many there are.
    #[inline]
    pub fn create_filled_text(
        &mut self,
        most_length: usize,
        mut fill_bytes: impl FnMut(&mut [u8]) -> usize,
    ) -> Result<OwnedText, CallStop> {
        // Safety: a plain call; the string is this one's to release.
        let created_text = unsafe {
            engine_side::nphp_host_create_text(most_length, &mut fill_bytes)
                .map(|raw_value| OwnedText(OwnedValue::from_raw(raw_value)))
        };
        created_text.ok_or_else(|| self.stop_memory())
    }

    /// Adds bytes to a string: in its place when this is its only use and
    /// there is room, so many small additions are fast.
    pub fn append_text(
        &mut self,
        owned_text: &mut OwnedText,
        added_bytes: &[u8],
    ) -> Result<(), CallStop> {
        // Safety: the string is alive.
        if unsafe { engine_side::nphp_host_append_text(owned_text.0.find_raw_mut(), added_bytes) } {
            Ok(())
        } else {
            Err(self.stop_memory())
        }
    }

    /// An array with no element, and room for `room_count` with the keys
    /// 0, 1, 2 ...
    pub fn create_array(&mut self, room_count: usize) -> Result<OwnedArray, CallStop> {
        // Safety: a plain call; the array is this one's to release.
        let created_array = unsafe {
            engine_side::nphp_host_create_array(room_count)
                .map(|raw_value| OwnedArray(OwnedValue::from_raw(raw_value)))
        };
        created_array.ok_or_else(|| self.stop_memory())
    }

    /// `$array[] = value`.
    pub fn append_item(
        &mut self,
        owned_array: &mut OwnedArray,
        item_value: impl Into<GivenValue>,
    ) -> Result<(), CallStop> {
        self.write_item(owned_array, None, item_value.into())
    }

    /// `$array[key] = value`.
    pub fn set_item(
        &mut self,
        owned_array: &mut OwnedArray,
        array_key: ArrayKey<'_>,
        item_value: impl Into<GivenValue>,
    ) -> Result<(), CallStop> {
        self.write_item(owned_array, Some(array_key), item_value.into())
    }

    fn write_item(
        &mut self,
        owned_array: &mut OwnedArray,
        array_key: Option<ArrayKey<'_>>,
        item_value: GivenValue,
    ) -> Result<(), CallStop> {
        let raw_item = create_raw(item_value);
        // Safety: the array and the item are alive; the item's use is
        // handed over.
        let is_set = unsafe {
            engine_side::nphp_host_set_item(owned_array.0.find_raw_mut(), array_key, raw_item)
        };
        if is_set {
            Ok(())
        } else {
            Err(self.stop_memory())
        }
    }

    /// A message of PHP's with the function's name before it, as most are:
    /// `Warning: name(): <text> in <file> on line <number>`.
    #[cold]
    pub fn give_message(&mut self, message_level: MessageLevel, message_text: Arguments<'_>) {
        // Safety: the call runs.
        unsafe {
            engine_side::nphp_host_keep_message(self.call_host, message_level, true, message_text);
        }
    }

    /// A message of PHP's that doesn't name the function.
    #[cold]
    pub fn give_bare_message(&mut self, message_level: MessageLevel, message_text: Arguments<'_>) {
        // Safety: the call runs.
        unsafe {
            engine_side::nphp_host_keep_message(self.call_host, message_level, false, message_text);
        }
    }

    /// The script stops with PHP's error about a value:
    /// `ValueError: name(): Argument #2 ($size) <text>`.
    #[cold]
    pub fn refuse_argument(
        &mut self,
        stop_kind: StopKind,
        argument_index: usize,
        message_text: Arguments<'_>,
    ) -> CallStop {
        self.stop_call(stop_kind, Some(argument_index), message_text)
    }

    /// The script stops with an error of PHP's, whose whole text this is.
    #[cold]
    pub fn throw_error(&mut self, stop_kind: StopKind, message_text: Arguments<'_>) -> CallStop {
        self.stop_call(stop_kind, None, message_text)
    }

    fn stop_call(
        &mut self,
        stop_kind: StopKind,
        argument_index: Option<usize>,
        message_text: Arguments<'_>,
    ) -> CallStop {
        CallStop {
            // Safety: the call runs.
            stop_number: unsafe {
                engine_side::nphp_host_stop_call(
                    self.call_host,
                    stop_kind,
                    argument_index,
                    message_text,
                )
            },
        }
    }

    #[cold]
    #[inline(never)]
    fn stop_memory(&mut self) -> CallStop {
        CallStop {
            // Safety: the call runs.
            stop_number: unsafe { engine_side::nphp_host_stop_memory(self.call_host) },
        }
    }

    /// What the extension keeps for this request: made the first time,
    /// in memory `memory_limit` counts. The next request has its own.
    #[inline]
    pub fn open_state(&mut self) -> Result<&mut RequestState, CallStop> {
        const {
            assert!(
                align_of::<RequestState>() <= 8,
                "nphp's memory starts on 8 bytes"
            );
        }
        // Safety: the call runs; the memory is this extension's alone, has
        // the size asked for, and starts on 8 bytes. A new one is written
        // before it is read. `self` is borrowed while it is used.
        unsafe {
            match engine_side::nphp_host_open_state(
                self.call_host,
                size_of::<RequestState>(),
                drop_state::<RequestState>,
            ) {
                Some((state_address, is_new)) => {
                    let state_place = state_address.cast::<RequestState>().as_ptr();
                    if is_new {
                        state_place.write(RequestState::default());
                    }
                    Ok(&mut *state_place)
                }
                None => Err(self.stop_memory()),
            }
        }
    }

    /// The value of a setting of the extension now, by its index in
    /// [`crate::Extension::SETTING_ITEMS`]; `None` for none.
    #[inline]
    pub fn read_setting(&self, setting_index: usize) -> Option<&[u8]> {
        // Safety: the call runs; the value stays until the script changes
        // it, which it can't while `self` is borrowed.
        unsafe { engine_side::nphp_host_read_setting(self.call_host, setting_index) }
    }

    /// Calls the function of the script a `callable` parameter names,
    /// with these values: what it gives. Only for a function whose
    /// description says that it calls the script.
    pub fn call_function<const VALUE_COUNT: usize>(
        &mut self,
        argument_index: usize,
        argument_values: [GivenValue; VALUE_COUNT],
    ) -> Result<OwnedValue, CallStop> {
        let mut raw_values = argument_values.map(create_raw);
        // Safety: the call runs; the values' uses are handed over.
        let script_result = unsafe {
            engine_side::nphp_host_call_function(self.call_host, argument_index, &mut raw_values)
        };
        match script_result {
            // Safety: the value's use is this one's to release.
            Ok(raw_value) => Ok(unsafe { OwnedValue::from_raw(raw_value) }),
            Err(stop_number) => Err(CallStop { stop_number }),
        }
    }

    /// The extensions this nphp has, in PHP's order.
    pub fn list_extensions(&self) -> &'static [LoadedExtension] {
        // Safety: the call runs.
        unsafe { engine_side::nphp_host_list_extensions(self.call_host) }
    }
}

/// The end of what an extension keeps for a request.
///
/// # Safety
/// The address is that of a `RequestState`, used no more.
unsafe fn drop_state<RequestState>(state_address: NonNull<u8>) {
    // Safety: the caller's promise.
    unsafe { state_address.cast::<RequestState>().drop_in_place() };
}

/// A value of nphp's from one a function made.
#[doc(hidden)]
#[inline(always)]
pub fn create_raw(given_value: GivenValue) -> RawValue {
    let plain_value = match given_value {
        GivenValue::HeldValue(owned_value) => return owned_value.into_raw(),
        GivenValue::NullValue => ArgumentValue::NullValue,
        GivenValue::BooleanValue(boolean_value) => ArgumentValue::BooleanValue(boolean_value),
        GivenValue::IntegerNumber(integer_value) => ArgumentValue::IntegerNumber(integer_value),
        GivenValue::FloatNumber(float_value) => ArgumentValue::FloatNumber(float_value),
    };
    // Safety: a plain value, which holds no memory.
    unsafe { engine_side::nphp_host_create_plain(plain_value) }
}

/// A parameter read as a type its description doesn't say.
#[cold]
#[inline(never)]
fn refuse_reading() -> ! {
    panic!("an extension reads a parameter as a type its description doesn't have")
}
