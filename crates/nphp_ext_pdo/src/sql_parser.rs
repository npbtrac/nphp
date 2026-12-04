//! PDO's placeholder parser, ported from php-src's `pdo_sql_parser.re`
//! (`pdo_parse_params()`) with the drivers' scanners: it finds `?` and
//! `:name` placeholders outside quotes and comments, then either puts the
//! quoted values in (emulated prepares) or rewrites the placeholders to
//! the style the driver takes.

use nphp_ext_api::{NativeContext, NativeError, PhpString, PhpValue};

use crate::pdo_driver::{
    BoundParam, PARAM_BOOL, PARAM_INT, PARAM_LOB, PARAM_NULL, PLACEHOLDER_NAMED, PLACEHOLDER_NONE,
    PLACEHOLDER_POSITIONAL, ParamKey, ScannerKind,
};

/// What a scanner found (php-src's `PDO_PARSER_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Text,
    Bind,
    BindPosition,
    EscapedQuestion,
    CustomQuote,
    EndOfInput,
}

/// One entry of a statement's `bound_param_map`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParamMapKey {
    Name(PhpString),
    Position(i64),
}

/// php-src's `bound_param_map`: placeholder numbers to names (and, with
/// a rewrite template, names to their rewritten form), in order.
pub type ParamMapItems = Vec<(ParamMapKey, PhpString)>;

/// What [`parse_query_params`] did.
pub enum ParseOutcome {
    /// php-src's 0: the query is used as it is.
    Unchanged,
    /// php-src's 1: the rewritten query.
    Rewritten(PhpString),
}

/// Why [`parse_query_params`] failed (php-src's -1).
pub enum ParseFailure {
    /// `pdo_raise_impl_error()` with this SQLSTATE and message.
    ImplError(&'static str, &'static str),
    /// The quoter failed: the statement takes the connection's code.
    QuoteFailed,
    /// A conversion threw.
    Native(NativeError),
}

/// What the parser needs from the statement and its connection.
pub struct ParseRequest<'request> {
    pub scanner_kind: ScannerKind,
    pub placeholder_support: u8,
    pub named_rewrite_template: Option<&'static str>,
    pub bound_param_items: Option<&'request [BoundParam]>,
    pub param_map_items: &'request mut Option<ParamMapItems>,
}

/// A placeholder found in the query.
struct PlaceholderItem {
    byte_start: usize,
    byte_length: usize,
    quoted_text: Option<Vec<u8>>,
    /// -1 for an escaped `??`.
    bind_number: i64,
}

/// A connection's quoter: the quoted bytes of a value with a
/// `PDO::PARAM_*` type, `Some(Err(()))` when quoting failed, `None` when
/// the connection can't quote.
pub type QuoteBytesHandler<'handler> =
    dyn FnMut(&mut dyn NativeContext, &[u8], i64) -> Option<Result<Vec<u8>, ()>> + 'handler;

