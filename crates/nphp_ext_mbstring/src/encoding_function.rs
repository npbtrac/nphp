//! The mbstring functions about encodings and settings:
//! `mb_convert_encoding()`, `mb_detect_encoding()`, `mb_list_encodings()`,
//! `mb_internal_encoding()`, `mb_substitute_character()`, ..., and the
//! conversions to and from other forms: MIME headers, kana and numeric
//! entities (php-src's `PHP_FUNCTION`s in `mbstring.c`).

use nphp_ext_api::{
    ArrayKey, NativeContext, NativeContextShortcut, NativeError, NativeHandler, NativeResult,
    PhpArray, PhpString, PhpValue, make_string_value,
};
use nphp_libmbfl_sys::{
    ILLEGAL_MODE_CHAR, ILLEGAL_MODE_ENTITY, ILLEGAL_MODE_LONG, ILLEGAL_MODE_NONE, KnownEncoding,
    TextEncoding, TextLanguage, convert_kana, decode_mime_header, decode_numeric_entity_text,
    encode_mime_header, encode_numeric_entity_text, get_default_kana_flags, guess_encoding,
    parse_kana_flags,
};

use crate::text_function::convert_counting_errors;
use crate::{
    LANGUAGE_SETTING, MbState, OverriddenSetting, OverrideValue, SubstitutionSetting,
    VALUE_ERROR_CLASS, VisitedReferenceSet, check_nesting_depth, find_detect_order,
    find_encoding_or_pass, find_http_output_encoding, find_internal_encoding, find_language,
    find_substitution, is_strict_detection, make_c_text, make_message_text,
    read_encoding_list_argument, read_setting_text, resolve_encoding_argument,
};

pub(crate) const ENCODING_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("mb_language", run_mb_language),
    ("mb_internal_encoding", run_mb_internal_encoding),
    ("mb_http_input", run_mb_http_input),
    ("mb_http_output", run_mb_http_output),
    ("mb_detect_order", run_mb_detect_order),
    ("mb_substitute_character", run_mb_substitute_character),
    ("mb_preferred_mime_name", run_mb_preferred_mime_name),
    ("mb_convert_encoding", run_mb_convert_encoding),
    ("mb_detect_encoding", run_mb_detect_encoding),
    ("mb_list_encodings", run_mb_list_encodings),
    ("mb_encoding_aliases", run_mb_encoding_aliases),
    ("mb_encode_mimeheader", run_mb_encode_mimeheader),
    ("mb_decode_mimeheader", run_mb_decode_mimeheader),
    ("mb_convert_kana", run_mb_convert_kana),
    ("mb_convert_variables", run_mb_convert_variables),
    ("mb_encode_numericentity", run_mb_encode_numericentity),
    ("mb_decode_numericentity", run_mb_decode_numericentity),
    ("mb_get_info", run_mb_get_info),
];

fn create_value_error(
    native_context: &dyn NativeContext,
    argument_number: usize,
    parameter_name: &str,
    error_text: &str,
) -> NativeError {
    native_context.create_argument_error(
        VALUE_ERROR_CLASS,
        argument_number,
        parameter_name,
        error_text,
    )
}

fn make_name_list_value(encoding_items: &[TextEncoding]) -> PhpValue {
    PhpValue::Array(PhpArray::create_list(
        encoding_items
            .iter()
            .map(|text_encoding| make_string_value(text_encoding.get_name().as_bytes()))
            .collect(),
    ))
}

/// `mb_language(?string $language = null): string|bool`
fn run_mb_language(native_context: &mut dyn NativeContext) -> NativeResult {
    let Some(language_name) = native_context.read_optional_string_argument(0) else {
        return Ok(make_string_value(
            find_language(native_context).get_name().as_bytes(),
        ));
    };
    let language_text =
        String::from_utf8_lossy(&make_c_text(language_name.get_byte_slice())).into_owned();
    if TextLanguage::find_by_name(&language_text).is_none() {
        native_context
            .get_extension_state()
            .get_state::<MbState>()
            .current_language = Some(OverrideValue::create_value(
            TextLanguage::find_by_name("neutral").expect("libmbfl knows the neutral language"),
            OverriddenSetting::Language,
        ));
        return Err(create_value_error(
            native_context,
            1,
            "language",
            &format!("must be a valid language, \"{language_text}\" given"),
        ));
    }
    native_context.write_ini_value(LANGUAGE_SETTING, &language_name);
    native_context
        .get_extension_state()
        .get_state::<MbState>()
        .current_language = None;
    Ok(PhpValue::Bool(true))
}

