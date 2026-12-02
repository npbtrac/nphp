//! `RegexIterator` and `RecursiveRegexIterator`, ported from php-src's
//! `ext/spl/spl_iterators.c`. They are dual iterators (see
//! `dual_iterator.rs`) whose `accept()` matches the current value or key.
//!
//! The matching calls the pcre extension's own `preg_match()`,
//! `preg_match_all()`, `preg_split()` and `preg_replace()`, so the
//! results are PHP's. The constructor compiles the pattern with the pcre
//! extension, turning its warning into an `InvalidArgumentException` as
//! php-src does.

use nphp_ext_api::{
    NativeContext, NativeContextShortcut, NativeError, NativeHandler, NativeResult, PhpReference,
    PhpString, PhpValue,
};

use crate::dual_iterator::{
    DualKind, RegexSetting, check_first_construct, downcast_dual, read_checked_dual,
    read_inner_child, read_object_parameter, read_this_dual, run_inner_has_child,
};

/// `RegexIterator::USE_KEY`.
const USE_KEY_FLAG: i64 = 1;
/// `RegexIterator::INVERT_MATCH`.
const INVERT_MATCH_FLAG: i64 = 2;
/// `RegexIterator::MATCH`.
const MATCH_MODE: i64 = 0;
/// `RegexIterator::GET_MATCH`.
const GET_MATCH_MODE: i64 = 1;
/// `RegexIterator::ALL_MATCHES`.
const ALL_MATCHES_MODE: i64 = 2;
/// `RegexIterator::SPLIT`.
const SPLIT_MODE: i64 = 3;
/// `RegexIterator::REPLACE`.
const REPLACE_MODE: i64 = 4;
/// One past the last mode.
const MODE_LIMIT: i64 = 5;

const MODE_ERROR_TEXT: &str = "must be RegexIterator::MATCH, RegexIterator::GET_MATCH, \
     RegexIterator::ALL_MATCHES, RegexIterator::SPLIT, or RegexIterator::REPLACE";

pub(crate) const REGEX_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("RegexIterator", "__construct", run_regex_construct),
    ("RegexIterator", "accept", run_regex_accept),
    ("RegexIterator", "getMode", run_regex_get_mode),
    ("RegexIterator", "setMode", run_regex_set_mode),
    ("RegexIterator", "getFlags", run_regex_get_flags),
    ("RegexIterator", "setFlags", run_regex_set_flags),
    ("RegexIterator", "getRegex", run_regex_get_regex),
    ("RegexIterator", "getPregFlags", run_regex_get_preg_flags),
    ("RegexIterator", "setPregFlags", run_regex_set_preg_flags),
    (
        "RecursiveRegexIterator",
        "__construct",
        run_recursive_regex_construct,
    ),
    (
        "RecursiveRegexIterator",
        "accept",
        run_recursive_regex_accept,
    ),
    ("RecursiveRegexIterator", "hasChildren", run_inner_has_child),
    (
        "RecursiveRegexIterator",
        "getChildren",
        run_recursive_regex_get_child,
    ),
];

fn run_regex_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    construct_regex(native_context, "RegexIterator", DualKind::Regex)
}

fn run_recursive_regex_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    construct_regex(
        native_context,
        "RecursiveRegexIterator",
        DualKind::RecursiveRegex,
    )
}

/// `RegexIterator::__construct(Iterator $iterator, string $pattern, int
/// $mode = MATCH, int $flags = 0, int $pregFlags = 0)`.
fn construct_regex(
    native_context: &mut dyn NativeContext,
    base_class_name: &str,
    dual_kind: DualKind,
) -> NativeResult {
    let (_, native_payload) = read_this_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    check_first_construct(dual_payload, base_class_name)?;
    let inner_object = read_object_parameter(native_context, 0);
    let regex_pattern = native_context.read_string_argument(1);
    let regex_mode = native_context.read_int_argument(2);
    let regex_flags = native_context.read_int_argument(3);
    let preg_flags = native_context.read_int_argument(4);
    if !(0..MODE_LIMIT).contains(&regex_mode) {
        return Err(native_context.create_argument_error("ValueError", 3, "mode", MODE_ERROR_TEXT));
    }
    // The compiler's warning is an exception here.
    let old_class = native_context.replace_error_handling(Some("InvalidArgumentException"));
    let compiled_pattern =
        nphp_ext_pcre::compile_pattern(native_context, regex_pattern.get_byte_slice());
    native_context.replace_error_handling(old_class.as_deref());
    if compiled_pattern.is_none() {
        return Err(NativeError::create_throw(
            "InvalidArgumentException",
            "Invalid regular expression",
        ));
    }
    dual_payload.dual_state.borrow_mut().regex_setting = Some(RegexSetting {
        regex_pattern,
        regex_mode,
        regex_flags,
        preg_flags,
    });
    dual_payload.begin_inner(native_context, dual_kind, inner_object)?;
    Ok(PhpValue::Null)
}