/// php-src's `pdo_parse_params()`. `quote_bytes` is the connection's
/// quoter (`None` when it has none).
pub fn parse_query_params(
    native_context: &mut dyn NativeContext,
    query_text: &PhpString,
    parse_request: ParseRequest<'_>,
    quote_bytes: &mut QuoteBytesHandler<'_>,
) -> Result<ParseOutcome, ParseFailure> {
    let query_bytes = query_text.get_byte_slice();
    let mut placeholder_items: Vec<PlaceholderItem> = Vec::new();
    let mut query_type = PLACEHOLDER_NONE;
    let mut bind_number: i64 = 0;
    let mut escape_count = 0;
    let mut custom_quote: Option<(usize, usize)> = None;
    let mut byte_index = 0;
    loop {
        let (token_kind, token_end) =
            scan_token(parse_request.scanner_kind, query_bytes, byte_index);
        if token_kind == TokenKind::EndOfInput {
            break;
        }
        let token_start = byte_index;
        byte_index = token_end;
        let token_length = token_end - token_start;
        if let Some((quote_start, quote_length)) = custom_quote {
            if token_kind == TokenKind::CustomQuote
                && quote_length == token_length
                && query_bytes[token_start..token_end]
                    == query_bytes[quote_start..quote_start + quote_length]
            {
                custom_quote = None;
            } else if token_kind == TokenKind::EscapedQuestion {
                native_context.report_diagnostic(
                    nphp_ext_api::DiagnosticLevel::Deprecated,
                    format!(
                        "{}(): Escaping question marks inside dollar quoted strings is not required anymore and is deprecated",
                        native_context.get_function_name()
                    ),
                );
                placeholder_items.push(PlaceholderItem {
                    byte_start: token_start,
                    byte_length: token_length,
                    quoted_text: Some(b"?".to_vec()),
                    bind_number: -1,
                });
                escape_count += 1;
            }
            continue;
        }
        if token_kind == TokenKind::CustomQuote {
            custom_quote = Some((token_start, token_length));
            continue;
        }
        if matches!(
            token_kind,
            TokenKind::Bind | TokenKind::BindPosition | TokenKind::EscapedQuestion
        ) {
            if token_kind == TokenKind::EscapedQuestion
                && parse_request.placeholder_support == PLACEHOLDER_POSITIONAL
            {
                continue;
            }
            if token_kind == TokenKind::Bind {
                if token_start > 0 && query_bytes[token_start - 1].is_ascii_alphanumeric() {
                    continue;
                }
                query_type |= PLACEHOLDER_NAMED;
            } else if token_kind == TokenKind::BindPosition {
                query_type |= PLACEHOLDER_POSITIONAL;
            }
            if token_kind == TokenKind::EscapedQuestion {
                placeholder_items.push(PlaceholderItem {
                    byte_start: token_start,
                    byte_length: token_length,
                    quoted_text: Some(b"?".to_vec()),
                    bind_number: -1,
                });
                escape_count += 1;
            } else {
                placeholder_items.push(PlaceholderItem {
                    byte_start: token_start,
                    byte_length: token_length,
                    quoted_text: None,
                    bind_number,
                });
                bind_number += 1;
            }
        }
    }

    if query_type == (PLACEHOLDER_NAMED | PLACEHOLDER_POSITIONAL) {
        return Err(ParseFailure::ImplError(
            "HY093",
            "mixed named and positional parameters",
        ));
    }

    let param_items = parse_request.bound_param_items;
    let mut is_safe_jump = false;
    if parse_request.placeholder_support == PLACEHOLDER_NONE
        && let Some(param_items) = param_items
        && bind_number != param_items.len() as i64
    {
        let mut is_ok = false;
        if query_type != PLACEHOLDER_POSITIONAL && bind_number > param_items.len() as i64 {
            is_ok = placeholder_items.iter().all(|placeholder_item| {
                find_param_by_name(
                    param_items,
                    &query_bytes[placeholder_item.byte_start
                        ..placeholder_item.byte_start + placeholder_item.byte_length],
                )
                .is_some()
            });
        }
        if !is_ok {
            return Err(ParseFailure::ImplError(
                "HY093",
                "number of bound variables does not match number of tokens",
            ));
        }
        is_safe_jump = true;
    }

    if placeholder_items.is_empty() {
        return Ok(ParseOutcome::Unchanged);
    }

    if !is_safe_jump {
        if parse_request.placeholder_support == query_type
            && parse_request.named_rewrite_template.is_none()
        {
            if escape_count > 0 {
                return Ok(ParseOutcome::Rewritten(build_rewritten_query(
                    query_bytes,
                    &placeholder_items,
                )));
            }
            return Ok(ParseOutcome::Unchanged);
        }
        if query_type == PLACEHOLDER_NAMED && parse_request.named_rewrite_template.is_some() {
            query_type = PLACEHOLDER_POSITIONAL;
        }
    }

    if parse_request.placeholder_support == PLACEHOLDER_NONE {
        if let Some(param_items) = param_items {
            for placeholder_item in placeholder_items.iter_mut() {
                if placeholder_item.bind_number == -1 || query_type == PLACEHOLDER_NONE {
                    continue;
                }
                let found_param = if query_type == PLACEHOLDER_POSITIONAL {
                    param_items.iter().find(|bound_param| {
                        bound_param.param_key == ParamKey::Position(placeholder_item.bind_number)
                    })
                } else {
                    find_param_by_name(
                        param_items,
                        &query_bytes[placeholder_item.byte_start
                            ..placeholder_item.byte_start + placeholder_item.byte_length],
                    )
                };
                let Some(bound_param) = found_param else {
                    return Err(ParseFailure::ImplError(
                        "HY093",
                        "parameter was not defined",
                    ));
                };
                placeholder_item.quoted_text =
                    Some(quote_param_value(native_context, bound_param, quote_bytes)?);
            }
        }
        return Ok(ParseOutcome::Rewritten(build_rewritten_query(
            query_bytes,
            &placeholder_items,
        )));
    }

    let param_map_items = parse_request.param_map_items.get_or_insert_with(Vec::new);
    if query_type == PLACEHOLDER_POSITIONAL {
        let rewrite_template = parse_request.named_rewrite_template.unwrap_or(":pdo%d");
        let mut next_bind_number = 1;
        for placeholder_item in placeholder_items.iter_mut() {
            if placeholder_item.bind_number == -1 {
                continue;
            }
            let placeholder_name = PhpString::from(
                &query_bytes[placeholder_item.byte_start
                    ..placeholder_item.byte_start + placeholder_item.byte_length],
            );
            let mut is_mapped = false;
            let existing_name = if placeholder_name.get_byte_slice() == b"?" {
                None
            } else {
                find_map_value(
                    param_map_items,
                    &ParamMapKey::Name(placeholder_name.clone()),
                )
            };
            let rewritten_name = match existing_name {
                Some(existing_name) => {
                    is_mapped = true;
                    existing_name
                }
                None => {
                    let rewritten_name = PhpString::from(
                        rewrite_template.replace("%d", &next_bind_number.to_string()),
                    );
                    next_bind_number += 1;
                    rewritten_name
                }
            };
            placeholder_item.quoted_text = Some(rewritten_name.get_byte_slice().to_vec());
            if !is_mapped && parse_request.named_rewrite_template.is_some() {
                update_map_value(
                    param_map_items,
                    ParamMapKey::Name(placeholder_name),
                    rewritten_name.clone(),
                );
            }
            update_map_value(
                param_map_items,
                ParamMapKey::Position(placeholder_item.bind_number),
                rewritten_name,
            );
        }
    } else {
        for placeholder_item in placeholder_items.iter_mut() {
            let placeholder_name = PhpString::from(
                &query_bytes[placeholder_item.byte_start
                    ..placeholder_item.byte_start + placeholder_item.byte_length],
            );
            update_map_value(
                param_map_items,
                ParamMapKey::Position(placeholder_item.bind_number),
                placeholder_name,
            );
            placeholder_item.quoted_text = Some(b"?".to_vec());
        }
    }
    Ok(ParseOutcome::Rewritten(build_rewritten_query(
        query_bytes,
        &placeholder_items,
    )))
}