/// `mb_internal_encoding(?string $encoding = null): string|bool`
fn run_mb_internal_encoding(native_context: &mut dyn NativeContext) -> NativeResult {
    let Some(encoding_name) = native_context.read_optional_string_argument(0) else {
        return Ok(make_string_value(
            find_internal_encoding(native_context).get_name().as_bytes(),
        ));
    };
    let name_bytes = make_c_text(encoding_name.get_byte_slice());
    let Some(text_encoding) = TextEncoding::find_by_name(&name_bytes) else {
        return Err(create_value_error(
            native_context,
            1,
            "encoding",
            &format!(
                "must be a valid encoding, \"{}\" given",
                make_message_text(&name_bytes)
            ),
        ));
    };
    native_context
        .get_extension_state()
        .get_state::<MbState>()
        .internal_encoding = Some(OverrideValue::create_value(
        text_encoding,
        OverriddenSetting::InternalEncoding,
    ));
    Ok(PhpValue::Bool(true))
}

/// The input encodings (`MBSTRG(http_input_list)`): `mbstring.http_input`,
/// else `default_charset`.
fn find_http_input_list(native_context: &mut dyn NativeContext) -> Vec<TextEncoding> {
    let setting_text = read_setting_text(native_context, crate::HTTP_INPUT_SETTING);
    let list_text = if setting_text.is_empty() {
        crate::read_default_charset(native_context, "input_encoding")
    } else {
        setting_text.get_byte_slice().to_vec()
    };
    if list_text == b"pass" {
        return vec![TextEncoding::get_known(KnownEncoding::Pass)];
    }
    let default_order = crate::find_default_detect_order(native_context);
    crate::parse_encoding_text(&list_text, &default_order).unwrap_or_default()
}

/// `mb_http_input(?string $type = null): array|string|false`. nphp
/// doesn't convert request input, so no encoding was detected
/// (`MBSTRG(http_input_identify)` stays NULL).
fn run_mb_http_input(native_context: &mut dyn NativeContext) -> NativeResult {
    let Some(type_text) = native_context.read_optional_string_argument(0) else {
        return Ok(PhpValue::Bool(false));
    };
    let type_error_text = "must be one of \"G\", \"P\", \"C\", \"S\", \"I\", or \"L\"";
    let [type_byte] = type_text.get_byte_slice() else {
        return Err(create_value_error(
            native_context,
            1,
            "type",
            type_error_text,
        ));
    };
    match type_byte.to_ascii_uppercase() {
        b'G' | b'P' | b'C' | b'S' => Ok(PhpValue::Bool(false)),
        b'I' => Ok(make_name_list_value(&find_http_input_list(native_context))),
        b'L' => {
            let input_list = find_http_input_list(native_context);
            if input_list.is_empty() {
                return Ok(PhpValue::Bool(false));
            }
            let name_items: Vec<&str> = input_list.iter().map(TextEncoding::get_name).collect();
            Ok(make_string_value(name_items.join(",").as_bytes()))
        }
        _ => Err(create_value_error(
            native_context,
            1,
            "type",
            type_error_text,
        )),
    }
}

/// `mb_http_output(?string $encoding = null): string|bool`
fn run_mb_http_output(native_context: &mut dyn NativeContext) -> NativeResult {
    let Some(encoding_name) = native_context.read_optional_string_argument(0) else {
        return Ok(make_string_value(
            find_http_output_encoding(native_context)
                .get_name()
                .as_bytes(),
        ));
    };
    // php-src reads the name as a path (`Z_PARAM_PATH_OR_NULL`).
    if encoding_name.get_byte_slice().contains(&0) {
        return Err(NativeError::create_throw(
            "ValueError",
            "mb_http_output(): Argument #1 ($encoding) must not contain any null bytes",
        ));
    }
    let Some(text_encoding) = find_encoding_or_pass(encoding_name.get_byte_slice()) else {
        return Err(create_value_error(
            native_context,
            1,
            "encoding",
            &format!(
                "must be a valid encoding, \"{}\" given",
                make_message_text(encoding_name.get_byte_slice())
            ),
        ));
    };
    native_context
        .get_extension_state()
        .get_state::<MbState>()
        .http_output_encoding = Some(OverrideValue::create_value(
        text_encoding,
        OverriddenSetting::HttpOutput,
    ));
    Ok(PhpValue::Bool(true))
}

