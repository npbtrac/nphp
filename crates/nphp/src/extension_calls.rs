//! How a call reaches a function of an extension, the same code in both
//! modes (epic 34, story 1; dev-docs/10-extensions.md): what
//! `crates/nphp-extension` asks of nphp (`nphp_host_...`), and from a
//! function's description all that PHP does before a function runs: how
//! many values, their types and conversions, default values, errors.
//!
//! A function has two entries. The short one ([`call_shortly`]) is made
//! for each function of at most [`SHORT_COUNT`] parameters, with what it
//! does written in place: it looks at the types and goes on. Whatever
//! isn't as the description says goes the long way ([`call_slowly`]), one
//! routine for all functions, as do calls found by a name.
//!
//! What is not the same in both modes is in `extension_place`.

use core::fmt::{Arguments, Write};
use core::marker::PhantomData;
use core::ptr::NonNull;

use nphp_extension::engine_side::{
    CallHost, DropState, EngineRoutines, FillBytes, FoundPlace, RawValue, ScriptResult,
};
use nphp_extension::{
    ArgumentValue, ArrayKey, ArrayReader, CallStop, DefaultValue, Extension, FunctionCall,
    FunctionDescription, FunctionResult, LoadedExtension, MessageLevel, ParameterDescription,
    StopKind, ValueType, create_raw,
};

use crate::array_blocks::{ArrayKey as BlockKey, ArrayValue, ArrayView};
use crate::array_items::{ItemValue, create_text_key};
use crate::extension_place::{self, CallTrace, PlaceData};
use crate::php_messages::{E_DEPRECATED, E_NOTICE, E_WARNING, NoticeList, ThrownClass};
use crate::value_rules::{NumberValue, ValueBuffer, ValueView, find_given_name, find_text_key};
use crate::value_types::{
    CallPlace, RefusedValue, TypeOutcome, TypeSet, convert_typed_value, write_type_refusal,
};

/// The most parameters a function with a short entry has: one register
/// each.
pub const SHORT_COUNT: usize = 4;
/// The most parameters a function has.
const MOST_PARAMETERS: usize = FunctionCall::<()>::MOST_PARAMETERS;
/// In a call's facts, beside how many values it gives: the file of the
/// call has `declare(strict_types=1)`.
pub const STRICT_CALL_FLAG: u64 = 1 << 32;
/// The most functions an extension has (`mbstring` has 65).
const MOST_FUNCTIONS: usize = 256;

/// The short entry of a function: the places of its values, then how many
/// there are with [`STRICT_CALL_FLAG`], and what the call has.
pub type ShortRoutine = unsafe extern "C" fn(
    *const ItemValue,
    *const ItemValue,
    *const ItemValue,
    *const ItemValue,
    u64,
    *mut PlaceData,
) -> RawValue;

/// Any call of an extension's functions: the function's index, where the
/// places of its values are, as [`ShortRoutine`], and where a function
/// that calls the script says so for a stack trace (null for the others).
/// A value with none in its place was left out before one given by name.
pub type ListedRoutine = unsafe extern "C" fn(
    u64,
    *const *const ItemValue,
    u64,
    *mut PlaceData,
    *mut CallTrace,
) -> RawValue;