/// The value of a map entry.
pub fn find_map_value(param_map_items: &ParamMapItems, map_key: &ParamMapKey) -> Option<PhpString> {
    param_map_items
        .iter()
        .find(|(item_key, _)| item_key == map_key)
        .map(|(_, item_value)| item_value.clone())
}

/// Sets a map entry, in place when it exists (`zend_hash_update`).
fn update_map_value(
    param_map_items: &mut ParamMapItems,
    map_key: ParamMapKey,
    new_value: PhpString,
) {
    match param_map_items
        .iter_mut()
        .find(|(item_key, _)| *item_key == map_key)
    {
        Some(map_entry) => map_entry.1 = new_value,
        None => param_map_items.push((map_key, new_value)),
    }
}

fn find_param_by_name<'param>(
    param_items: &'param [BoundParam],
    param_name: &[u8],
) -> Option<&'param BoundParam> {
    param_items
        .iter()
        .find(|bound_param| match &bound_param.param_key {
            ParamKey::Name(key_name) => key_name.get_byte_slice() == param_name,
            ParamKey::Position(_) => false,
        })
}

/// The quoted text of a parameter's value for an emulated prepare.
fn quote_param_value(
    native_context: &mut dyn NativeContext,
    bound_param: &BoundParam,
    quote_bytes: &mut QuoteBytesHandler<'_>,
) -> Result<Vec<u8>, ParseFailure> {
    let param_value = bound_param.read_param_value();
    if bound_param.param_type == PARAM_LOB
        && let PhpValue::Resource(stream_resource) = &param_value
    {
        let Some(param_stream) =
            nphp_ext_api::php_stream::PhpStream::find_resource_stream(stream_resource)
        else {
            return Err(ParseFailure::ImplError(
                "HY105",
                "Expected a stream resource",
            ));
        };
        let stream_bytes = param_stream.read_remaining(native_context, None);
        return match quote_bytes(native_context, &stream_bytes, bound_param.param_type) {
            Some(Ok(quoted_text)) => Ok(quoted_text),
            Some(Err(())) => Err(ParseFailure::QuoteFailed),
            None => Ok(stream_bytes),
        };
    }
    let mut param_type = bound_param.param_type;
    if matches!(param_value, PhpValue::Null) {
        param_type = PARAM_NULL;
    }
    match param_type {
        PARAM_BOOL => Ok(if is_value_truthy(&param_value) {
            b"1".to_vec()
        } else {
            b"0".to_vec()
        }),
        PARAM_INT => {
            let int_value =
                nphp_ext_api::NativeContextShortcut::convert_to_int(native_context, &param_value);
            Ok(int_value.to_string().into_bytes())
        }
        PARAM_NULL => Ok(b"NULL".to_vec()),
        _ => {
            let string_value = native_context
                .convert_to_string(&param_value)
                .map_err(ParseFailure::Native)?;
            match quote_bytes(native_context, string_value.get_byte_slice(), param_type) {
                Some(Ok(quoted_text)) => Ok(quoted_text),
                Some(Err(())) => Err(ParseFailure::QuoteFailed),
                None => Ok(string_value.get_byte_slice().to_vec()),
            }
        }
    }
}