/// `mb_detect_order(array|string|null $encoding = null): array|bool`
fn run_mb_detect_order(native_context: &mut dyn NativeContext) -> NativeResult {
    let order_value = native_context.read_argument(0);
    if matches!(order_value, PhpValue::Null) {
        return Ok(make_name_list_value(&find_detect_order(native_context)));
    }
    let (encoding_items, _) =
        read_encoding_list_argument(native_context, &order_value, 1, "encoding")?;
    if encoding_items.is_empty() {
        return Err(create_value_error(
            native_context,
            1,
            "encoding",
            "must specify at least one encoding",
        ));
    }
    native_context
        .get_extension_state()
        .get_state::<MbState>()
        .detect_order = Some(encoding_items);
    Ok(PhpValue::Bool(true))
}

/// Sets the current substitution until the setting changes.
fn set_current_substitution(
    native_context: &mut dyn NativeContext,
    current_substitution: SubstitutionSetting,
) {
    native_context
        .get_extension_state()
        .get_state::<MbState>()
        .current_substitution = Some(OverrideValue::create_value(
        current_substitution,
        OverriddenSetting::SubstitutionSetting,
    ));
}

/// `mb_substitute_character(string|int|null $substitute_character = null): string|int|bool`
fn run_mb_substitute_character(native_context: &mut dyn NativeContext) -> NativeResult {
    let substitute_value = native_context.read_argument(0);
    let mut current_substitution = find_substitution(native_context);
    match substitute_value {
        PhpValue::Null => Ok(match current_substitution.illegal_mode {
            ILLEGAL_MODE_NONE => make_string_value(b"none"),
            ILLEGAL_MODE_LONG => make_string_value(b"long"),
            ILLEGAL_MODE_ENTITY => make_string_value(b"entity"),
            _ => PhpValue::Int(i64::from(current_substitution.substitute_char)),
        }),
        PhpValue::String(mode_text) => {
            let mode_bytes = mode_text.get_byte_slice();
            current_substitution.illegal_mode = if mode_bytes.eq_ignore_ascii_case(b"none") {
                ILLEGAL_MODE_NONE
            } else if mode_bytes.eq_ignore_ascii_case(b"long") {
                ILLEGAL_MODE_LONG
            } else if mode_bytes.eq_ignore_ascii_case(b"entity") {
                ILLEGAL_MODE_ENTITY
            } else {
                return Err(create_value_error(
                    native_context,
                    1,
                    "substitute_character",
                    "must be \"none\", \"long\", \"entity\" or a valid codepoint",
                ));
            };
            set_current_substitution(native_context, current_substitution);
            Ok(PhpValue::Bool(true))
        }
        other_value => {
            let code_point = native_context.convert_to_int(&other_value);
            // php-src's php_mb_check_code_point(): Unicode, no surrogates.
            if !(0..0x110000).contains(&code_point) || (0xd800..=0xdfff).contains(&code_point) {
                return Err(create_value_error(
                    native_context,
                    1,
                    "substitute_character",
                    "is not a valid codepoint",
                ));
            }
            current_substitution.illegal_mode = ILLEGAL_MODE_CHAR;
            current_substitution.substitute_char = code_point as u32;
            set_current_substitution(native_context, current_substitution);
            Ok(PhpValue::Bool(true))
        }
    }
}

/// `mb_preferred_mime_name(string $encoding): string|false`
fn run_mb_preferred_mime_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let encoding_name = native_context.read_string_argument(0);
    let name_bytes = make_c_text(encoding_name.get_byte_slice());
    let Some(text_encoding) = TextEncoding::find_by_name(&name_bytes) else {
        return Err(create_value_error(
            native_context,
            1,
            "encoding",
            &format!(
                "must be a valid encoding, \"{}\" given",
                make_message_text(&name_bytes)
            ),
        ));
    };
    match text_encoding.get_mime_name() {
        Some(mime_name) => Ok(make_string_value(mime_name.as_bytes())),
        None => {
            native_context.report_warning(&format!(
                "No MIME preferred name corresponding to \"{}\"",
                make_message_text(&name_bytes)
            ));
            Ok(PhpValue::Bool(false))
        }
    }
}

/// php-src's `remove_non_encodings_from_elist()`.
fn remove_byte_encodings(encoding_items: &mut Vec<TextEncoding>) {
    encoding_items.retain(|text_encoding| !text_encoding.is_byte_encoding());
}

/// php-src's `php_mb_convert_encoding()`: one source encoding, or the
/// best of several; `None` (after a warning) when none fits.
fn convert_with_candidates(
    native_context: &mut dyn NativeContext,
    source_bytes: &[u8],
    to_encoding: TextEncoding,
    from_encoding_items: &[TextEncoding],
) -> Option<Vec<u8>> {
    let from_encoding = if let [from_encoding] = from_encoding_items {
        *from_encoding
    } else {
        let is_strict = is_strict_detection(native_context);
        match guess_encoding(&[source_bytes], from_encoding_items, is_strict, true) {
            Some(from_encoding) => from_encoding,
            None => {
                native_context.report_warning("Unable to detect character encoding");
                return None;
            }
        }
    };
    Some(convert_counting_errors(
        native_context,
        source_bytes,
        to_encoding,
        from_encoding,
    ))
}