/// What a function does with its values, whose types are right.
type BodyRoutine = unsafe fn(&[ArgumentValue<'_>], &[&RawValue], usize, CallHost) -> FunctionResult;

/// What a description says that any call needs.
pub struct FunctionFacts {
    pub function_name: &'static str,
    pub parameter_items: &'static [ParameterDescription],
    pub calls_script: bool,
    pub returned_type: ValueType,
    body_routine: BodyRoutine,
    /// Its short entry; `None` when it has only the other.
    pub short_routine: Option<ShortRoutine>,
}

impl FunctionFacts {
    /// Whether its last parameter is `...$values`.
    pub const fn has_rest(&self) -> bool {
        has_rest(self.parameter_items)
    }

    /// How many values a call must give.
    pub const fn count_required(&self) -> usize {
        let mut required_count = 0;
        while required_count < self.parameter_items.len()
            && matches!(
                self.parameter_items[required_count].default_value,
                DefaultValue::RequiredArgument
            )
        {
            required_count += 1;
        }
        required_count
    }

    /// How many parameters it has beside `...$values`.
    pub const fn count_single(&self) -> usize {
        self.parameter_items.len() - self.has_rest() as usize
    }
}

const fn has_rest(parameter_items: &[ParameterDescription]) -> bool {
    match parameter_items.last() {
        Some(last_parameter) => matches!(last_parameter.default_value, DefaultValue::RestValues),
        None => false,
    }
}

/// The function `FUNCTION_INDEX` of an extension, if it has as many; what
/// a description must be for nphp is checked when nphp is built.
struct FunctionPlace<Extended: Extension, const FUNCTION_INDEX: usize>(Extended);

impl<Extended: Extension, const FUNCTION_INDEX: usize> FunctionPlace<Extended, FUNCTION_INDEX> {
    const DESCRIPTION: Option<&'static FunctionDescription<Extended::RequestState>> =
        if FUNCTION_INDEX < Extended::FUNCTION_ITEMS.len() {
            Some(&Extended::FUNCTION_ITEMS[FUNCTION_INDEX])
        } else {
            None
        };
    const FACTS: Option<FunctionFacts> = match Self::DESCRIPTION {
        Some(function_description) => {
            check_description(
                function_description.function_name,
                function_description.parameter_items,
                function_description.calls_script,
            );
            Some(FunctionFacts {
                function_name: function_description.function_name,
                parameter_items: function_description.parameter_items,
                calls_script: function_description.calls_script,
                returned_type: function_description.returned_type,
                body_routine: run_body::<Extended, FUNCTION_INDEX>,
                short_routine: if is_short(function_description) {
                    Some(call_shortly::<Extended, FUNCTION_INDEX>)
                } else {
                    None
                },
            })
        }
        None => None,
    };
    const FACTS_PLACE: &'static Option<FunctionFacts> = &Self::FACTS;
}

/// Whether a function has a short entry.
const fn is_short<RequestState>(function_description: &FunctionDescription<RequestState>) -> bool {
    function_description.parameter_items.len() <= SHORT_COUNT
        && !function_description.calls_script
        && !has_rest(function_description.parameter_items)
}

/// Stops the build of nphp for a description nothing could call right.
const fn check_description(
    function_name: &str,
    parameter_items: &[ParameterDescription],
    calls_script: bool,
) {
    let name_bytes = function_name.as_bytes();
    let mut byte_index = 0;
    while byte_index < name_bytes.len() {
        assert!(
            !name_bytes[byte_index].is_ascii_uppercase(),
            "a function's name is in lower case"
        );
        byte_index += 1;
    }
    assert!(
        parameter_items.len() <= MOST_PARAMETERS,
        "a function has at most MOST_PARAMETERS parameters"
    );
    let mut has_default = false;
    let mut parameter_index = 0;
    while parameter_index < parameter_items.len() {
        let parameter_item = &parameter_items[parameter_index];
        let parameter_type = parameter_item.parameter_type;
        match parameter_item.default_value {
            DefaultValue::RequiredArgument => {
                assert!(
                    !has_default,
                    "a required parameter comes after an optional one"
                );
            }
            DefaultValue::RestValues => {
                assert!(
                    parameter_index + 1 == parameter_items.len(),
                    "`...$values` is the last parameter"
                );
                assert!(
                    parameter_type.has_type(ValueType::MIXED_TYPE)
                        || parameter_type.find_number() == ValueType::ARRAY_TYPE.find_number(),
                    "the values of `...$values` are `mixed` or `array`"
                );
            }
            _ => has_default = true,
        }
        if parameter_type.has_type(ValueType::CALLABLE_TYPE) {
            assert!(
                calls_script,
                "only a function that calls the script takes a `callable`"
            );
            assert!(
                ValueType::CALLABLE_TYPE
                    .allow_null()
                    .has_type(parameter_type),
                "`callable` is beside no other type but `null`"
            );
        }
        parameter_index += 1;
    }
}

/// The functions of an extension, by index; `None` past its last.
pub struct FunctionTable<Extended: Extension>(Extended);

macro_rules! list_places {
    ($($first_index:literal)*) => {
        [$(
            FunctionPlace::<Extended, { $first_index }>::FACTS_PLACE,
            FunctionPlace::<Extended, { $first_index + 1 }>::FACTS_PLACE,
            FunctionPlace::<Extended, { $first_index + 2 }>::FACTS_PLACE,
            FunctionPlace::<Extended, { $first_index + 3 }>::FACTS_PLACE,
            FunctionPlace::<Extended, { $first_index + 4 }>::FACTS_PLACE,
            FunctionPlace::<Extended, { $first_index + 5 }>::FACTS_PLACE,
            FunctionPlace::<Extended, { $first_index + 6 }>::FACTS_PLACE,
            FunctionPlace::<Extended, { $first_index + 7 }>::FACTS_PLACE,
        )*]
    };
}

impl<Extended: Extension> FunctionTable<Extended> {
    const SMALL_TABLE: &'static [&'static Option<FunctionFacts>] = &list_places!(0 8);
    const MIDDLE_TABLE: &'static [&'static Option<FunctionFacts>] =
        &list_places!(0 8 16 24 32 40 48 56);
    const LARGE_TABLE: &'static [&'static Option<FunctionFacts>] = &list_places!(
        0 8 16 24 32 40 48 56 64 72 80 88 96 104 112 120
        128 136 144 152 160 168 176 184 192 200 208 216 224 232 240 248
    );
    /// Each function's facts, by its index.
    pub const PLACE_ITEMS: &'static [&'static Option<FunctionFacts>] = {
        let function_count = Extended::FUNCTION_ITEMS.len();
        assert!(function_count <= MOST_FUNCTIONS, "too many functions");
        if function_count <= Self::SMALL_TABLE.len() {
            Self::SMALL_TABLE
        } else if function_count <= Self::MIDDLE_TABLE.len() {
            Self::MIDDLE_TABLE
        } else {
            Self::LARGE_TABLE
        }
    };
}

/// What the functions of this file know of a call that runs: the
/// [`CallHost`] of the extension's side.
pub struct HostCall<'call> {
    function_facts: &'static FunctionFacts,
    /// Where the values are, as the script gave them.
    cell_list: *const *const ItemValue,
    /// Where those of its parameters are once some were converted; null
    /// before.
    own_list: *const *const ItemValue,
    given_count: usize,
    pub call_place: *mut PlaceData,
    #[cfg_attr(not(nphp_runtime), allow(dead_code))]
    pub call_trace: *mut CallTrace,
    /// The functions `callable` parameters name, found by then.
    callable_numbers: [i64; MOST_PARAMETERS],
    call_life: PhantomData<&'call ()>,
}