/// `zend_is_true()` for the scalar values a parameter holds.
fn is_value_truthy(php_value: &PhpValue) -> bool {
    match php_value {
        PhpValue::Null | PhpValue::Uninitialized => false,
        PhpValue::Bool(bool_value) => *bool_value,
        PhpValue::Int(int_value) => *int_value != 0,
        PhpValue::Float(float_value) => *float_value != 0.0,
        PhpValue::String(string_value) => {
            let string_bytes = string_value.get_byte_slice();
            !(string_bytes.is_empty() || string_bytes == b"0")
        }
        PhpValue::Array(array_value) => array_value.get_length() > 0,
        _ => true,
    }
}

/// The query with each placeholder's text replaced by its quoted text.
fn build_rewritten_query(query_bytes: &[u8], placeholder_items: &[PlaceholderItem]) -> PhpString {
    let mut rewritten_bytes = Vec::with_capacity(query_bytes.len());
    let mut copied_until = 0;
    for placeholder_item in placeholder_items {
        rewritten_bytes.extend_from_slice(&query_bytes[copied_until..placeholder_item.byte_start]);
        match &placeholder_item.quoted_text {
            Some(quoted_text) => rewritten_bytes.extend_from_slice(quoted_text),
            None => rewritten_bytes.extend_from_slice(
                &query_bytes[placeholder_item.byte_start
                    ..placeholder_item.byte_start + placeholder_item.byte_length],
            ),
        }
        copied_until = placeholder_item.byte_start + placeholder_item.byte_length;
    }
    rewritten_bytes.extend_from_slice(&query_bytes[copied_until..]);
    PhpString::from(rewritten_bytes)
}