/// php-src's `php_mb_convert_encoding_recursive()`: keys and values, with
/// scalars kept and objects left out; `None` for an array that holds
/// itself.
fn convert_array(
    native_context: &mut dyn NativeContext,
    source_array: &PhpArray,
    to_encoding: TextEncoding,
    from_encoding_items: &[TextEncoding],
    visited_set: &mut VisitedReferenceSet,
) -> Result<Option<PhpArray>, NativeError> {
    check_nesting_depth(native_context)?;
    let mut result_array = PhpArray::create_empty();
    for (array_key, entry_value) in source_array.iterate_entry_items() {
        let result_key = match array_key {
            ArrayKey::String(key_text) => {
                match convert_with_candidates(
                    native_context,
                    key_text.get_byte_slice(),
                    to_encoding,
                    from_encoding_items,
                ) {
                    Some(key_bytes) => ArrayKey::create_from_string(PhpString::from(key_bytes)),
                    None => continue,
                }
            }
            int_key => int_key,
        };
        let result_value = match entry_value.resolve_reference() {
            PhpValue::String(entry_text) => {
                match convert_with_candidates(
                    native_context,
                    entry_text.get_byte_slice(),
                    to_encoding,
                    from_encoding_items,
                ) {
                    Some(entry_bytes) => make_string_value(&entry_bytes),
                    None => continue,
                }
            }
            PhpValue::Array(entry_array) => {
                let converted_array = if visited_set.is_visiting(entry_value) {
                    native_context.report_warning("Cannot convert recursively referenced values");
                    None
                } else {
                    visited_set.enter_value(entry_value);
                    let converted_array = convert_array(
                        native_context,
                        &entry_array,
                        to_encoding,
                        from_encoding_items,
                        visited_set,
                    );
                    visited_set.leave_value(entry_value);
                    converted_array?
                };
                PhpValue::Array(converted_array.unwrap_or_else(PhpArray::create_empty))
            }
            scalar_value @ (PhpValue::Null
            | PhpValue::Bool(_)
            | PhpValue::Int(_)
            | PhpValue::Float(_)) => scalar_value,
            _ => {
                native_context.report_warning("Object is not supported");
                continue;
            }
        };
        // zend_hash_add() keeps the first entry for a key.
        if !result_array.contains_key(&result_key) {
            result_array.set_value(result_key, result_value);
        }
    }
    Ok(Some(result_array))
}

/// `mb_convert_encoding(array|string $string, string $to_encoding, array|string|null $from_encoding = null): array|string|false`
fn run_mb_convert_encoding(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_value = native_context.read_argument(0);
    let to_encoding = resolve_encoding_argument(native_context, 1, "to_encoding")?;
    let from_value = native_context.read_argument(2);
    let mut from_encoding_items = if matches!(from_value, PhpValue::Null) {
        vec![find_internal_encoding(native_context)]
    } else {
        read_encoding_list_argument(native_context, &from_value, 3, "from_encoding")?.0
    };
    if from_encoding_items.len() > 1 {
        remove_byte_encodings(&mut from_encoding_items);
    }
    if from_encoding_items.is_empty() {
        return Err(create_value_error(
            native_context,
            3,
            "from_encoding",
            "must specify at least one encoding",
        ));
    }
    match source_value {
        PhpValue::Array(source_array) => Ok(PhpValue::Array(
            convert_array(
                native_context,
                &source_array,
                to_encoding,
                &from_encoding_items,
                &mut VisitedReferenceSet::default(),
            )?
            .unwrap_or_else(PhpArray::create_empty),
        )),
        other_value => {
            let source_text = native_context.convert_to_string(&other_value)?;
            Ok(
                match convert_with_candidates(
                    native_context,
                    source_text.get_byte_slice(),
                    to_encoding,
                    &from_encoding_items,
                ) {
                    Some(converted_bytes) => make_string_value(&converted_bytes),
                    None => PhpValue::Bool(false),
                },
            )
        }
    }
}

