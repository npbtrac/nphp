//! PHP's functions that show what a value is (epic 20, story 2), written
//! once for both modes: `var_dump`, `print_r` and `var_export`. Arrays
//! inside arrays are walked with no call for each, so no depth of them
//! takes the stack.

use crate::array_blocks::{ArrayKey, ArrayView, WalkStack, WalkedPair};
use crate::float_functions::cut_fraction;
use crate::php_messages::write_exact_float;
use crate::text_maker::{TextMaker, fail_text};
use crate::value_rules::*;

/// Which function shows the value.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum PrintForm {
    /// `var_dump`.
    TypedValue,
    /// `print_r`.
    PlainText,
    /// `var_export`.
    ScriptCode,
}

/// What of an array's walk is done to it.
#[derive(Clone, Copy, PartialEq)]
enum PrintPlace {
    ArrayStart,
    ArrayEnd,
}

/// Shows `value_view` in `text_maker`; `note_recursion` is told of an array
/// inside itself.
pub(crate) fn print_value(
    text_maker: &mut TextMaker<'_>,
    print_form: PrintForm,
    value_view: ValueView<'_>,
    mut note_recursion: impl FnMut(),
) -> Result<(), FunctionFailure<'static>> {
    let ValueView::ArrayItems(array_view) = value_view else {
        return print_single(text_maker, print_form, value_view, false);
    };
    // How far the lines of the array that is walked are moved to the right.
    let mut indent_width = 0;
    print_edge(
        text_maker,
        print_form,
        array_view,
        (PrintPlace::ArrayStart, 0),
    );
    let mut walk_stack = WalkStack::create_stack(WalkedPair::create_pair(array_view, array_view));
    while let Some(walked_pair) = walk_stack.find_last() {
        let walked_view = walked_pair.left_view;
        let Some(place_index) = walked_view.find_next_place(walked_pair.place_index) else {
            walk_stack.leave_pair();
            print_edge(
                text_maker,
                print_form,
                walked_view,
                (PrintPlace::ArrayEnd, indent_width),
            );
            if walk_stack.find_last().is_some() {
                end_element(text_maker, print_form);
                indent_width -= print_form.find_step();
            }
            continue;
        };
        walked_pair.place_index = place_index + 1;
        let Some(element_item) = walked_view.find_place_element(place_index) else {
            continue;
        };
        print_key(
            text_maker,
            print_form,
            walked_view.find_place_key(place_index),
            indent_width,
        );
        let is_shared = element_item
            .view_reference()
            .is_some_and(|reference_value| !reference_value.is_used_once());
        let element_view = element_item.see_through().view_value();
        let ValueView::ArrayItems(inner_view) = element_view else {
            if print_form == PrintForm::TypedValue {
                text_maker.push_repeated(b' ', indent_width + 2);
            }
            print_single(text_maker, print_form, element_view, is_shared)?;
            end_element(text_maker, print_form);
            continue;
        };
        let is_inside = walk_stack.is_inside(inner_view);
        let inner_width = indent_width + print_form.find_step();
        if print_form == PrintForm::TypedValue {
            text_maker.push_repeated(b' ', inner_width);
        }
        if is_inside {
            note_recursion();
            text_maker.push_bytes(match print_form {
                PrintForm::PlainText => b"Array\n *RECURSION*",
                PrintForm::ScriptCode => b"NULL",
                PrintForm::TypedValue => b"*RECURSION*\n",
            });
            end_element(text_maker, print_form);
            continue;
        }
        if is_shared && print_form == PrintForm::TypedValue {
            text_maker.push_byte(b'&');
        }
        print_edge(
            text_maker,
            print_form,
            inner_view,
            (PrintPlace::ArrayStart, inner_width),
        );
        indent_width = inner_width;
        if !walk_stack.push_pair(WalkedPair::create_pair(inner_view, inner_view))
            || text_maker.has_failed()
        {
            return Err(fail_text());
        }
    }
    Ok(())
}

impl PrintForm {
    /// How much further to the right the lines of an array in another are.
    fn find_step(self) -> usize {
        match self {
            PrintForm::PlainText => 8,
            _ => 2,
        }
    }
}

/// How an array starts or ends, and at what distance from the left.
fn print_edge(
    text_maker: &mut TextMaker<'_>,
    print_form: PrintForm,
    array_view: ArrayView<'_>,
    (print_place, indent_width): (PrintPlace, usize),
) {
    let is_start = print_place == PrintPlace::ArrayStart;
    match print_form {
        PrintForm::TypedValue => {
            if is_start {
                text_maker.push_bytes(b"array(");
                text_maker.push_integer(array_view.count_elements() as i64);
                text_maker.push_bytes(b") {\n");
            } else {
                text_maker.push_repeated(b' ', indent_width);
                text_maker.push_bytes(b"}\n");
            }
        }
        PrintForm::PlainText => {
            if is_start {
                text_maker.push_bytes(b"Array\n");
            }
            text_maker.push_repeated(b' ', indent_width);
            text_maker.push_bytes(if is_start { b"(\n" } else { b")\n" });
        }
        PrintForm::ScriptCode => {
            if is_start && indent_width > 0 {
                text_maker.push_byte(b'\n');
            }
            text_maker.push_repeated(b' ', indent_width);
            text_maker.push_bytes(if is_start { b"array (\n" } else { b")" });
        }
    }
}

/// What follows an element of an array.
fn end_element(text_maker: &mut TextMaker<'_>, print_form: PrintForm) {
    match print_form {
        PrintForm::PlainText => text_maker.push_byte(b'\n'),
        PrintForm::ScriptCode => text_maker.push_bytes(b",\n"),
        PrintForm::TypedValue => {}
    }
}