/// One token of the query at `token_start`: its kind and where it ends,
/// as the driver's re2c scanner reads it (the longest rule that matches;
/// the first one on a tie).
pub fn scan_token(
    scanner_kind: ScannerKind,
    query_bytes: &[u8],
    token_start: usize,
) -> (TokenKind, usize) {
    if token_start >= query_bytes.len() {
        return (TokenKind::EndOfInput, token_start);
    }
    let read_byte = |byte_index: usize| query_bytes.get(byte_index).copied().unwrap_or(0);
    let mut best_match: Option<(TokenKind, usize)> = None;
    let mut offer_match = |token_kind: TokenKind, match_end: Option<usize>| {
        if let Some(match_end) = match_end
            && best_match.is_none_or(|(_, best_end)| match_end > best_end)
        {
            best_match = Some((token_kind, match_end));
        }
    };
    let first_byte = read_byte(token_start);
    let special_bytes: &[u8] = match scanner_kind {
        ScannerKind::Standard => b":?\"'/-",
        ScannerKind::Sqlite => b":?\"'`/[-",
        ScannerKind::Mysql => b":?\"'`/#-",
        ScannerKind::Pgsql => b"$eE:?\"'/-",
    };

    // Quoted strings and names.
    match scanner_kind {
        ScannerKind::Standard => {
            if first_byte == b'"' || first_byte == b'\'' {
                offer_match(
                    TokenKind::Text,
                    match_doubling_quote(query_bytes, token_start, first_byte, false),
                );
            }
        }
        ScannerKind::Sqlite => {
            if matches!(first_byte, b'"' | b'\'' | b'`') {
                offer_match(
                    TokenKind::Text,
                    match_greedy_close(query_bytes, token_start, first_byte),
                );
            }
            if first_byte == b'[' {
                offer_match(
                    TokenKind::Text,
                    match_greedy_close(query_bytes, token_start, b']'),
                );
            }
        }
        ScannerKind::Mysql => {
            if first_byte == b'"' || first_byte == b'\'' {
                offer_match(
                    TokenKind::Text,
                    match_doubling_quote(query_bytes, token_start, first_byte, true),
                );
            }
            if first_byte == b'`' {
                offer_match(
                    TokenKind::Text,
                    match_doubling_quote(query_bytes, token_start, b'`', false),
                );
            }
        }
        ScannerKind::Pgsql => {
            if (first_byte == b'e' || first_byte == b'E') && read_byte(token_start + 1) == b'\'' {
                offer_match(
                    TokenKind::Text,
                    match_doubling_quote(query_bytes, token_start + 1, b'\'', true),
                );
            }
            if first_byte == b'"' || first_byte == b'\'' {
                offer_match(
                    TokenKind::Text,
                    match_doubling_quote(query_bytes, token_start, first_byte, false),
                );
            }
            if first_byte == b'$' {
                let mut name_end = token_start + 1;
                let is_name_start = |name_byte: u8| {
                    name_byte.is_ascii_alphabetic() || name_byte == b'_' || name_byte >= 0x80
                };
                if is_name_start(read_byte(name_end)) {
                    name_end += 1;
                    while is_name_start(read_byte(name_end)) || read_byte(name_end).is_ascii_digit()
                    {
                        name_end += 1;
                    }
                }
                if read_byte(name_end) == b'$' && name_end < query_bytes.len() {
                    offer_match(TokenKind::CustomQuote, Some(name_end + 1));
                }
            }
        }
    }

    // MULTICHAR: `::...` (and `??...` except for pgsql).
    if first_byte == b':' || (first_byte == b'?' && scanner_kind != ScannerKind::Pgsql) {
        let mut repeat_end = token_start;
        while read_byte(repeat_end) == first_byte && repeat_end < query_bytes.len() {
            repeat_end += 1;
        }
        if repeat_end - token_start >= 2 {
            offer_match(TokenKind::Text, Some(repeat_end));
        }
    }
    // pgsql's ESCQUESTION: `??`.
    if scanner_kind == ScannerKind::Pgsql
        && first_byte == b'?'
        && read_byte(token_start + 1) == b'?'
    {
        offer_match(TokenKind::EscapedQuestion, Some(token_start + 2));
    }
    // BINDCHR: `:name`.
    if first_byte == b':' {
        let mut name_end = token_start + 1;
        while name_end < query_bytes.len()
            && (query_bytes[name_end].is_ascii_alphanumeric() || query_bytes[name_end] == b'_')
        {
            name_end += 1;
        }
        if name_end > token_start + 1 {
            offer_match(TokenKind::Bind, Some(name_end));
        }
    }
    // QUESTION.
    if first_byte == b'?' {
        offer_match(TokenKind::BindPosition, Some(token_start + 1));
    }
    // SPECIALS: one byte.
    if special_bytes.contains(&first_byte) {
        offer_match(TokenKind::Text, Some(token_start + 1));
    }
    // COMMENTS.
    if first_byte == b'/' && read_byte(token_start + 1) == b'*' {
        offer_match(
            TokenKind::Text,
            match_block_comment(query_bytes, token_start),
        );
    }
    let is_line_comment = match scanner_kind {
        ScannerKind::Mysql => {
            first_byte == b'#'
                || (first_byte == b'-'
                    && read_byte(token_start + 1) == b'-'
                    && matches!(
                        read_byte(token_start + 2),
                        b' ' | b'\t' | 0x0b | 0x0c | b'\r'
                    ))
        }
        _ => first_byte == b'-' && read_byte(token_start + 1) == b'-',
    };
    if is_line_comment && token_start + 1 < query_bytes.len() {
        let mut line_end = token_start;
        while line_end < query_bytes.len()
            && query_bytes[line_end] != b'\n'
            && query_bytes[line_end] != 0
        {
            line_end += 1;
        }
        offer_match(TokenKind::Text, Some(line_end));
    }
    // (ANYNOEOF \ SPECIALS)+.
    if first_byte != 0 && !special_bytes.contains(&first_byte) {
        let mut text_end = token_start;
        while text_end < query_bytes.len()
            && query_bytes[text_end] != 0
            && !special_bytes.contains(&query_bytes[text_end])
        {
            text_end += 1;
        }
        offer_match(TokenKind::Text, Some(text_end));
    }
    // A NUL byte matches no rule: it is taken as one byte of text.
    best_match.unwrap_or((TokenKind::Text, token_start + 1))
}