/// `mb_detect_encoding(string $string, array|string|null $encodings = null, bool $strict = false): string|false`
fn run_mb_detect_encoding(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let list_value = native_context.read_argument(1);
    let (mut encoding_items, is_full_list) = if matches!(list_value, PhpValue::Null) {
        (find_detect_order(native_context), false)
    } else {
        read_encoding_list_argument(native_context, &list_value, 2, "encodings")?
    };
    if encoding_items.is_empty() {
        return Err(create_value_error(
            native_context,
            2,
            "encodings",
            "must specify at least one encoding",
        ));
    }
    remove_byte_encodings(&mut encoding_items);
    if encoding_items.is_empty() {
        return Ok(PhpValue::Bool(false));
    }
    let is_strict = if native_context.is_argument_passed(2) {
        native_context.read_bool_argument(2)
    } else {
        is_strict_detection(native_context)
    };
    Ok(
        match guess_encoding(
            &[source_text.get_byte_slice()],
            &encoding_items,
            is_strict,
            !is_full_list,
        ) {
            Some(text_encoding) => make_string_value(text_encoding.get_name().as_bytes()),
            None => PhpValue::Bool(false),
        },
    )
}

/// `mb_list_encodings(): array`. The array is remembered, so passing it
/// back as a candidate list makes detection ignore the list's order, as
/// in php-src.
fn run_mb_list_encodings(native_context: &mut dyn NativeContext) -> NativeResult {
    let PhpValue::Array(name_array) = make_name_list_value(&TextEncoding::list_supported()) else {
        unreachable!("make_name_list_value() makes an array");
    };
    native_context
        .get_extension_state()
        .get_state::<MbState>()
        .encoding_list_id = Some(name_array.get_storage_id());
    Ok(PhpValue::Array(name_array))
}

/// `mb_encoding_aliases(string $encoding): array`
fn run_mb_encoding_aliases(native_context: &mut dyn NativeContext) -> NativeResult {
    let text_encoding = resolve_encoding_argument(native_context, 0, "encoding")?;
    Ok(PhpValue::Array(PhpArray::create_list(
        text_encoding
            .list_alias_names()
            .iter()
            .map(|alias_name| make_string_value(alias_name.as_bytes()))
            .collect(),
    )))
}

/// `mb_encode_mimeheader(string $string, ?string $charset = null, ?string $transfer_encoding = null, string $newline = "\r\n", int $indent = 0): string`
fn run_mb_encode_mimeheader(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let charset_name = native_context.read_optional_string_argument(1);
    let transfer_name = native_context.read_optional_string_argument(2);
    let line_feed = native_context.read_string_argument(3);
    let indent_width = native_context.read_int_argument(4);
    let mut uses_base64 = true;
    let charset_encoding = match charset_name {
        Some(charset_name) => {
            let charset_encoding = resolve_encoding_argument(native_context, 1, "charset")?;
            if charset_encoding.get_mime_name().is_none()
                || charset_encoding == TextEncoding::get_known(KnownEncoding::QuotedPrintable)
            {
                return Err(create_value_error(
                    native_context,
                    2,
                    "charset",
                    &format!(
                        "\"{}\" cannot be used for MIME header encoding",
                        make_message_text(charset_name.get_byte_slice())
                    ),
                ));
            }
            charset_encoding
        }
        None => {
            crate::apply_substitution(native_context);
            match find_language(native_context).get_mail_setting() {
                Some((charset_encoding, language_base64)) => {
                    uses_base64 = language_base64;
                    charset_encoding
                }
                None => TextEncoding::get_known(KnownEncoding::Pass),
            }
        }
    };
    if let Some(transfer_name) = transfer_name
        && let Some(first_byte) = transfer_name.get_byte_slice().first()
        && first_byte.eq_ignore_ascii_case(&b'q')
    {
        uses_base64 = false;
    }
    let internal_encoding = find_internal_encoding(native_context);
    Ok(make_string_value(&encode_mime_header(
        source_text.get_byte_slice(),
        internal_encoding,
        charset_encoding,
        uses_base64,
        line_feed.get_byte_slice(),
        indent_width,
    )))
}

/// `mb_decode_mimeheader(string $string): string`
fn run_mb_decode_mimeheader(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    crate::apply_substitution(native_context);
    let internal_encoding = find_internal_encoding(native_context);
    Ok(make_string_value(&decode_mime_header(
        source_text.get_byte_slice(),
        internal_encoding,
    )))
}

/// `mb_convert_kana(string $string, string $mode = "KV", ?string $encoding = null): string`
fn run_mb_convert_kana(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let kana_flags = if native_context.is_argument_passed(1) {
        let mode_text = native_context.read_string_argument(1);
        match parse_kana_flags(mode_text.get_byte_slice()) {
            Ok(kana_flags) => kana_flags,
            Err(error_text) => {
                return Err(create_value_error(native_context, 2, "mode", &error_text));
            }
        }
    } else {
        get_default_kana_flags()
    };
    let text_encoding = resolve_encoding_argument(native_context, 2, "encoding")?;
    Ok(make_string_value(&convert_kana(
        source_text.get_byte_slice(),
        kana_flags,
        text_encoding,
    )))
}

