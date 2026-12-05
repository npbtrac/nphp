//! PHP's `tokenizer` extension: `token_get_all()`, `token_name()` and
//! `PhpToken`, on nphp's lexer (see
//! `nphp_syntax::php_token_stream`, which gives the tokens PHP's lexer
//! gives).
//!
//! The token ids are PHP 8.5's, read from the stub's `T_*` constants.

use std::collections::HashMap;
use std::sync::OnceLock;

use nphp_ext_api::{
    ExtensionModule, NativeContext, NativeContextShortcut, NativeError, NativeHandler,
    NativeResult, ObjectHandle, PhpArray, PhpString, PhpValue,
};
use nphp_syntax::{StreamToken, split_into_stream_tokens};

/// The `tokenizer` extension.
pub static TOKENIZER_EXTENSION: ExtensionModule = ExtensionModule {
    extension_name: "tokenizer",
    extension_version: "8.5.13",
    stub_source: STUB_SOURCE,
    function_items: TOKENIZER_FUNCTION_ITEMS,
    method_items: TOKENIZER_METHOD_ITEMS,
    class_items: &[],
    constant_items: None,
    ini_items: &[],
    stream_wrapper_items: &[],
    stream_filter_items: &[],
    socket_transport_items: &[],
};

const STUB_SOURCE: &str = include_str!("tokenizer.stub.php");

const TOKENIZER_FUNCTION_ITEMS: &[(&str, NativeHandler)] = &[
    ("token_get_all", run_token_get_all),
    ("token_name", run_token_name),
];

const TOKENIZER_METHOD_ITEMS: &[(&str, &str, NativeHandler)] = &[
    ("PhpToken", "tokenize", run_php_token_tokenize),
    ("PhpToken", "__construct", run_php_token_construct),
    ("PhpToken", "is", run_php_token_is),
    ("PhpToken", "isIgnorable", run_php_token_is_ignorable),
    ("PhpToken", "getTokenName", run_php_token_get_token_name),
    ("PhpToken", "__toString", run_php_token_to_string),
];

/// `TOKEN_PARSE`: tokenize as the parser sees the code (keywords used as
/// names are `T_STRING`), and throw a `ParseError` for invalid code.
const TOKEN_PARSE_FLAG: i64 = 1;

/// PHP's token ids by name, and names by id, from the stub's constants.
struct TokenIdTable {
    id_map: HashMap<&'static str, i64>,
    name_map: HashMap<i64, &'static str>,
}

fn read_token_id_table() -> &'static TokenIdTable {
    static TOKEN_ID_TABLE: OnceLock<TokenIdTable> = OnceLock::new();
    TOKEN_ID_TABLE.get_or_init(|| {
        let mut id_map = HashMap::new();
        let mut name_map = HashMap::new();
        for stub_line in STUB_SOURCE.lines() {
            let Some(declaration_text) = stub_line.trim().strip_prefix("const T_") else {
                continue;
            };
            let Some((name_rest, value_text)) = declaration_text.split_once(" = ") else {
                continue;
            };
            let Ok(token_id) = value_text.trim_end_matches(';').parse::<i64>() else {
                continue;
            };
            let token_name: &'static str =
                &stub_line.trim()["const ".len()..][..2 + name_rest.len()];
            id_map.insert(token_name, token_id);
            // `T_PAAMAYIM_NEKUDOTAYIM` is `T_DOUBLE_COLON`'s old name.
            if token_name != "T_PAAMAYIM_NEKUDOTAYIM" {
                name_map.insert(token_id, token_name);
            }
        }
        TokenIdTable { id_map, name_map }
    })
}

/// A token's id: PHP's for a named token, the byte for a one-character
/// one (the last byte of `b"`).
fn find_token_id(stream_token: &StreamToken, token_text: &[u8]) -> i64 {
    match stream_token.token_name {
        Some(token_name) => read_token_id_table()
            .id_map
            .get(token_name)
            .copied()
            .unwrap_or(0),
        None => i64::from(token_text.last().copied().unwrap_or(0)),
    }
}