/// A quoted string where a doubled quote is the quote itself (and, with
/// `has_backslash_escape`, `\` escapes the next byte): the end of the
/// longest match, `None` when it isn't closed.
fn match_doubling_quote(
    query_bytes: &[u8],
    quote_start: usize,
    quote_byte: u8,
    has_backslash_escape: bool,
) -> Option<usize> {
    let mut byte_index = quote_start + 1;
    let mut last_end: Option<usize> = None;
    while byte_index < query_bytes.len() {
        let current_byte = query_bytes[byte_index];
        if current_byte == 0 {
            break;
        }
        if has_backslash_escape && current_byte == b'\\' {
            if byte_index + 1 < query_bytes.len() && query_bytes[byte_index + 1] != 0 {
                byte_index += 2;
                continue;
            }
            break;
        }
        if current_byte == quote_byte {
            last_end = Some(byte_index + 1);
            if byte_index + 1 < query_bytes.len() && query_bytes[byte_index + 1] == quote_byte {
                byte_index += 2;
                continue;
            }
            break;
        }
        byte_index += 1;
    }
    last_end
}

/// pdo_sqlite's quotes, where any byte may come inside: up to the last
/// closing byte before the end or a NUL.
fn match_greedy_close(query_bytes: &[u8], quote_start: usize, closing_byte: u8) -> Option<usize> {
    let mut last_end = None;
    let mut byte_index = quote_start + 1;
    while byte_index < query_bytes.len() && query_bytes[byte_index] != 0 {
        if query_bytes[byte_index] == closing_byte {
            last_end = Some(byte_index + 1);
        }
        byte_index += 1;
    }
    last_end
}