/// The strings in a value, depth first, as php-src's
/// `mb_recursive_find_strings()` collects them; false for an array that
/// holds itself.
fn collect_string_items(
    native_context: &dyn NativeContext,
    variable_value: &PhpValue,
    string_items: &mut Vec<PhpString>,
    visited_set: &mut VisitedReferenceSet,
) -> Result<bool, NativeError> {
    check_nesting_depth(native_context)?;
    match variable_value.resolve_reference() {
        PhpValue::String(value_text) => string_items.push(value_text),
        PhpValue::Array(value_array) => {
            if visited_set.is_visiting(variable_value) {
                return Ok(false);
            }
            visited_set.enter_value(variable_value);
            for (_, entry_value) in value_array.iterate_entry_items() {
                if !collect_string_items(native_context, entry_value, string_items, visited_set)? {
                    return Ok(false);
                }
            }
            visited_set.leave_value(variable_value);
        }
        _ => {}
    }
    Ok(true)
}

/// php-src's `mb_recursive_convert_variable()` for strings and arrays;
/// false for an array that holds itself.
fn convert_variable(
    native_context: &mut dyn NativeContext,
    variable_value: &mut PhpValue,
    from_encoding: TextEncoding,
    to_encoding: TextEncoding,
    visited_set: &mut VisitedReferenceSet,
) -> Result<bool, NativeError> {
    check_nesting_depth(native_context)?;
    if let PhpValue::Reference(value_reference) = variable_value {
        let value_reference = value_reference.clone();
        if visited_set.is_visiting(variable_value) {
            return Ok(false);
        }
        visited_set.enter_value(variable_value);
        let mut inner_value = value_reference.get_value();
        let is_converted = convert_variable(
            native_context,
            &mut inner_value,
            from_encoding,
            to_encoding,
            visited_set,
        );
        visited_set.leave_value(variable_value);
        value_reference.set_value(inner_value);
        return is_converted;
    }
    match variable_value {
        PhpValue::String(value_text) => {
            let converted_bytes = convert_counting_errors(
                native_context,
                value_text.get_byte_slice(),
                to_encoding,
                from_encoding,
            );
            *variable_value = make_string_value(&converted_bytes);
        }
        PhpValue::Array(value_array) => {
            let entry_keys: Vec<ArrayKey> = value_array
                .iterate_entry_items()
                .map(|(array_key, _)| array_key)
                .collect();
            for array_key in entry_keys {
                let Some(entry_value) = value_array.get_value_mut(&array_key) else {
                    continue;
                };
                let mut entry_copy = std::mem::take(entry_value);
                let is_converted = convert_variable(
                    native_context,
                    &mut entry_copy,
                    from_encoding,
                    to_encoding,
                    visited_set,
                );
                if let Some(entry_value) = value_array.get_value_mut(&array_key) {
                    *entry_value = entry_copy;
                }
                if !is_converted? {
                    return Ok(false);
                }
            }
        }
        _ => {}
    }
    Ok(true)
}