impl HostCall<'_> {
    /// How many values the call gives.
    #[cfg(nphp_runtime)]
    pub fn count_values(&self) -> usize {
        self.given_count
    }

    /// The call as a stack trace shows it: `name(value, value)`.
    pub fn write_frame(&self, frame_writer: &mut dyn Write) -> core::fmt::Result {
        let given_views = (0..self.given_count).map(|value_index| {
            // Safety: each value index is below how many there are.
            unsafe { view_item(self.find_value(value_index)) }
        });
        let mut frame_writer = frame_writer;
        crate::php_messages::write_call_frame(
            self.function_facts.function_name.as_bytes(),
            given_views,
            &mut frame_writer,
        )
    }

    /// A value of the call.
    ///
    /// # Safety
    /// The call gives more values than `value_index`.
    pub unsafe fn find_value(&self, value_index: usize) -> &ItemValue {
        let is_own = !self.own_list.is_null() && value_index < self.function_facts.count_single();
        let value_list = if is_own {
            self.own_list
        } else {
            self.cell_list
        };
        // Safety: both lists have a place for each value given they are
        // for, which stays while the call runs.
        unsafe { &**value_list.add(value_index) }
    }

    fn find_host(&self) -> CallHost {
        NonNull::from(self).cast()
    }

    /// The end of a call that failed.
    #[cold]
    #[inline(never)]
    fn give_stop(&self, call_stop: CallStop) -> RawValue {
        // Safety: the call runs, and the stop is its own.
        unsafe { extension_place::finish_stop(self, call_stop.find_number()) }
    }
}

/// The call an extension's side names.
///
/// # Safety
/// The host is one of [`HostCall::find_host`], whose call runs.
unsafe fn find_call<'call>(call_host: CallHost) -> &'call HostCall<'call> {
    // Safety: the caller's promise.
    unsafe { call_host.cast::<HostCall>().as_ref() }
}

/// A value, `null` for one left out.
#[inline(always)]
fn view_item(item_value: &ItemValue) -> ValueView<'_> {
    item_value.view_value()
}

/// A view of nphp's as the extension sees it.
#[inline(always)]
fn create_argument(value_view: ValueView<'_>) -> ArgumentValue<'_> {
    match value_view {
        ValueView::NullValue => ArgumentValue::NullValue,
        ValueView::BooleanValue(boolean_value) => ArgumentValue::BooleanValue(boolean_value),
        ValueView::IntegerNumber(integer_value) => ArgumentValue::IntegerNumber(integer_value),
        ValueView::FloatNumber(float_value) => ArgumentValue::FloatNumber(float_value),
        ValueView::TextBytes(text_bytes) => ArgumentValue::TextBytes(text_bytes),
        // Safety: the view is of a live array, for as long.
        ValueView::ArrayItems(array_view) => ArgumentValue::ArrayItems(unsafe {
            ArrayReader::from_address(array_view.find_address())
        }),
    }
}

/// The parameter's value when the call gives none; `None` when it must.
#[inline(always)]
const fn find_default(default_value: DefaultValue) -> Option<ArgumentValue<'static>> {
    match default_value {
        DefaultValue::RequiredArgument => None,
        DefaultValue::NullValue | DefaultValue::UnknownDefault | DefaultValue::RestValues => {
            Some(ArgumentValue::NullValue)
        }
        DefaultValue::BooleanValue(boolean_value) => {
            Some(ArgumentValue::BooleanValue(boolean_value))
        }
        DefaultValue::IntegerNumber(integer_value) => {
            Some(ArgumentValue::IntegerNumber(integer_value))
        }
        DefaultValue::FloatNumber(float_value) => Some(ArgumentValue::FloatNumber(float_value)),
        DefaultValue::TextBytes(text_bytes) => Some(ArgumentValue::TextBytes(text_bytes)),
        // Safety: 0 is an empty array.
        DefaultValue::EmptyArray => Some(ArgumentValue::ArrayItems(unsafe {
            ArrayReader::from_address(0)
        })),
    }
}

/// Whether a value is of one of a parameter's types.
#[inline(always)]
fn has_right_type(parameter_type: ValueType, value_view: ValueView<'_>) -> bool {
    TypeSet::create_set(parameter_type.find_number())
        .has_types(TypeSet::find_value_type(value_view))
}