/// One token as the code gives it: id, text, line and byte position.
struct ReadToken {
    token_id: i64,
    token_text: PhpString,
    line_number: i64,
    byte_position: i64,
    is_named: bool,
}

/// The code's tokens, with `TOKEN_PARSE` applied.
fn read_code_tokens(
    native_context: &mut dyn NativeContext,
    source_code: &[u8],
    option_flags: i64,
) -> Result<Vec<ReadToken>, NativeError> {
    let stream_items = split_into_stream_tokens(source_code);
    if option_flags & TOKEN_PARSE_FLAG != 0 {
        let parse_result = nphp_syntax::parse_source(source_code);
        // Only the parser runs: a compile error isn't one here.
        if let Some(parse_error) = parse_result
            .error_items
            .iter()
            .find(|parse_error| !parse_error.is_compile_error)
        {
            let error_object = native_context.create_object(
                "ParseError",
                vec![PhpValue::from(parse_error.error_message.as_str())],
            )?;
            // The error is on the line of the code it is in.
            let (error_line, _) = nphp_syntax::LineIndex::new(source_code)
                .find_line_column(parse_error.source_span.start_offset);
            error_object.write_property(
                PhpString::from("\0*\0line"),
                PhpValue::Int(i64::from(error_line)),
            );
            return Err(NativeError::ThrowObject(error_object));
        }
    }
    let token_id_table = read_token_id_table();
    let string_id = token_id_table.id_map.get("T_STRING").copied().unwrap_or(0);
    let mut read_items: Vec<ReadToken> = Vec::with_capacity(stream_items.len());
    for (stream_index, stream_token) in stream_items.iter().enumerate() {
        let token_text = &source_code[stream_token.source_span.get_byte_range()];
        let mut token_id = find_token_id(stream_token, token_text);
        if option_flags & TOKEN_PARSE_FLAG != 0
            && is_name_position(&stream_items, stream_index, source_code)
        {
            token_id = string_id;
        }
        read_items.push(ReadToken {
            token_id,
            token_text: PhpString::from(token_text),
            line_number: i64::from(stream_token.line_number),
            byte_position: i64::from(stream_token.source_span.start_offset),
            is_named: stream_token.token_name.is_some(),
        });
    }
    Ok(read_items)
}

/// With `TOKEN_PARSE`, a keyword used as a name is `T_STRING`: after `::`,
/// `->`, `?->`, `function` and `const`, and in trait adaptations
/// (`list as foo;`, `foo as list;`).
fn is_name_position(stream_items: &[StreamToken], stream_index: usize, source_code: &[u8]) -> bool {
    let token_text = &source_code[stream_items[stream_index].source_span.get_byte_range()];
    if nphp_syntax::php_token::find_keyword_kind(token_text).is_none() {
        return false;
    }
    let is_significant = |stream_token: &&StreamToken| {
        !matches!(
            stream_token.token_name,
            Some("T_WHITESPACE" | "T_COMMENT" | "T_DOC_COMMENT")
        )
    };
    let previous_name = stream_items[..stream_index]
        .iter()
        .rev()
        .find(is_significant)
        .and_then(|previous_token| previous_token.token_name);
    let next_token = stream_items[stream_index + 1..].iter().find(is_significant);
    let next_name = next_token.and_then(|next_token| next_token.token_name);
    let next_text =
        next_token.map(|next_token| &source_code[next_token.source_span.get_byte_range()]);
    match previous_name {
        Some(
            "T_DOUBLE_COLON"
            | "T_OBJECT_OPERATOR"
            | "T_NULLSAFE_OBJECT_OPERATOR"
            | "T_FUNCTION"
            | "T_CONST",
        ) => true,
        // A trait method's alias: `as list;`.
        Some("T_AS") if next_text == Some(b";") => true,
        // A trait method in an adaptation: `namespace as bar;`.
        _ => {
            matches!(next_name, Some("T_AS" | "T_INSTEADOF"))
                && !token_text.eq_ignore_ascii_case(b"use")
        }
    }
}

