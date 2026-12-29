//! The checks of the types of parameters and returned values in a
//! compiled program (epic 19, story 2): part of the runtime's piece for
//! types.
//!
//! The code tests a value's type itself, and calls [`nphp_check_type`]
//! only for a value of none of the types: it is converted by PHP's rules,
//! or stops the script.
//!
//! The record nphp writes for a check (little-endian numbers of 4 bytes):
//! the types ([`TypeSet`]'s number), whose rules it follows
//! ([`StrictRule`]), the parameter's number, counted from 1 (0 for what a
//! function returns), the lengths of the function's name and of the
//! parameter's, 0; then the address of the check's place (8 bytes) and the
//! names' bytes.

use core::fmt::Write;

use crate::native_layout::{CALL_RULE_ADDRESS, FALSE_TAG, FLOAT_TAG, INTEGER_TAG, TRUE_TAG};
use crate::php_messages::{NoticeList, ThrownClass};
use crate::call_places::{
    CallOrigin, PATH_END, PATH_START, find_call_origin, is_strict_place, read_inline_place, read_place,
};
use crate::value_cells::{
    STOP_PLACE_MARK, ValueCell, keep_notices, release_value, view_cell, write_stop, write_text,
};
use crate::value_rules::{
    CallFailure, NumberValue, ValueBuffer, ValueView, find_given_name, format_integer,
    write_lossy_text,
};
use crate::value_types::{
    CallPlace, CallRule, RefusedValue, StrictRule, TypeOutcome, TypeSet, convert_typed_value,
    PlainConversion, find_plain_conversion, write_type_refusal,
};

/// The head of a check's record, and of that of a call with too few
/// values, with how many the function needs for the types' number, and how
/// many parameters it has for the rules'.
#[repr(C)]
pub struct TypeRecord {
    type_number: u32,
    rule_number: u32,
    argument_number: u32,
    function_length: u32,
    parameter_length: u32,
    unused_field: u32,
    place_record: *const u8,
}

/// `target = source`, a value of none of the types of a check: converted,
/// with 0 (PHP's warnings for it are kept), or the length of the message
/// of PHP's TypeError, in which a path is marked as nphp marks those it
/// writes ([`PATH_START`]).
///
/// # Safety
/// Both are cells, the source with a value; the record is one nphp wrote;
/// `frame_pointer` is the frame of the code that checks.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_check_type(
    source_cell: *const ValueCell,
    target_cell: *mut ValueCell,
    type_record: *const TypeRecord,
    frame_pointer: u64,
) -> u64 {
    // Safety: the record and the cell are the program's.
    let (check_record, source_view) = unsafe { (&*type_record, view_cell(source_cell)) };
    let type_set = TypeSet::create_set(check_record.type_number as u16);
    let is_loose = check_record.rule_number == StrictRule::NeverStrict as u32;
    if let Some(plain_conversion) = find_plain_conversion(type_set, source_view, is_loose) {
        let (cell_payload, cell_tag) = match plain_conversion {
            PlainConversion::BecomesDigits(whole_number) => {
                let mut integer_buffer = [0; 20];
                let digit_bytes = format_integer(whole_number, &mut integer_buffer);
                // Safety: the digits are in the buffer, not in the target.
                return unsafe { write_text(target_cell, digit_bytes) };
            }
            PlainConversion::BecomesNumber(NumberValue::IntegerNumber(whole_number)) => {
                (whole_number as u64, INTEGER_TAG)
            }
            PlainConversion::BecomesNumber(NumberValue::FloatNumber(float_number)) => {
                (float_number.to_bits(), FLOAT_TAG)
            }
        };
        // Safety: the source's view, maybe of the same cell, is not used
        // any more.
        unsafe { put_number(target_cell, cell_payload, cell_tag) };
        return 0;
    }
    let is_strict = match check_record.rule_number {
        rule_number if rule_number == StrictRule::NeverStrict as u32 => false,
        rule_number if rule_number == StrictRule::AlwaysStrict as u32 => true,
        // Safety: the check of a parameter is in its function's frame.
        _ => match unsafe { find_call_origin(frame_pointer) } {
            // Safety: the origin's place is not null.
            CallOrigin::ScriptCode(call_place) => unsafe { is_strict_place(call_place) },
            // Safety: the field is in the program's memory.
            CallOrigin::EvalCode => {
                CallRule::find_rule(unsafe { *(CALL_RULE_ADDRESS as *const u64) })
                    == CallRule::StrictCode
            }
            CallOrigin::PhpFunction => false,
        },
    };
    let mut value_buffer = ValueBuffer::default();
    let notice_list = NoticeList::default();
    let converted_view = match convert_typed_value(
        type_set,
        source_view,
        is_strict,
        &mut value_buffer,
        &notice_list,
    ) {
        TypeOutcome::BecomesValue(converted_view) => converted_view,
        TypeOutcome::IsRefused => {
            // Safety: as this function's contract.
            return unsafe {
                write_refused_type(type_record, (type_set, source_view), frame_pointer)
            };
        }
    };
    keep_notices(&notice_list);
    let (cell_payload, cell_tag) = match converted_view {
        ValueView::IntegerNumber(integer_value) => (integer_value as u64, INTEGER_TAG),
        ValueView::FloatNumber(float_value) => (float_value.to_bits(), FLOAT_TAG),
        ValueView::BooleanValue(boolean_value) => {
            (0, if boolean_value { TRUE_TAG } else { FALSE_TAG })
        }
        ValueView::TextBytes(text_bytes) => {
            // Safety: the text is in the buffer, not in the target.
            return unsafe { write_text(target_cell, text_bytes) };
        }
        ValueView::NullValue | ValueView::ArrayItems(_) | ValueView::ClosureItem(_) => {
            unreachable!("a conversion gives a number, a boolean or a string")
        }
    };
    // Safety: the source's view, maybe of the same cell, is not used any
    // more.
    unsafe { put_number(target_cell, cell_payload, cell_tag) };
    0
}