/// Runs what a function does.
///
/// # Safety
/// The values are as its description says, and `call_host` is that of the
/// call that runs.
unsafe fn run_body<Extended: Extension, const FUNCTION_INDEX: usize>(
    argument_items: &[ArgumentValue<'_>],
    rest_items: &[&RawValue],
    given_count: usize,
    call_host: CallHost,
) -> FunctionResult {
    let Some(function_description) = FunctionPlace::<Extended, FUNCTION_INDEX>::DESCRIPTION else {
        unreachable!("only a function of the extension has an entry")
    };
    // Safety: the caller's promise.
    let mut function_call =
        unsafe { FunctionCall::create_call(argument_items, rest_items, given_count, call_host) };
    (function_description.function_body)(&mut function_call)
}

/// [`ShortRoutine`] of the function `FUNCTION_INDEX`: its values looked at
/// where they are, none copied or counted.
///
/// # Safety
/// The places are of values that stay while it runs, as many as
/// `call_facts` says; `call_place` is that of the call.
unsafe extern "C" fn call_shortly<Extended: Extension, const FUNCTION_INDEX: usize>(
    first_cell: *const ItemValue,
    second_cell: *const ItemValue,
    third_cell: *const ItemValue,
    fourth_cell: *const ItemValue,
    call_facts: u64,
    call_place: *mut PlaceData,
) -> RawValue {
    let Some(function_facts) = FunctionPlace::<Extended, FUNCTION_INDEX>::FACTS_PLACE else {
        unreachable!("only a function of the extension has an entry")
    };
    let parameter_items = function_facts.parameter_items;
    let parameter_count = parameter_items.len();
    let given_count = call_facts as u32 as usize;
    let cell_list = [first_cell, second_cell, third_cell, fourth_cell];
    let mut argument_items = [ArgumentValue::NullValue; SHORT_COUNT];
    let mut is_right = given_count <= parameter_count;
    let mut value_index = 0;
    while is_right && value_index < parameter_count {
        let parameter_item = &parameter_items[value_index];
        if value_index < given_count {
            // Safety: the caller's promise.
            let value_view = unsafe { view_item(&*cell_list[value_index]) };
            is_right = has_right_type(parameter_item.parameter_type, value_view);
            argument_items[value_index] = create_argument(value_view);
        } else if let Some(default_value) = find_default(parameter_item.default_value) {
            argument_items[value_index] = default_value;
        } else {
            is_right = false;
        }
        value_index += 1;
    }
    if !is_right {
        // Safety: the caller's promise.
        return unsafe {
            call_slowly(
                function_facts,
                cell_list.as_ptr(),
                call_facts,
                (call_place, core::ptr::null_mut()),
            )
        };
    }
    let host_call = HostCall {
        function_facts,
        cell_list: cell_list.as_ptr(),
        own_list: core::ptr::null(),
        given_count,
        call_place,
        call_trace: core::ptr::null_mut(),
        callable_numbers: [0; MOST_PARAMETERS],
        call_life: PhantomData,
    };
    // Safety: the values were just looked at.
    let function_result = unsafe {
        run_body::<Extended, FUNCTION_INDEX>(
            &argument_items[..parameter_count],
            &[],
            given_count,
            host_call.find_host(),
        )
    };
    match function_result {
        Ok(given_value) => create_raw(given_value),
        Err(call_stop) => host_call.give_stop(call_stop),
    }
}

/// [`ListedRoutine`] of an extension.
///
/// # Safety
/// As [`call_slowly`].
pub unsafe extern "C" fn call_listed<Extended: Extension>(
    function_index: u64,
    cell_list: *const *const ItemValue,
    call_facts: u64,
    call_place: *mut PlaceData,
    call_trace: *mut CallTrace,
) -> RawValue {
    let function_place = FunctionTable::<Extended>::PLACE_ITEMS.get(function_index as usize);
    let Some(Some(function_facts)) = function_place else {
        unreachable!("nphp calls the functions there are")
    };
    // Safety: the caller's promise.
    unsafe {
        call_slowly(
            function_facts,
            cell_list,
            call_facts,
            (call_place, call_trace),
        )
    }
}

/// A call of any function, with all PHP does before it runs.
///
/// # Safety
/// `cell_list` has a place for each value the call gives, which stays
/// while it runs unless the function calls the script; `call_place` is
/// that of the call.
#[cold]
#[inline(never)]
unsafe fn call_slowly(
    function_facts: &'static FunctionFacts,
    cell_list: *const *const ItemValue,
    call_facts: u64,
    (call_place, call_trace): (*mut PlaceData, *mut CallTrace),
) -> RawValue {
    let given_count = call_facts as u32 as usize;
    let single_count = function_facts.count_single();
    let mut host_call = HostCall {
        function_facts,
        cell_list,
        own_list: core::ptr::null(),
        given_count,
        call_place,
        call_trace,
        callable_numbers: [0; MOST_PARAMETERS],
        call_life: PhantomData,
    };
    // Safety: the caller's promise.
    let given_cells = unsafe { core::slice::from_raw_parts(cell_list, given_count) };
    let single_given = given_count.min(single_count);
    // Those that change (a default value, a converted string), and all of
    // a function that calls the script, are here; PHP shows them so.
    let mut own_values = [const { ItemValue::NO_VALUE }; MOST_PARAMETERS];
    let mut own_cells = [core::ptr::null::<ItemValue>(); MOST_PARAMETERS];
    own_cells[..single_given].copy_from_slice(&given_cells[..single_given]);
    host_call.own_list = own_cells.as_ptr();

    // The values left out before one given by name.
    for parameter_index in 0..single_given {
        // Safety: the caller's promise.
        if !unsafe { (*own_cells[parameter_index]).is_unset() } {
            continue;
        }
        let parameter_item = &function_facts.parameter_items[parameter_index];
        let default_value = match parameter_item.default_value {
            DefaultValue::RequiredArgument | DefaultValue::UnknownDefault => None,
            default_value => find_default(default_value),
        };
        let Some(default_value) = default_value else {
            let is_required =
                matches!(parameter_item.default_value, DefaultValue::RequiredArgument);
            return host_call.refuse_value(
                Some(ThrownClass::ArgumentCountError),
                parameter_index,
                &|message_writer| {
                    message_writer.write_str(if is_required {
                        " not passed"
                    } else {
                        " must be passed explicitly, because the default value is not known"
                    })
                },
            );
        };
        let Some(own_value) = create_item(default_value) else {
            return host_call.stop_memory();
        };
        own_values[parameter_index] = own_value;
        own_cells[parameter_index] = &raw const own_values[parameter_index];
    }

    let required_count = function_facts.count_required();
    let has_rest = function_facts.has_rest();
    if given_count < required_count || given_count > single_count && !has_rest {
        // Safety: the call runs.
        let stop_number = unsafe {
            extension_place::stop_call(
                call_place,
                Some(ThrownClass::ArgumentCountError),
                &|message_writer| {
                    let is_few = given_count < required_count;
                    let expected_count = if is_few { required_count } else { single_count };
                    write!(
                        message_writer,
                        "{}() expects {} {expected_count} argument{}, {given_count} given",
                        function_facts.function_name,
                        if required_count == single_count && !has_rest {
                            "exactly"
                        } else if is_few {
                            "at least"
                        } else {
                            "at most"
                        },
                        if expected_count == 1 { "" } else { "s" },
                    )
                },
            )
        };
        return host_call.give_number(stop_number);
    }

    let mut argument_items = [ArgumentValue::NullValue; MOST_PARAMETERS];
    for parameter_index in 0..single_count {
        let parameter_item = &function_facts.parameter_items[parameter_index];
        if parameter_index >= given_count {
            argument_items[parameter_index] =
                find_default(parameter_item.default_value).unwrap_or(ArgumentValue::NullValue);
            continue;
        }
        if function_facts.calls_script && own_values[parameter_index].is_unset() {
            // The script may change its variable meanwhile.
            // Safety: the caller's promise.
            own_values[parameter_index] = unsafe { (*own_cells[parameter_index]).clone() };
            own_cells[parameter_index] = &raw const own_values[parameter_index];
        }
        // Safety: the caller's promise, or the values above, which stay
        // where they are.
        let value_view = unsafe { view_item(&*own_cells[parameter_index]) };
        let parameter_type = TypeSet::create_set(parameter_item.parameter_type.find_number());
        if parameter_type.has_types(TypeSet::find_value_type(value_view)) {
            argument_items[parameter_index] = create_argument(value_view);
            continue;
        }
        if parameter_type.has_types(TypeSet::CALLABLE_TYPE) {
            match host_call.find_callable(parameter_index, value_view) {
                Ok(function_number) => {
                    host_call.callable_numbers[parameter_index] = function_number
                }
                Err(stop_number) => return host_call.give_number(stop_number),
            }
            argument_items[parameter_index] = create_argument(value_view);
            continue;
        }
        let is_strict = call_facts & STRICT_CALL_FLAG != 0;
        let mut value_buffer = ValueBuffer::default();
        let Some(converted_view) = host_call.convert_value(
            parameter_index,
            (parameter_type, value_view),
            is_strict,
            &mut value_buffer,
        ) else {
            return host_call.refuse_value(None, parameter_index, &|_| Ok(()));
        };
        // A string takes the value's place, and so does a number for a
        // parameter that takes both kinds, as in PHP.
        let is_replaced = matches!(converted_view, ValueView::TextBytes(_))
            || parameter_type.has_types(TypeSet::INTEGER_TYPE.join_types(TypeSet::FLOAT_TYPE));
        if !is_replaced {
            argument_items[parameter_index] = match converted_view {
                ValueView::IntegerNumber(integer_value) => {
                    ArgumentValue::IntegerNumber(integer_value)
                }
                ValueView::FloatNumber(float_value) => ArgumentValue::FloatNumber(float_value),
                ValueView::BooleanValue(boolean_value) => {
                    ArgumentValue::BooleanValue(boolean_value)
                }
                _ => ArgumentValue::NullValue,
            };
            continue;
        }
        let Some(own_value) = create_item(create_argument(converted_view)) else {
            return host_call.stop_memory();
        };
        own_values[parameter_index] = own_value;
        own_cells[parameter_index] = &raw const own_values[parameter_index];
        // Safety: the value above stays where it is, unchanged.
        argument_items[parameter_index] =
            create_argument(unsafe { view_item(&*own_cells[parameter_index]) });
    }

    let rest_cells = given_cells.get(single_count..).unwrap_or_default();
    if has_rest {
        let rest_type = function_facts.parameter_items[single_count].parameter_type;
        for (rest_index, &rest_cell) in rest_cells.iter().enumerate() {
            // Safety: the caller's promise.
            if !has_right_type(rest_type, unsafe { view_item(&*rest_cell) }) {
                return host_call.refuse_value(None, single_count + rest_index, &|_| Ok(()));
            }
        }
    }
    // Safety: a place of a value and a reference to it are the same, and a
    // value of nphp's is what the extension's side has of one.
    let rest_items = unsafe {
        core::slice::from_raw_parts(rest_cells.as_ptr().cast::<&RawValue>(), rest_cells.len())
    };
    // Safety: the values are as the description says.
    let function_result = unsafe {
        (function_facts.body_routine)(
            &argument_items[..single_count],
            rest_items,
            given_count,
            host_call.find_host(),
        )
    };
    match function_result {
        Ok(given_value) => {
            let raw_value = create_raw(given_value);
            debug_assert!(
                function_facts.returned_type.has_type(ValueType::VOID_TYPE)
                    || has_right_type(
                        function_facts.returned_type,
                        view_item(view_raw(&raw_value))
                    ),
                "a function gives what its description says"
            );
            raw_value
        }
        Err(call_stop) => host_call.give_stop(call_stop),
    }
}

impl HostCall<'_> {
    /// The end of the call by a stop of `extension_place`'s.
    fn give_number(&self, stop_number: u64) -> RawValue {
        // Safety: the number is one `extension_place` gave.
        self.give_stop(unsafe { CallStop::from_number(stop_number) })
    }

    fn stop_memory(&self) -> RawValue {
        // Safety: the call runs.
        self.give_number(unsafe { extension_place::stop_memory(self.call_place) })
    }

    /// The end of the call by an error about a value: `name(): Argument #1
    /// ($name)` and what `write_rest` writes; with no class, PHP's
    /// TypeError for its type.
    #[cold]
    #[inline(never)]
    fn refuse_value(
        &self,
        thrown_class: Option<ThrownClass>,
        argument_index: usize,
        write_rest: &dyn Fn(&mut dyn Write) -> core::fmt::Result,
    ) -> RawValue {
        // Safety: the call runs.
        let stop_number = unsafe {
            extension_place::stop_call(
                self.call_place,
                Some(thrown_class.unwrap_or(ThrownClass::TypeError)),
                &|message_writer| {
                    if thrown_class.is_some() {
                        self.write_argument_start(argument_index, message_writer)?;
                        return write_rest(message_writer);
                    }
                    self.write_wrong_type(argument_index, message_writer)
                },
            )
        };
        self.give_number(stop_number)
    }

    /// PHP's message for a value of a wrong type.
    fn write_wrong_type(
        &self,
        argument_index: usize,
        message_writer: &mut dyn Write,
    ) -> core::fmt::Result {
        // Safety: the value is one the call gives.
        let given_name = find_given_name(unsafe { view_item(self.find_value(argument_index)) });
        let parameter_items = self.function_facts.parameter_items;
        let mut message_writer = message_writer;
        if argument_index >= self.function_facts.count_single() {
            // Those of `...$values` have no name.
            self.write_argument_start(argument_index, message_writer)?;
            message_writer.write_str(" must be of type ")?;
            let rest_type = parameter_items[parameter_items.len() - 1].parameter_type;
            TypeSet::create_set(rest_type.find_number()).write_text(&mut message_writer)?;
            return write!(message_writer, ", {given_name} given");
        }
        let parameter_item = &parameter_items[argument_index];
        write_type_refusal(
            self.function_facts.function_name.as_bytes(),
            RefusedValue::GivenArgument {
                argument_number: argument_index as u32 + 1,
                parameter_name: parameter_item.parameter_name.as_bytes(),
                call_place: CallPlace::PhpItself,
            },
            (
                TypeSet::create_set(parameter_item.parameter_type.find_number()),
                given_name,
            ),
            &mut message_writer,
        )
    }

    /// `name(): Argument #1 ($name)`.
    fn write_argument_start(
        &self,
        argument_index: usize,
        message_writer: &mut dyn Write,
    ) -> core::fmt::Result {
        write!(
            message_writer,
            "{}(): Argument #{}",
            self.function_facts.function_name,
            argument_index + 1
        )?;
        if argument_index >= self.function_facts.count_single() {
            return Ok(());
        }
        write!(
            message_writer,
            " (${})",
            self.function_facts.parameter_items[argument_index].parameter_name
        )
    }

    /// What a value of a type the parameter doesn't have becomes, with
    /// PHP's messages; `None` for PHP's TypeError.
    fn convert_value<'buffer>(
        &self,
        argument_index: usize,
        (parameter_type, value_view): (TypeSet, ValueView<'_>),
        is_strict: bool,
        value_buffer: &'buffer mut ValueBuffer,
    ) -> Option<ValueView<'buffer>> {
        if let ValueView::NullValue = value_view {
            if is_strict || !parameter_type.can_convert() {
                return None;
            }
            self.keep_text(E_DEPRECATED, &|message_writer| {
                let mut message_writer = message_writer;
                write!(
                    message_writer,
                    "{}(): Passing null to parameter #{} (${}) of type ",
                    self.function_facts.function_name,
                    argument_index + 1,
                    self.function_facts.parameter_items[argument_index].parameter_name
                )?;
                parameter_type.write_text(&mut message_writer)?;
                message_writer.write_str(" is deprecated")
            });
            return Some(if parameter_type.has_types(TypeSet::INTEGER_TYPE) {
                ValueView::IntegerNumber(0)
            } else if parameter_type.has_types(TypeSet::FLOAT_TYPE) {
                ValueView::FloatNumber(0.0)
            } else if parameter_type.has_types(TypeSet::TEXT_TYPE) {
                ValueView::TextBytes(b"")
            } else {
                ValueView::BooleanValue(false)
            });
        }
        let notice_list = NoticeList::default();
        let type_outcome = convert_typed_value(
            parameter_type,
            value_view,
            is_strict,
            value_buffer,
            &notice_list,
        );
        if notice_list.has_notices() {
            for value_notice in notice_list.take_notices() {
                self.keep_text(value_notice.find_level(), &|message_writer| {
                    let mut message_writer = message_writer;
                    value_notice.write_message(&mut message_writer)
                });
            }
        }
        match type_outcome {
            TypeOutcome::BecomesValue(converted_view) => Some(converted_view),
            TypeOutcome::IsRefused => None,
        }
    }

    fn keep_text(&self, error_level: i64, write_text: extension_place::WriteText<'_>) {
        // Safety: the call runs.
        unsafe { extension_place::keep_message(self.call_place, error_level, write_text) };
    }

    /// The number of the function a value names, or the stop of PHP's
    /// error.
    fn find_callable(&self, argument_index: usize, value_view: ValueView<'_>) -> Result<i64, u64> {
        let parameter_item = &self.function_facts.parameter_items[argument_index];
        let is_optional = parameter_item.parameter_type.has_type(ValueType::NULL_TYPE);
        // Safety: the call runs.
        unsafe {
            extension_place::find_callable(self.call_place, value_view, &|message_writer| {
                self.write_argument_start(argument_index, message_writer)?;
                message_writer.write_str(" must be a valid callback")?;
                message_writer.write_str(if is_optional { " or null, " } else { ", " })
            })
        }
    }
}