/// `token_get_all(string $code, int $flags = 0): array`: each token as
/// `[id, text, line]`, or its text for a one-character token.
fn run_token_get_all(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_code = native_context.read_string_argument(0);
    let option_flags = native_context.read_int_argument(1);
    let read_items = read_code_tokens(native_context, source_code.get_byte_slice(), option_flags)?;
    let mut token_array = PhpArray::create_empty();
    for read_token in read_items {
        let token_value = if read_token.is_named {
            PhpValue::Array(PhpArray::create_list(vec![
                PhpValue::Int(read_token.token_id),
                PhpValue::String(read_token.token_text),
                PhpValue::Int(read_token.line_number),
            ]))
        } else {
            PhpValue::String(read_token.token_text)
        };
        let _ = token_array.push_value(token_value);
    }
    Ok(PhpValue::Array(token_array))
}

/// `token_name(int $id): string` (`UNKNOWN` for an id PHP has no token
/// for).
fn run_token_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let token_id = native_context.read_int_argument(0);
    Ok(PhpValue::from(
        read_token_id_table()
            .name_map
            .get(&token_id)
            .copied()
            .unwrap_or("UNKNOWN"),
    ))
}

/// Sets a `PhpToken`'s four properties.
fn fill_token_object(
    token_object: &ObjectHandle,
    token_id: i64,
    token_text: PhpString,
    line_number: i64,
    byte_position: i64,
) {
    token_object.write_property(PhpString::from("id"), PhpValue::Int(token_id));
    token_object.write_property(PhpString::from("text"), PhpValue::String(token_text));
    token_object.write_property(PhpString::from("line"), PhpValue::Int(line_number));
    token_object.write_property(PhpString::from("pos"), PhpValue::Int(byte_position));
}

/// `PhpToken::tokenize(string $code, int $flags = 0): array`: a token
/// object of the class it is called on (without its constructor) for
/// each token.
fn run_php_token_tokenize(native_context: &mut dyn NativeContext) -> NativeResult {
    let source_code = native_context.read_string_argument(0);
    let option_flags = native_context.read_int_argument(1);
    let class_name = native_context
        .get_called_class_name()
        .unwrap_or_else(|| PhpString::from("PhpToken"));
    let read_items = read_code_tokens(native_context, source_code.get_byte_slice(), option_flags)?;
    let mut token_items = Vec::with_capacity(read_items.len());
    for read_token in read_items {
        let token_object =
            native_context.create_bare_object(&class_name.convert_to_lossy_text())?;
        fill_token_object(
            &token_object,
            read_token.token_id,
            read_token.token_text,
            read_token.line_number,
            read_token.byte_position,
        );
        token_items.push(PhpValue::Object(token_object));
    }
    Ok(PhpValue::Array(PhpArray::create_list(token_items)))
}

fn read_this_token(native_context: &dyn NativeContext) -> Result<ObjectHandle, NativeError> {
    native_context
        .get_this_object()
        .ok_or_else(|| NativeError::create_throw("Error", "Using $this when not in object context"))
}

/// `final public function __construct(int $id, string $text, int $line =
/// -1, int $pos = -1)`
fn run_php_token_construct(native_context: &mut dyn NativeContext) -> NativeResult {
    let token_object = read_this_token(native_context)?;
    let token_id = native_context.read_int_argument(0);
    let token_text = native_context.read_string_argument(1);
    let line_number = native_context.read_optional_int_argument(2).unwrap_or(-1);
    let byte_position = native_context.read_optional_int_argument(3).unwrap_or(-1);
    fill_token_object(
        &token_object,
        token_id,
        token_text,
        line_number,
        byte_position,
    );
    Ok(PhpValue::Null)
}

/// A typed property of `$this`, read as PHP code would (so an
/// uninitialized one throws).
fn read_token_property(
    native_context: &mut dyn NativeContext,
    property_name: &str,
) -> NativeResult {
    let token_object = read_this_token(native_context)?;
    native_context.get_engine_inspector().read_scoped_property(
        &token_object,
        b"PhpToken",
        property_name.as_bytes(),
        false,
    )
}