/// The iterator's settings (set by the constructor).
fn read_regex_setting(native_context: &mut dyn NativeContext) -> Result<RegexSetting, NativeError> {
    let (_, native_payload) = read_checked_dual(native_context)?;
    let regex_setting = downcast_dual(&native_payload)
        .dual_state
        .borrow()
        .regex_setting
        .clone();
    regex_setting.ok_or_else(crate::dual_iterator::create_invalid_state_error)
}

/// Changes the iterator's settings.
fn update_regex_setting(
    native_context: &mut dyn NativeContext,
    update_setting: impl FnOnce(&mut RegexSetting),
) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    if let Some(regex_setting) = downcast_dual(&native_payload)
        .dual_state
        .borrow_mut()
        .regex_setting
        .as_mut()
    {
        update_setting(regex_setting);
    }
    Ok(PhpValue::Null)
}

/// A `preg_*` function's count: false (an error) counts 0.
fn read_match_count(count_value: &PhpValue) -> i64 {
    match count_value.resolve_reference() {
        PhpValue::Int(match_count) => match_count,
        _ => 0,
    }
}

/// `RegexIterator::accept()`: matches the current value (or key with
/// `USE_KEY`), and in the modes that give a result, makes it the current
/// value (or key).
fn run_regex_accept(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_checked_dual(native_context)?;
    let dual_payload = downcast_dual(&native_payload);
    let regex_setting = read_regex_setting(native_context)?;
    let (current_value, current_key) = {
        let dual_state = dual_payload.dual_state.borrow();
        (
            dual_state.current_value.clone(),
            dual_state.current_key.clone(),
        )
    };
    let Some(current_value) = current_value else {
        return Ok(PhpValue::Bool(false));
    };
    let subject_text = if regex_setting.regex_flags & USE_KEY_FLAG != 0 {
        native_context.convert_to_string(&current_key.unwrap_or(PhpValue::Null))?
    } else {
        if matches!(current_value, PhpValue::Array(_)) {
            return Ok(PhpValue::Bool(false));
        }
        native_context.convert_to_string(&current_value)?
    };
    let pattern_value = PhpValue::String(regex_setting.regex_pattern.clone());
    let subject_value = PhpValue::String(subject_text);
    let is_accepted = match regex_setting.regex_mode {
        MATCH_MODE => {
            let match_result = native_context.call_value(
                &PhpValue::from("preg_match"),
                vec![pattern_value, subject_value],
            )?;
            read_match_count(&match_result) > 0
        }
        GET_MATCH_MODE | ALL_MATCHES_MODE => {
            dual_payload.dual_state.borrow_mut().current_value = None;
            let function_name = if regex_setting.regex_mode == ALL_MATCHES_MODE {
                "preg_match_all"
            } else {
                "preg_match"
            };
            let match_reference = PhpReference::create_reference(PhpValue::Null);
            let match_result = native_context.call_value(
                &PhpValue::from(function_name),
                vec![
                    pattern_value,
                    subject_value,
                    PhpValue::Reference(match_reference.clone()),
                    PhpValue::Int(regex_setting.preg_flags),
                    PhpValue::Int(0),
                ],
            );
            dual_payload.dual_state.borrow_mut().current_value = Some(match_reference.get_value());
            read_match_count(&match_result?) > 0
        }
        SPLIT_MODE => {
            dual_payload.dual_state.borrow_mut().current_value = None;
            let split_value = native_context.call_value(
                &PhpValue::from("preg_split"),
                vec![
                    pattern_value,
                    subject_value,
                    PhpValue::Int(-1),
                    PhpValue::Int(regex_setting.preg_flags),
                ],
            )?;
            let piece_count = match &split_value {
                PhpValue::Array(piece_array) => piece_array.get_length(),
                _ => 0,
            };
            dual_payload.dual_state.borrow_mut().current_value = Some(split_value);
            piece_count > 1
        }
        REPLACE_MODE => {
            let replacement_value = this_object
                .read_property(&PhpString::from("replacement"))
                .map(|property_value| property_value.resolve_reference())
                .unwrap_or(PhpValue::Null);
            let replacement_text = native_context.convert_to_string(&replacement_value)?;
            let count_reference = PhpReference::create_reference(PhpValue::Int(0));
            let replaced_value = native_context.call_value(
                &PhpValue::from("preg_replace"),
                vec![
                    pattern_value,
                    PhpValue::String(replacement_text),
                    subject_value,
                    PhpValue::Int(-1),
                    PhpValue::Reference(count_reference.clone()),
                ],
            )?;
            if !matches!(replaced_value, PhpValue::String(_)) {
                return Ok(PhpValue::Bool(false));
            }
            {
                let mut dual_state = dual_payload.dual_state.borrow_mut();
                if regex_setting.regex_flags & USE_KEY_FLAG != 0 {
                    dual_state.current_key = Some(replaced_value);
                } else {
                    dual_state.current_value = Some(replaced_value);
                }
            }
            read_match_count(&count_reference.get_value()) > 0
        }
        _ => false,
    };
    Ok(PhpValue::Bool(
        is_accepted != (regex_setting.regex_flags & INVERT_MATCH_FLAG != 0),
    ))
}