/// The line of an element's key, or how its line starts.
fn print_key(
    text_maker: &mut TextMaker<'_>,
    print_form: PrintForm,
    array_key: ArrayKey<'_>,
    indent_width: usize,
) {
    let (start_width, key_start, key_end): (usize, &[u8], &[u8]) = match (print_form, array_key) {
        (PrintForm::TypedValue, ArrayKey::WholeNumber(_)) => (2, b"[", b"]=>\n"),
        (PrintForm::TypedValue, ArrayKey::TextKey(_)) => (2, b"[\"", b"\"]=>\n"),
        (PrintForm::PlainText, _) => (4, b"[", b"] => "),
        (PrintForm::ScriptCode, _) => (2, b"", b" => "),
    };
    text_maker.push_repeated(b' ', indent_width + start_width);
    text_maker.push_bytes(key_start);
    match array_key {
        ArrayKey::WholeNumber(key_number) => text_maker.push_integer(key_number),
        ArrayKey::TextKey(key_bytes) if print_form == PrintForm::ScriptCode => {
            print_quoted(text_maker, key_bytes);
        }
        ArrayKey::TextKey(key_bytes) => text_maker.push_bytes(key_bytes),
    }
    text_maker.push_bytes(key_end);
}

/// A string as PHP's code has it.
fn print_quoted(text_maker: &mut TextMaker<'_>, text_bytes: &[u8]) {
    text_maker.push_byte(b'\'');
    for plain_bytes in
        text_bytes.split_inclusive(|&text_byte| matches!(text_byte, b'\'' | b'\\' | 0))
    {
        match plain_bytes.split_last() {
            Some((&0, before_bytes)) => {
                text_maker.push_bytes(before_bytes);
                text_maker.push_bytes(b"' . \"\\0\" . '");
            }
            Some((&last_byte @ (b'\'' | b'\\'), before_bytes)) => {
                text_maker.push_bytes(before_bytes);
                text_maker.push_bytes(&[b'\\', last_byte]);
            }
            _ => text_maker.push_bytes(plain_bytes),
        }
    }
    text_maker.push_byte(b'\'');
}

/// A value that is no array.
fn print_single(
    text_maker: &mut TextMaker<'_>,
    print_form: PrintForm,
    value_view: ValueView<'_>,
    is_shared: bool,
) -> Result<(), FunctionFailure<'static>> {
    if let ValueView::ClosureItem(_) = value_view {
        return Err(FunctionFailure::MissingForm(match print_form {
            PrintForm::TypedValue => "var_dump() of an object",
            PrintForm::PlainText => "print_r() of an object",
            PrintForm::ScriptCode => "var_export() of an object",
        }));
    }
    match print_form {
        PrintForm::PlainText => print_plain(text_maker, value_view),
        PrintForm::ScriptCode => print_code(text_maker, value_view),
        PrintForm::TypedValue => {
            if is_shared {
                text_maker.push_byte(b'&');
            }
            print_typed(text_maker, value_view);
        }
    }
    Ok(())
}

/// As `echo` prints it, with no warning for NAN.
fn print_plain(text_maker: &mut TextMaker<'_>, value_view: ValueView<'_>) {
    match value_view {
        ValueView::TextBytes(text_bytes) => text_maker.push_bytes(text_bytes),
        ValueView::IntegerNumber(integer_value) => text_maker.push_integer(integer_value),
        ValueView::BooleanValue(true) => text_maker.push_byte(b'1'),
        ValueView::FloatNumber(float_value) => {
            let mut float_buffer = FloatBuffer::default();
            text_maker.push_bytes(format_float(float_value, &mut float_buffer).unwrap_or(b"NAN"));
        }
        _ => {}
    }
}

fn print_code(text_maker: &mut TextMaker<'_>, value_view: ValueView<'_>) {
    match value_view {
        ValueView::BooleanValue(boolean_value) => {
            text_maker.push_bytes(if boolean_value { b"true" } else { b"false" });
        }
        // Read back, the number itself would be a float.
        ValueView::IntegerNumber(i64::MIN) => text_maker.push_bytes(b"-9223372036854775807-1"),
        ValueView::IntegerNumber(integer_value) => text_maker.push_integer(integer_value),
        ValueView::FloatNumber(float_value) => {
            let _ = write_exact_float(float_value, text_maker);
            // A whole number shown with no `E` gets `.0`, so that it stays
            // a float.
            if float_value.is_finite()
                && float_value == cut_fraction(float_value)
                && float_value.abs() < 1e17
            {
                text_maker.push_bytes(b".0");
            }
        }
        ValueView::TextBytes(text_bytes) => print_quoted(text_maker, text_bytes),
        _ => text_maker.push_bytes(b"NULL"),
    }
}

fn print_typed(text_maker: &mut TextMaker<'_>, value_view: ValueView<'_>) {
    match value_view {
        ValueView::BooleanValue(boolean_value) => {
            text_maker.push_bytes(if boolean_value {
                b"bool(true)\n"
            } else {
                b"bool(false)\n"
            });
        }
        ValueView::IntegerNumber(integer_value) => {
            text_maker.push_bytes(b"int(");
            text_maker.push_integer(integer_value);
            text_maker.push_bytes(b")\n");
        }
        ValueView::FloatNumber(float_value) => {
            text_maker.push_bytes(b"float(");
            let _ = write_exact_float(float_value, text_maker);
            text_maker.push_bytes(b")\n");
        }
        ValueView::TextBytes(text_bytes) => {
            text_maker.push_bytes(b"string(");
            text_maker.push_integer(text_bytes.len() as i64);
            text_maker.push_bytes(b") \"");
            text_maker.push_bytes(text_bytes);
            text_maker.push_bytes(b"\"\n");
        }
        _ => text_maker.push_bytes(b"NULL\n"),
    }
}