/// `is($kind): bool`: the token has this id, this text, or one of those
/// in an array.
fn run_php_token_is(native_context: &mut dyn NativeContext) -> NativeResult {
    let kind_value = native_context.read_argument(0);
    let matches_kind = |native_context: &mut dyn NativeContext,
                        kind_value: &PhpValue|
     -> Result<Option<bool>, NativeError> {
        match kind_value {
            PhpValue::Int(kind_id) => {
                let token_id = read_token_property(native_context, "id")?;
                Ok(Some(
                    matches!(token_id, PhpValue::Int(token_id) if token_id == *kind_id),
                ))
            }
            PhpValue::String(kind_text) => {
                let token_text = read_token_property(native_context, "text")?;
                Ok(Some(
                    matches!(token_text, PhpValue::String(token_text) if token_text == *kind_text),
                ))
            }
            _ => Ok(None),
        }
    };
    match &kind_value {
        PhpValue::Int(_) | PhpValue::String(_) => Ok(PhpValue::Bool(
            matches_kind(native_context, &kind_value)?.unwrap_or(false),
        )),
        PhpValue::Array(kind_array) => {
            for (_, element_value) in kind_array.iterate_entry_items() {
                match matches_kind(native_context, &element_value.resolve_reference())? {
                    Some(true) => return Ok(PhpValue::Bool(true)),
                    Some(false) => {}
                    None => {
                        return Err(native_context.create_argument_error(
                            "TypeError",
                            1,
                            "kind",
                            &format!(
                                "must only have elements of type string|int, {} given",
                                describe_type_name(element_value)
                            ),
                        ));
                    }
                }
            }
            Ok(PhpValue::Bool(false))
        }
        other_value => Err(native_context.create_argument_error(
            "TypeError",
            1,
            "kind",
            &format!(
                "must be of type string|int|array, {} given",
                describe_type_name(other_value)
            ),
        )),
    }
}

/// php-src's `zend_zval_value_name()`.
fn describe_type_name(php_value: &PhpValue) -> String {
    match php_value.resolve_reference() {
        PhpValue::Null | PhpValue::Uninitialized => "null".to_string(),
        PhpValue::Bool(true) => "true".to_string(),
        PhpValue::Bool(false) => "false".to_string(),
        PhpValue::Int(_) => "int".to_string(),
        PhpValue::Float(_) => "float".to_string(),
        PhpValue::String(_) => "string".to_string(),
        PhpValue::Array(_) => "array".to_string(),
        PhpValue::Object(object_handle) => object_handle.get_display_class_name(),
        _ => "mixed".to_string(),
    }
}

/// `isIgnorable(): bool`: whitespace, comments and the open tag.
fn run_php_token_is_ignorable(native_context: &mut dyn NativeContext) -> NativeResult {
    let PhpValue::Int(token_id) = read_token_property(native_context, "id")? else {
        return Ok(PhpValue::Bool(false));
    };
    let id_map = &read_token_id_table().id_map;
    Ok(PhpValue::Bool(
        ["T_WHITESPACE", "T_COMMENT", "T_DOC_COMMENT", "T_OPEN_TAG"]
            .iter()
            .any(|token_name| id_map.get(token_name) == Some(&token_id)),
    ))
}

/// `getTokenName(): ?string`: the character for a one-character token, the
/// `T_*` name, or null.
fn run_php_token_get_token_name(native_context: &mut dyn NativeContext) -> NativeResult {
    let PhpValue::Int(token_id) = read_token_property(native_context, "id")? else {
        return Ok(PhpValue::Null);
    };
    if (0..256).contains(&token_id) {
        return Ok(PhpValue::String(PhpString::from(&[token_id as u8][..])));
    }
    Ok(read_token_id_table()
        .name_map
        .get(&token_id)
        .map_or(PhpValue::Null, |token_name| PhpValue::from(*token_name)))
}

/// `__toString(): string`: the token's text.
fn run_php_token_to_string(native_context: &mut dyn NativeContext) -> NativeResult {
    read_token_property(native_context, "text")
}