/// `mb_convert_variables(string $to_encoding, array|string $from_encoding, mixed &$var, mixed &...$vars): string|false`.
/// Strings and arrays are converted; objects are left as they are.
fn run_mb_convert_variables(native_context: &mut dyn NativeContext) -> NativeResult {
    let to_encoding = resolve_encoding_argument(native_context, 0, "to_encoding")?;
    let from_value = native_context.read_argument(1);
    let (encoding_items, is_full_list) =
        read_encoding_list_argument(native_context, &from_value, 2, "from_encoding")?;
    if encoding_items.is_empty() {
        return Err(create_value_error(
            native_context,
            2,
            "from_encoding",
            "must specify at least one encoding",
        ));
    }
    let mut variable_items = vec![native_context.read_argument(2)];
    let rest_value = native_context.read_argument(3);
    if let PhpValue::Array(rest_array) = &rest_value {
        variable_items.extend(
            rest_array
                .iterate_entry_items()
                .map(|(_, rest_item)| rest_item.clone()),
        );
    }
    let from_encoding = if let [from_encoding] = encoding_items.as_slice() {
        *from_encoding
    } else {
        let mut string_items = Vec::new();
        for variable_value in &variable_items {
            if !collect_string_items(
                native_context,
                variable_value,
                &mut string_items,
                &mut VisitedReferenceSet::default(),
            )? {
                native_context.report_warning("Cannot handle recursive references");
                return Ok(PhpValue::Bool(false));
            }
        }
        let byte_items: Vec<&[u8]> = string_items.iter().map(PhpString::get_byte_slice).collect();
        let is_strict = is_strict_detection(native_context);
        match guess_encoding(&byte_items, &encoding_items, is_strict, !is_full_list) {
            Some(from_encoding) => from_encoding,
            None => {
                native_context.report_warning("Unable to detect encoding");
                return Ok(PhpValue::Bool(false));
            }
        }
    };
    let mut first_value = variable_items.swap_remove(0);
    if !convert_variable(
        native_context,
        &mut first_value,
        from_encoding,
        to_encoding,
        &mut VisitedReferenceSet::default(),
    )? {
        native_context.report_warning("Cannot handle recursive references");
        return Ok(PhpValue::Bool(false));
    }
    native_context.write_reference_argument(2, first_value.resolve_reference());
    if let PhpValue::Array(rest_array) = rest_value {
        for (_, rest_item) in rest_array.iterate_entry_items() {
            let mut rest_copy = rest_item.clone();
            if !convert_variable(
                native_context,
                &mut rest_copy,
                from_encoding,
                to_encoding,
                &mut VisitedReferenceSet::default(),
            )? {
                native_context.report_warning("Cannot handle recursive references");
                return Ok(PhpValue::Bool(false));
            }
        }
    }
    Ok(make_string_value(from_encoding.get_name().as_bytes()))
}

/// php-src's `make_conversion_map()`: groups of four ints.
fn read_convert_map(
    native_context: &mut dyn NativeContext,
    map_array: &PhpArray,
) -> Result<Vec<u32>, NativeError> {
    if !map_array.get_length().is_multiple_of(4) {
        return Err(create_value_error(
            native_context,
            2,
            "map",
            "must have a multiple of 4 elements",
        ));
    }
    let mut convert_map = Vec::with_capacity(map_array.get_length());
    for (_, map_value) in map_array.iterate_entry_items() {
        let map_number = match map_value.resolve_reference() {
            PhpValue::Int(map_number) => map_number,
            PhpValue::Float(map_number) if map_number.is_finite() => map_number as i64,
            PhpValue::Bool(map_flag) => i64::from(map_flag),
            PhpValue::Null => 0,
            PhpValue::String(map_text) => match parse_numeric_text(map_text.get_byte_slice()) {
                Some(map_number) => map_number,
                None => {
                    return Err(create_value_error(
                        native_context,
                        2,
                        "map",
                        "must only be composed of values of type int",
                    ));
                }
            },
            _ => {
                return Err(create_value_error(
                    native_context,
                    2,
                    "map",
                    "must only be composed of values of type int",
                ));
            }
        };
        // php-src stores each value in a uint32_t.
        convert_map.push(map_number as u32);
    }
    Ok(convert_map)
}

/// A numeric string as `zval_try_get_long()` reads it.
fn parse_numeric_text(map_text: &[u8]) -> Option<i64> {
    let number_text = std::str::from_utf8(map_text)
        .ok()?
        .trim_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
    if let Ok(map_number) = number_text.parse::<i64>() {
        return Some(map_number);
    }
    number_text
        .parse::<f64>()
        .ok()
        .filter(|map_number| map_number.is_finite())
        .map(|map_number| map_number as i64)
}

/// `mb_encode_numericentity(string $string, array $map, ?string $encoding = null, bool $hex = false): string`
fn run_mb_encode_numericentity(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let map_array = native_context.read_array_argument(1);
    let text_encoding = resolve_encoding_argument(native_context, 2, "encoding")?;
    let uses_hex = native_context.read_bool_argument(3);
    let convert_map = read_convert_map(native_context, &map_array)?;
    Ok(make_string_value(&encode_numeric_entity_text(
        source_text.get_byte_slice(),
        text_encoding,
        &convert_map,
        uses_hex,
    )))
}

/// `mb_decode_numericentity(string $string, array $map, ?string $encoding = null): string`
fn run_mb_decode_numericentity(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_text = native_context.read_string_argument(0);
    let map_array = native_context.read_array_argument(1);
    let text_encoding = resolve_encoding_argument(native_context, 2, "encoding")?;
    let convert_map = read_convert_map(native_context, &map_array)?;
    Ok(make_string_value(&decode_numeric_entity_text(
        source_text.get_byte_slice(),
        text_encoding,
        &convert_map,
    )))
}

/// "On" or "Off" for a boolean setting.
fn make_switch_value(is_on: bool) -> PhpValue {
    make_string_value(if is_on { b"On" } else { b"Off" })
}