/// `target` = a value that holds no memory of its own.
///
/// # Safety
/// The cell is the program's; nothing still looks at its value.
unsafe fn put_number(target_cell: *mut ValueCell, cell_payload: u64, cell_tag: u8) {
    // Safety: as this function's contract.
    unsafe {
        release_value(target_cell);
        (*target_cell) = ValueCell {
            cell_payload,
            cell_tag: u64::from(cell_tag),
        };
    }
}

/// Writes PHP's TypeError for a value a check refuses; gives its length.
///
/// # Safety
/// As [`nphp_check_type`].
#[cold]
#[inline(never)]
unsafe fn write_refused_type(
    type_record: *const TypeRecord,
    (type_set, source_view): (TypeSet, ValueView<'_>),
    frame_pointer: u64,
) -> u64 {
    // Safety: the names' bytes follow the record's head.
    let (check_record, function_name, parameter_name) = unsafe {
        let check_record = &*type_record;
        let name_start = type_record.add(1) as *const u8;
        let function_length = check_record.function_length as usize;
        (
            check_record,
            core::slice::from_raw_parts(name_start, function_length),
            core::slice::from_raw_parts(
                name_start.add(function_length),
                check_record.parameter_length as usize,
            ),
        )
    };
    let given_name = find_given_name(source_view);
    write_stop(ThrownClass::TypeError as u8, |message_writer| {
        if check_record.argument_number == 0 {
            return write_type_refusal(
                function_name,
                RefusedValue::ReturnedValue,
                (type_set, given_name),
                message_writer,
            );
        }
        // Safety: the record's place is one nphp wrote, and so is that of
        // the call.
        let place_item = unsafe {
            let (_, _, inline_record) = read_place(check_record.place_record);
            if inline_record.is_null() {
                find_origin_place(frame_pointer)
            } else {
                OriginPlace::KnownPlace(read_inline_place(inline_record))
            }
        };
        let refused_value = RefusedValue::GivenArgument {
            argument_number: check_record.argument_number,
            parameter_name,
            call_place: match place_item {
                OriginPlace::NoPlace => CallPlace::PhpItself,
                _ => CallPlace::MarkByte(STOP_PLACE_MARK),
            },
        };
        let mut place_writer = PlaceWriter {
            message_writer,
            place_item,
        };
        write_type_refusal(
            function_name,
            refused_value,
            (type_set, given_name),
            &mut place_writer,
        )
    })
}

/// The message of PHP's ArgumentCountError in the function that runs,
/// whose call gave no value to the parameter of the record.
///
/// # Safety
/// As [`nphp_check_type`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nphp_refuse_few(type_record: *const TypeRecord, frame_pointer: u64) -> u64 {
    // Safety: the name's bytes follow the record's head; the frame is a
    // running function's.
    let (check_record, function_name, place_item) = unsafe {
        let check_record = &*type_record;
        let name_start = type_record.add(1) as *const u8;
        (
            check_record,
            core::slice::from_raw_parts(name_start, check_record.function_length as usize),
            find_origin_place(frame_pointer),
        )
    };
    let (required_count, parameter_count) = (check_record.type_number, check_record.rule_number);
    write_stop(ThrownClass::ArgumentCountError as u8, |message_writer| {
        let call_failure = CallFailure::find_few_failure(required_count, parameter_count);
        let mut place_writer = PlaceWriter {
            message_writer,
            place_item,
        };
        write!(place_writer, "Too few arguments to function ")?;
        write_lossy_text(function_name, &mut place_writer)?;
        write!(place_writer, "(), {} passed", check_record.argument_number - 1)?;
        if !matches!(place_item, OriginPlace::NoPlace) {
            place_writer.write_str(" in ")?;
            place_writer.write_str(char::from(STOP_PLACE_MARK).encode_utf8(&mut [0; 4]))?;
        }
        write!(
            place_writer,
            "{}{required_count} expected",
            call_failure.find_count_words()
        )
    })
}