/// A value of nphp's from one the extension's side has.
#[inline(always)]
fn view_raw(raw_value: &RawValue) -> &ItemValue {
    // Safety: a [`RawValue`] is only made from an [`ItemValue`], of the
    // same size ([`create_raw_value`]).
    unsafe { &*(&raw const *raw_value).cast::<ItemValue>() }
}

#[inline(always)]
fn change_raw(raw_value: &mut RawValue) -> &mut ItemValue {
    // Safety: as [`view_raw`].
    unsafe { &mut *(&raw mut *raw_value).cast::<ItemValue>() }
}

/// The use of a value, handed to the extension's side.
#[inline(always)]
pub fn create_raw_value(item_value: ItemValue) -> RawValue {
    const {
        assert!(size_of::<ItemValue>() == size_of::<RawValue>());
        assert!(align_of::<ItemValue>() <= align_of::<RawValue>());
    }
    // Safety: the bytes are the value's, whose use goes with them.
    unsafe {
        let raw_value = (&raw const item_value).cast::<RawValue>().read();
        core::mem::forget(item_value);
        raw_value
    }
}

/// The use of a value, handed back.
///
/// # Safety
/// The use is the caller's to give, once.
#[inline(always)]
pub unsafe fn take_raw_value(raw_value: RawValue) -> ItemValue {
    // Safety: as [`view_raw`]; the bytes are used once.
    unsafe { (&raw const raw_value).cast::<ItemValue>().read() }
}