/// `"/*"([^*]+|[*]+[^/*])*[*]*"*/"`: the end of the comment, `None` when
/// it isn't closed.
fn match_block_comment(query_bytes: &[u8], comment_start: usize) -> Option<usize> {
    let mut byte_index = comment_start + 2;
    while byte_index < query_bytes.len() {
        if query_bytes[byte_index] == b'*' {
            let mut star_end = byte_index;
            while star_end < query_bytes.len() && query_bytes[star_end] == b'*' {
                star_end += 1;
            }
            if star_end < query_bytes.len() && query_bytes[star_end] == b'/' {
                return Some(star_end + 1);
            }
            byte_index = star_end;
            continue;
        }
        byte_index += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect_token_items(
        scanner_kind: ScannerKind,
        query_text: &str,
    ) -> Vec<(TokenKind, String)> {
        let query_bytes = query_text.as_bytes();
        let mut token_items = Vec::new();
        let mut byte_index = 0;
        loop {
            let (token_kind, token_end) = scan_token(scanner_kind, query_bytes, byte_index);
            if token_kind == TokenKind::EndOfInput {
                break;
            }
            token_items.push((
                token_kind,
                String::from_utf8_lossy(&query_bytes[byte_index..token_end]).into_owned(),
            ));
            byte_index = token_end;
        }
        token_items
    }

    #[test]
    fn test_standard_scanner_finds_placeholders() {
        let token_items = collect_token_items(
            ScannerKind::Standard,
            "select * from t where a = :name and b = ? and c = '?' -- ?\n",
        );
        let bind_items: Vec<&str> = token_items
            .iter()
            .filter(|(token_kind, _)| {
                matches!(token_kind, TokenKind::Bind | TokenKind::BindPosition)
            })
            .map(|(_, token_text)| token_text.as_str())
            .collect();
        assert_eq!(bind_items, vec![":name", "?"]);
    }

    #[test]
    fn test_doubled_quote_stays_in_string() {
        assert_eq!(match_doubling_quote(b"'a''b' ?", 0, b'\'', false), Some(6));
        assert_eq!(match_doubling_quote(b"'a''", 0, b'\'', false), Some(3));
        assert_eq!(match_doubling_quote(b"'abc", 0, b'\'', false), None);
    }

    #[test]
    fn test_mysql_scanner_reads_backslash_escape() {
        let token_items = collect_token_items(ScannerKind::Mysql, r"select '\'?' , ? # ?");
        let bind_count = token_items
            .iter()
            .filter(|(token_kind, _)| *token_kind == TokenKind::BindPosition)
            .count();
        assert_eq!(bind_count, 1);
    }

    #[test]
    fn test_pgsql_scanner_reads_dollar_quote() {
        let token_items = collect_token_items(ScannerKind::Pgsql, "select $tag$ ? $tag$, ??");
        // `e` and `E` end a text token, as in php-src's scanner (`E''`); the parser
        // skips placeholders up to the matching closing tag.
        assert!(
            token_items.contains(&(TokenKind::CustomQuote, "$tag$".to_string())),
            "{token_items:?}"
        );
        assert!(token_items.contains(&(TokenKind::EscapedQuestion, "??".to_string())));
    }
}