/// The current substitution as `mb_substitute_character()` returns it.
fn make_substitution_value(current_substitution: SubstitutionSetting) -> PhpValue {
    match current_substitution.illegal_mode {
        ILLEGAL_MODE_NONE => make_string_value(b"none"),
        ILLEGAL_MODE_LONG => make_string_value(b"long"),
        ILLEGAL_MODE_ENTITY => make_string_value(b"entity"),
        _ => PhpValue::Int(i64::from(current_substitution.substitute_char)),
    }
}

/// `mb_get_info(string $type = "all"): array|string|int|false|null`.
/// No request input is converted, so "http_input" is never set.
fn run_mb_get_info(native_context: &mut dyn NativeContext) -> NativeResult {
    let info_type = native_context.read_string_argument(0);
    let type_text = info_type.get_byte_slice().to_ascii_lowercase();
    let current_language = find_language(native_context);
    let mail_name_set = current_language.get_mail_name_set();
    let internal_encoding = find_internal_encoding(native_context);
    let http_output_encoding = find_http_output_encoding(native_context);
    let mimetype_text = read_setting_text(native_context, "mbstring.http_output_conv_mimetypes");
    let encoding_translation = native_context.convert_to_bool(&PhpValue::String(
        read_setting_text(native_context, "mbstring.encoding_translation"),
    ));
    let strict_detection = is_strict_detection(native_context);
    let current_substitution = find_substitution(native_context);
    let mb_state = native_context.get_extension_state().get_state::<MbState>();
    mb_state.illegal_char_count += nphp_libmbfl_sys::take_illegal_count();
    let illegal_char_count = mb_state.illegal_char_count as i64;
    let detect_order = find_detect_order(native_context);
    let mail_value = |pick_name: fn(&nphp_libmbfl_sys::MailNameSet) -> &'static str| {
        make_string_value(mail_name_set.as_ref().map_or("", pick_name).as_bytes())
    };
    let info_value = match type_text.as_slice() {
        b"all" => {
            let mut info_array = PhpArray::create_empty();
            let mut set_entry = |entry_name: &str, entry_value: PhpValue| {
                info_array.set_value(
                    ArrayKey::create_from_string(PhpString::from(entry_name)),
                    entry_value,
                );
            };
            set_entry(
                "internal_encoding",
                make_string_value(internal_encoding.get_name().as_bytes()),
            );
            set_entry(
                "http_output",
                make_string_value(http_output_encoding.get_name().as_bytes()),
            );
            set_entry(
                "http_output_conv_mimetypes",
                PhpValue::String(mimetype_text),
            );
            set_entry("mail_charset", mail_value(|name_set| name_set.charset_name));
            set_entry(
                "mail_header_encoding",
                mail_value(|name_set| name_set.header_encoding_name),
            );
            set_entry(
                "mail_body_encoding",
                mail_value(|name_set| name_set.body_encoding_name),
            );
            set_entry("illegal_chars", PhpValue::Int(illegal_char_count));
            set_entry(
                "encoding_translation",
                make_switch_value(encoding_translation),
            );
            set_entry(
                "language",
                make_string_value(current_language.get_name().as_bytes()),
            );
            if !detect_order.is_empty() {
                set_entry("detect_order", make_name_list_value(&detect_order));
            }
            set_entry(
                "substitute_character",
                make_substitution_value(current_substitution),
            );
            set_entry("strict_detection", make_switch_value(strict_detection));
            PhpValue::Array(info_array)
        }
        b"internal_encoding" => make_string_value(internal_encoding.get_name().as_bytes()),
        b"http_input" => PhpValue::Null,
        b"http_output" => make_string_value(http_output_encoding.get_name().as_bytes()),
        b"http_output_conv_mimetypes" => PhpValue::String(mimetype_text),
        b"mail_charset" => mail_value(|name_set| name_set.charset_name),
        b"mail_header_encoding" => mail_value(|name_set| name_set.header_encoding_name),
        b"mail_body_encoding" => mail_value(|name_set| name_set.body_encoding_name),
        b"illegal_chars" => PhpValue::Int(illegal_char_count),
        b"encoding_translation" => make_switch_value(encoding_translation),
        b"language" => make_string_value(current_language.get_name().as_bytes()),
        b"detect_order" if detect_order.is_empty() => PhpValue::Null,
        b"detect_order" => make_name_list_value(&detect_order),
        b"substitute_character" => make_substitution_value(current_substitution),
        b"strict_detection" => make_switch_value(strict_detection),
        _ => {
            native_context.report_warning("argument #1 ($type) must be a valid type");
            PhpValue::Bool(false)
        }
    };
    Ok(info_value)
}