/// A value from one the extension's side looks at; `None` past the memory
/// limit.
fn create_item(argument_value: ArgumentValue<'_>) -> Option<ItemValue> {
    Some(match argument_value {
        ArgumentValue::NullValue => ItemValue::NULL_VALUE,
        ArgumentValue::BooleanValue(boolean_value) => ItemValue::create_boolean(boolean_value),
        ArgumentValue::IntegerNumber(integer_value) => {
            ItemValue::create_number(NumberValue::IntegerNumber(integer_value))
        }
        ArgumentValue::FloatNumber(float_value) => {
            ItemValue::create_number(NumberValue::FloatNumber(float_value))
        }
        ArgumentValue::TextBytes(text_bytes) => {
            return ItemValue::create_filled(text_bytes.len(), |new_bytes| {
                new_bytes.copy_from_slice(text_bytes);
                text_bytes.len()
            });
        }
        // Only an empty one is made here.
        ArgumentValue::ArrayItems(_) => ItemValue::create_array(ArrayValue::create_empty()),
    })
}

/// The array of an address the extension's side has.
///
/// # Safety
/// The array lives as long as what is given.
#[inline(always)]
unsafe fn view_block<'array>(block_address: u64) -> ArrayView<'array> {
    // Safety: the caller's promise.
    unsafe { ArrayView::from_address(block_address) }
}