/// `RegexIterator::getMode()`.
fn run_regex_get_mode(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(
        read_regex_setting(native_context)?.regex_mode,
    ))
}

/// `RegexIterator::setMode(int $mode)`.
fn run_regex_set_mode(native_context: &mut dyn NativeContext) -> NativeResult {
    let regex_mode = native_context.read_int_argument(0);
    if !(0..MODE_LIMIT).contains(&regex_mode) {
        return Err(native_context.create_argument_error("ValueError", 1, "mode", MODE_ERROR_TEXT));
    }
    update_regex_setting(native_context, |regex_setting| {
        regex_setting.regex_mode = regex_mode;
    })
}

/// `RegexIterator::getFlags()`.
fn run_regex_get_flags(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(
        read_regex_setting(native_context)?.regex_flags,
    ))
}

/// `RegexIterator::setFlags(int $flags)`.
fn run_regex_set_flags(native_context: &mut dyn NativeContext) -> NativeResult {
    let regex_flags = native_context.read_int_argument(0);
    update_regex_setting(native_context, |regex_setting| {
        regex_setting.regex_flags = regex_flags;
    })
}

/// `RegexIterator::getRegex()`.
fn run_regex_get_regex(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::String(
        read_regex_setting(native_context)?.regex_pattern,
    ))
}

/// `RegexIterator::getPregFlags()`.
fn run_regex_get_preg_flags(native_context: &mut dyn NativeContext) -> NativeResult {
    Ok(PhpValue::Int(
        read_regex_setting(native_context)?.preg_flags,
    ))
}

/// `RegexIterator::setPregFlags(int $pregFlags)`.
fn run_regex_set_preg_flags(native_context: &mut dyn NativeContext) -> NativeResult {
    let preg_flags = native_context.read_int_argument(0);
    update_regex_setting(native_context, |regex_setting| {
        regex_setting.preg_flags = preg_flags;
    })
}

/// `RecursiveRegexIterator::accept()`: a non-empty array is accepted (the
/// children); anything else is matched by `RegexIterator::accept()`.
fn run_recursive_regex_accept(native_context: &mut dyn NativeContext) -> NativeResult {
    let (_, native_payload) = read_checked_dual(native_context)?;
    let current_value = downcast_dual(&native_payload)
        .dual_state
        .borrow()
        .current_value
        .clone();
    match current_value {
        None => Ok(PhpValue::Bool(false)),
        Some(PhpValue::Array(value_array)) => Ok(PhpValue::Bool(value_array.get_length() > 0)),
        Some(_) => run_regex_accept(native_context),
    }
}

/// `RecursiveRegexIterator::getChildren()`: the inner iterator's
/// children, with the same pattern and settings.
fn run_recursive_regex_get_child(native_context: &mut dyn NativeContext) -> NativeResult {
    let (this_object, native_payload) = read_checked_dual(native_context)?;
    let child_value = read_inner_child(native_context, downcast_dual(&native_payload))?;
    let regex_setting = read_regex_setting(native_context)?;
    let class_name = this_object.get_class_name().convert_to_lossy_text();
    Ok(PhpValue::Object(native_context.create_object(
        &class_name,
        vec![
            child_value,
            PhpValue::String(regex_setting.regex_pattern),
            PhpValue::Int(regex_setting.regex_mode),
            PhpValue::Int(regex_setting.regex_flags),
            PhpValue::Int(regex_setting.preg_flags),
        ],
    )?))
}