/// Where the call of a function was made, for the message of an error.
#[derive(Clone, Copy)]
enum OriginPlace<'record> {
    /// The path below the root and the line of the script's code.
    KnownPlace((&'record [u8], u32)),
    /// Code from `eval`: the interpreter that runs it puts the place where
    /// the message has [`STOP_PLACE_MARK`].
    EvalPlace,
    /// PHP itself made the call.
    NoPlace,
}

/// Where the call of the function of this frame was made.
///
/// # Safety
/// As [`find_call_origin`].
unsafe fn find_origin_place<'record>(frame_pointer: u64) -> OriginPlace<'record> {
    // Safety: as this function's contract; the place is one nphp wrote.
    unsafe {
        match find_call_origin(frame_pointer) {
            CallOrigin::ScriptCode(call_place) => {
                let (call_line, call_part, _) = read_place(call_place);
                OriginPlace::KnownPlace((call_part, call_line))
            }
            CallOrigin::EvalCode
                if CallRule::find_rule(*(CALL_RULE_ADDRESS as *const u64))
                    != CallRule::InternalCall =>
            {
                OriginPlace::EvalPlace
            }
            CallOrigin::EvalCode | CallOrigin::PhpFunction => OriginPlace::NoPlace,
        }
    }
}

/// Writes a message with the place of its call where it has
/// [`STOP_PLACE_MARK`], its path marked.
struct PlaceWriter<'message> {
    message_writer: &'message mut crate::value_cells::MessageWriter,
    place_item: OriginPlace<'message>,
}

impl Write for PlaceWriter<'_> {
    fn write_str(&mut self, written_text: &str) -> core::fmt::Result {
        match self.place_item {
            OriginPlace::KnownPlace((call_part, call_line))
                if written_text.as_bytes() == [STOP_PLACE_MARK] =>
            {
                self.message_writer.write_bytes(&[PATH_START])?;
                self.message_writer.write_bytes(call_part)?;
                self.message_writer.write_bytes(&[PATH_END])?;
                write!(self.message_writer, " on line {call_line}")
            }
            _ => self.message_writer.write_str(written_text),
        }
    }
}