/// The routines of [`nphp_extension::engine_side`].
#[unsafe(no_mangle)]
unsafe fn nphp_host_view_value(raw_value: &RawValue) -> ArgumentValue<'_> {
    create_argument(view_item(view_raw(raw_value)))
}

#[unsafe(no_mangle)]
unsafe fn nphp_host_share_value(raw_value: &RawValue) -> RawValue {
    create_raw_value(view_raw(raw_value).clone())
}

#[unsafe(no_mangle)]
unsafe fn nphp_host_release_value(raw_value: &mut RawValue) {
    drop(core::mem::replace(
        change_raw(raw_value),
        ItemValue::NULL_VALUE,
    ));
}

#[unsafe(no_mangle)]
unsafe fn nphp_host_count_items(block_address: u64) -> usize {
    // Safety: the extension's side has addresses of live arrays only.
    unsafe { view_block(block_address) }.count_elements()
}

#[unsafe(no_mangle)]
unsafe fn nphp_host_check_list(block_address: u64) -> bool {
    // Safety: as above.
    let array_view = unsafe { view_block(block_address) };
    let mut next_key = 0;
    let mut first_place = 0;
    // A table may have the keys 0, 1, 2 ... too.
    while let Some(place_index) = find_used_place(array_view, first_place) {
        if array_view.find_place_key(place_index) != BlockKey::WholeNumber(next_key) {
            return false;
        }
        next_key += 1;
        first_place = place_index + 1;
    }
    true
}

/// The first place from `first_place` on that has a value.
#[inline(always)]
fn find_used_place(array_view: ArrayView<'_>, first_place: usize) -> Option<usize> {
    (first_place..array_view.count_places())
        .find(|&place_index| array_view.find_place_value(place_index).is_some())
}

/// A key as nphp's arrays have it: a string that writes a whole number is
/// that number.
#[inline(always)]
fn create_block_key(array_key: ArrayKey<'_>) -> BlockKey<'_> {
    match array_key {
        ArrayKey::WholeNumber(key_number) => BlockKey::WholeNumber(key_number),
        ArrayKey::TextBytes(key_bytes) => find_text_key(key_bytes),
    }
}

#[unsafe(no_mangle)]
unsafe fn nphp_host_find_item(
    block_address: u64,
    array_key: ArrayKey<'_>,
) -> Option<ArgumentValue<'static>> {
    // Safety: as above.
    let array_view = unsafe { view_block(block_address) };
    array_view
        .find_item(create_block_key(array_key))
        .map(|item_value| create_argument(view_item(item_value)))
}

#[unsafe(no_mangle)]
unsafe fn nphp_host_read_place(
    block_address: u64,
    first_place: usize,
) -> Option<FoundPlace<'static>> {
    // Safety: as above.
    let array_view = unsafe { view_block(block_address) };
    let place_index = find_used_place(array_view, first_place)?;
    let item_value = array_view.find_place_value(place_index)?;
    let array_key = match array_view.find_place_key(place_index) {
        BlockKey::WholeNumber(key_number) => ArrayKey::WholeNumber(key_number),
        BlockKey::TextKey(key_bytes) => ArrayKey::TextBytes(key_bytes),
    };
    Some((
        place_index,
        array_key,
        create_argument(view_item(item_value)),
    ))
}

#[unsafe(no_mangle)]
unsafe fn nphp_host_create_plain(plain_value: ArgumentValue<'_>) -> RawValue {
    create_raw_value(match plain_value {
        ArgumentValue::BooleanValue(boolean_value) => ItemValue::create_boolean(boolean_value),
        ArgumentValue::IntegerNumber(integer_value) => {
            ItemValue::create_number(NumberValue::IntegerNumber(integer_value))
        }
        ArgumentValue::FloatNumber(float_value) => {
            ItemValue::create_number(NumberValue::FloatNumber(float_value))
        }
        // The others are never plain.
        _ => ItemValue::NULL_VALUE,
    })
}

#[unsafe(no_mangle)]
unsafe fn nphp_host_create_text(most_length: usize, fill_bytes: FillBytes<'_>) -> Option<RawValue> {
    if !extension_place::has_text_room(most_length) {
        return None;
    }
    ItemValue::create_filled(most_length, |new_bytes| {
        fill_bytes(new_bytes).min(most_length)
    })
    .map(create_raw_value)
}

#[unsafe(no_mangle)]
unsafe fn nphp_host_append_text(raw_text: &mut RawValue, added_bytes: &[u8]) -> bool {
    change_raw(raw_text).append_text(added_bytes)
}

#[unsafe(no_mangle)]
unsafe fn nphp_host_create_array(room_count: usize) -> Option<RawValue> {
    let array_value = if room_count == 0 {
        ArrayValue::create_empty()
    } else {
        ArrayValue::create_with_room(false, room_count)?
    };
    Some(create_raw_value(ItemValue::create_array(array_value)))
}

#[unsafe(no_mangle)]
unsafe fn nphp_host_set_item(
    raw_array: &mut RawValue,
    array_key: Option<ArrayKey<'_>>,
    raw_item: RawValue,
) -> bool {
    // Safety: the item's use is handed over.
    let item_value = unsafe { take_raw_value(raw_item) };
    let Some(array_value) = change_raw(raw_array).find_array_mut() else {
        return false;
    };
    let is_set = match array_key {
        None => array_value.append_item(item_value),
        Some(array_key) => {
            let block_key = create_block_key(array_key);
            array_value.set_item(
                block_key,
                || match block_key {
                    BlockKey::TextKey(key_bytes) => create_text_key(key_bytes),
                    BlockKey::WholeNumber(_) => None,
                },
                item_value,
            )
        }
    };
    is_set.is_ok()
}

#[unsafe(no_mangle)]
unsafe fn nphp_host_share_argument(call_host: CallHost, argument_index: usize) -> RawValue {
    // Safety: the call runs; its list has a place for each value given.
    let host_call = unsafe { find_call(call_host) };
    if argument_index < host_call.given_count {
        // Safety: as above.
        let given_value = unsafe { host_call.find_value(argument_index) }.clone();
        return create_raw_value(given_value);
    }
    let default_value = host_call.function_facts.parameter_items[argument_index].default_value;
    let own_value = find_default(default_value).and_then(create_item);
    // With no memory left for a default value: `null`; the call stops at
    // the next thing it makes.
    create_raw_value(own_value.unwrap_or(ItemValue::NULL_VALUE))
}

#[unsafe(no_mangle)]
unsafe fn nphp_host_keep_message(
    call_host: CallHost,
    message_level: MessageLevel,
    has_name: bool,
    message_text: Arguments<'_>,
) {
    // Safety: the call runs.
    let host_call = unsafe { find_call(call_host) };
    let error_level = match message_level {
        MessageLevel::WarningMessage => E_WARNING,
        MessageLevel::NoticeMessage => E_NOTICE,
        MessageLevel::DeprecatedMessage => E_DEPRECATED,
    };
    host_call.keep_text(error_level, &|message_writer| {
        if has_name {
            write!(
                message_writer,
                "{}(): ",
                host_call.function_facts.function_name
            )?;
        }
        message_writer.write_fmt(message_text)
    });
}

#[unsafe(no_mangle)]
unsafe fn nphp_host_stop_call(
    call_host: CallHost,
    stop_kind: StopKind,
    argument_index: Option<usize>,
    message_text: Arguments<'_>,
) -> u64 {
    // Safety: the call runs.
    let host_call = unsafe { find_call(call_host) };
    let thrown_class = match stop_kind {
        StopKind::PlainError => ThrownClass::Error,
        StopKind::TypeError => ThrownClass::TypeError,
        StopKind::ValueError => ThrownClass::ValueError,
        StopKind::ArgumentCountError => ThrownClass::ArgumentCountError,
    };
    // Safety: as above.
    unsafe {
        extension_place::stop_call(
            host_call.call_place,
            Some(thrown_class),
            &|message_writer| {
                if let Some(argument_index) = argument_index {
                    host_call.write_argument_start(argument_index, message_writer)?;
                    message_writer.write_str(" ")?;
                }
                message_writer.write_fmt(message_text)
            },
        )
    }
}

#[unsafe(no_mangle)]
unsafe fn nphp_host_stop_memory(call_host: CallHost) -> u64 {
    // Safety: the call runs.
    unsafe { extension_place::stop_memory(find_call(call_host).call_place) }
}

#[unsafe(no_mangle)]
unsafe fn nphp_host_open_state(
    call_host: CallHost,
    state_size: usize,
    drop_state: DropState,
) -> Option<(NonNull<u8>, bool)> {
    // Safety: the call runs.
    unsafe { extension_place::open_state(find_call(call_host).call_place, state_size, drop_state) }
}

#[unsafe(no_mangle)]
unsafe fn nphp_host_read_setting(
    call_host: CallHost,
    setting_index: usize,
) -> Option<&'static [u8]> {
    // Safety: the call runs.
    unsafe { extension_place::read_setting(find_call(call_host).call_place, setting_index) }
}

#[unsafe(no_mangle)]
unsafe fn nphp_host_call_function(
    call_host: CallHost,
    argument_index: usize,
    argument_values: &mut [RawValue],
) -> ScriptResult {
    // Safety: the call runs; the values' uses are handed over.
    unsafe {
        let host_call = find_call(call_host);
        assert!(
            host_call.function_facts.calls_script,
            "only a function whose description says so calls the script"
        );
        extension_place::call_function(
            host_call,
            host_call.callable_numbers[argument_index],
            argument_values,
        )
    }
}

#[unsafe(no_mangle)]
unsafe fn nphp_host_list_extensions(call_host: CallHost) -> &'static [LoadedExtension] {
    // Safety: the call runs.
    unsafe { extension_place::list_extensions(find_call(call_host).call_place) }
}

/// The two sides agree on the routines' types: the names of one are found
/// in the other when nphp is linked.
const _: EngineRoutines = EngineRoutines {
    nphp_host_view_value,
    nphp_host_share_value,
    nphp_host_release_value,
    nphp_host_count_items,
    nphp_host_check_list,
    nphp_host_find_item,
    nphp_host_read_place,
    nphp_host_create_plain,
    nphp_host_create_text,
    nphp_host_append_text,
    nphp_host_create_array,
    nphp_host_set_item,
    nphp_host_share_argument,
    nphp_host_keep_message,
    nphp_host_stop_call,
    nphp_host_stop_memory,
    nphp_host_open_state,
    nphp_host_read_setting,
    nphp_host_call_function,
    nphp_host_list_extensions,
};
