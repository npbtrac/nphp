//! PHP's INI syntax: php.ini files and `parse_ini_string()`.
//!
//! A port of php-src's `zend_ini_scanner.l` (the lexer states and their
//! longest-match rules) and `zend_ini_parser.y` (sections, `key = value`,
//! `key[offset] = value`, constants, `${VAR}` references with `:-`
//! fallbacks, and the `| & ^ ~ !` expressions), with the three scanner
//! modes (`INI_SCANNER_NORMAL`, `INI_SCANNER_RAW`, `INI_SCANNER_TYPED`).
//!
//! Also here: `zend_ini_parse_quantity()`, which reads sizes like `128M`.

/// `INI_SCANNER_NORMAL`, `INI_SCANNER_RAW` and `INI_SCANNER_TYPED`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IniScannerMode {
    Normal,
    Raw,
    Typed,
}

impl IniScannerMode {
    /// The mode of a `scanner_mode` argument, `None` for an unknown one.
    pub fn from_mode_number(mode_number: i64) -> Option<Self> {
        match mode_number {
            0 => Some(Self::Normal),
            1 => Some(Self::Raw),
            2 => Some(Self::Typed),
            _ => None,
        }
    }
}

/// A value the parser gives: always text, except in typed mode.
#[derive(Debug, Clone, PartialEq)]
pub enum IniValue {
    Text(Vec<u8>),
    Int(i64),
    Float(f64),
    Bool(bool),
    Null,
}

impl IniValue {
    /// The value as text (as `convert_to_string()` makes it).
    pub fn convert_to_bytes(&self) -> Vec<u8> {
        match self {
            IniValue::Text(text_bytes) => text_bytes.clone(),
            IniValue::Int(int_value) => int_value.to_string().into_bytes(),
            IniValue::Float(float_value) => {
                nphp_runtime::float_format::format_float(*float_value, 17).into_bytes()
            }
            IniValue::Bool(true) => b"1".to_vec(),
            IniValue::Bool(false) | IniValue::Null => Vec::new(),
        }
    }
}

/// What the parser found, in order (php-src's parser callback).
#[derive(Debug, Clone, PartialEq)]
pub enum IniEvent {
    /// `[name]`.
    Section(Vec<u8>),
    /// `name = value`, or a bare `name` (no value).
    Entry {
        entry_name: Vec<u8>,
        entry_value: Option<IniValue>,
    },
    /// `name[offset] = value`.
    OffsetEntry {
        entry_name: Vec<u8>,
        entry_offset: Vec<u8>,
        entry_value: IniValue,
    },
}

/// What a value can refer to: PHP constants (`E_ALL`) and `${name}`
/// (a setting already read, then the environment).
pub trait IniLookup {
    fn find_constant(&self, constant_name: &[u8]) -> Option<Vec<u8>>;
    fn find_variable(&self, variable_name: &[u8]) -> Option<Vec<u8>>;
}

/// The value of a constant that a php.ini value can name at startup:
/// the `E_*` levels and a few others (`PHP_VERSION`, `PHP_EOL`, ...).
pub fn find_startup_constant(constant_name: &[u8]) -> Option<&'static str> {
    let constant_value = match constant_name {
        b"E_ERROR" => "1",
        b"E_WARNING" => "2",
        b"E_PARSE" => "4",
        b"E_NOTICE" => "8",
        b"E_CORE_ERROR" => "16",
        b"E_CORE_WARNING" => "32",
        b"E_COMPILE_ERROR" => "64",
        b"E_COMPILE_WARNING" => "128",
        b"E_USER_ERROR" => "256",
        b"E_USER_WARNING" => "512",
        b"E_USER_NOTICE" => "1024",
        b"E_STRICT" => "2048",
        b"E_RECOVERABLE_ERROR" => "4096",
        b"E_DEPRECATED" => "8192",
        b"E_USER_DEPRECATED" => "16384",
        b"E_ALL" => "30719",
        b"PHP_VERSION" => "8.5.13",
        b"PHP_MAJOR_VERSION" => "8",
        b"PHP_MINOR_VERSION" => "5",
        b"PHP_RELEASE_VERSION" => "13",
        b"PHP_VERSION_ID" => "80513",
        b"PHP_OS" | b"PHP_OS_FAMILY" => "Linux",
        b"PHP_EOL" => "\n",
        b"PHP_INT_MAX" => "9223372036854775807",
        b"PHP_INT_SIZE" => "8",
        b"DEFAULT_INCLUDE_PATH" => ".:/usr/local/lib/php",
        b"PHP_SHLIB_SUFFIX" => "so",
        _ => return None,
    };
    Some(constant_value)
}

/// No constants, and `${name}` from the environment only.
pub struct EnvironmentLookup;

impl IniLookup for EnvironmentLookup {
    fn find_constant(&self, _constant_name: &[u8]) -> Option<Vec<u8>> {
        None
    }

    fn find_variable(&self, variable_name: &[u8]) -> Option<Vec<u8>> {
        use std::os::unix::ffi::{OsStrExt, OsStringExt};
        let variable_name = std::ffi::OsStr::from_bytes(variable_name);
        std::env::var_os(variable_name).map(|variable_value| variable_value.into_vec())
    }
}

/// A syntax error: the message (`syntax error, unexpected '='`) and the
/// line it was found on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IniSyntaxError {
    pub error_message: String,
    pub line_number: usize,
}

/// Parses INI source, reporting each section and entry to `handle_event`.
pub fn parse_ini_source(
    source_bytes: &[u8],
    scanner_mode: IniScannerMode,
    ini_lookup: &dyn IniLookup,
    handle_event: &mut dyn FnMut(IniEvent),
) -> Result<(), IniSyntaxError> {
    let mut ini_parser = IniParser {
        ini_scanner: IniScanner::create_scanner(source_bytes, scanner_mode),
        scanner_mode,
        ini_lookup,
        peeked_token: None,
    };
    ini_parser.parse_statement_list(handle_event)
}

// ---------------------------------------------------------------------
// The scanner.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScanState {
    Initial,
    Value,
    Raw,
    SectionValue,
    SectionRaw,
    Offset,
    DoubleQuotes,
    VarName,
    VarFallback,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TokenKind {
    End,
    Section,
    Raw,
    Constant,
    Number,
    Text,
    Whitespace,
    Label,
    Offset,
    DollarCurly,
    VarName,
    QuotedString,
    Fallback,
    BoolTrue,
    BoolFalse,
    NullValue,
    EndOfLine,
    /// A character token: `=`, `]`, `"`, `}`, an operator, ...
    Char(u8),
}

impl TokenKind {
    /// How bison names the token in "unexpected ..." messages.
    fn describe_token(self) -> String {
        match self {
            TokenKind::End => "end of file".to_string(),
            TokenKind::Section => "TC_SECTION".to_string(),
            TokenKind::Raw => "TC_RAW".to_string(),
            TokenKind::Constant => "TC_CONSTANT".to_string(),
            TokenKind::Number => "TC_NUMBER".to_string(),
            TokenKind::Text => "TC_STRING".to_string(),
            TokenKind::Whitespace => "TC_WHITESPACE".to_string(),
            TokenKind::Label => "TC_LABEL".to_string(),
            TokenKind::Offset => "TC_OFFSET".to_string(),
            TokenKind::DollarCurly => "TC_DOLLAR_CURLY".to_string(),
            TokenKind::VarName => "TC_VARNAME".to_string(),
            TokenKind::QuotedString => "TC_QUOTED_STRING".to_string(),
            TokenKind::Fallback => "TC_FALLBACK".to_string(),
            TokenKind::BoolTrue => "BOOL_TRUE".to_string(),
            TokenKind::BoolFalse => "BOOL_FALSE".to_string(),
            TokenKind::NullValue => "NULL_NULL".to_string(),
            TokenKind::EndOfLine => "END_OF_LINE".to_string(),
            TokenKind::Char(token_char) => format!("'{}'", token_char as char),
        }
    }
}

#[derive(Debug, Clone)]
struct ScanToken {
    token_kind: TokenKind,
    token_value: IniValue,
}

struct IniScanner<'source> {
    source_bytes: &'source [u8],
    byte_offset: usize,
    scan_state: ScanState,
    state_stack: Vec<ScanState>,
    scanner_mode: IniScannerMode,
    line_number: usize,
}

fn is_tab_or_space(scan_byte: u8) -> bool {
    scan_byte == b' ' || scan_byte == b'\t'
}

fn is_label_char(scan_byte: u8) -> bool {
    !matches!(
        scan_byte,
        b'=' | b'\n'
            | b'\r'
            | b'\t'
            | b';'
            | b'&'
            | b'|'
            | b'^'
            | b'$'
            | b'~'
            | b'('
            | b')'
            | b'{'
            | b'}'
            | b'!'
            | b'"'
            | b'['
            | b']'
            | 0
    )
}

impl<'source> IniScanner<'source> {
    fn create_scanner(source_bytes: &'source [u8], scanner_mode: IniScannerMode) -> Self {
        // A UTF-8 byte order mark at the start is skipped.
        let byte_offset = if source_bytes.len() > 3 && source_bytes.starts_with(b"\xef\xbb\xbf") {
            3
        } else {
            0
        };
        Self {
            source_bytes,
            byte_offset,
            scan_state: ScanState::Initial,
            state_stack: Vec::new(),
            scanner_mode,
            line_number: 1,
        }
    }

    fn peek_byte(&self, ahead_count: usize) -> Option<u8> {
        self.source_bytes
            .get(self.byte_offset + ahead_count)
            .copied()
    }

    fn push_state(&mut self, new_state: ScanState) {
        self.state_stack.push(self.scan_state);
        self.scan_state = new_state;
    }

    fn pop_state(&mut self) {
        self.scan_state = self.state_stack.pop().unwrap_or(ScanState::Initial);
    }

    fn make_token(&self, token_kind: TokenKind, text_bytes: &[u8]) -> ScanToken {
        let token_value = if self.scanner_mode == IniScannerMode::Typed
            && matches!(self.scan_state, ScanState::Value | ScanState::Raw)
        {
            match token_kind {
                TokenKind::BoolTrue => IniValue::Bool(true),
                TokenKind::BoolFalse => IniValue::Bool(false),
                TokenKind::NullValue => IniValue::Null,
                _ => IniValue::Text(text_bytes.to_vec()),
            }
        } else {
            IniValue::Text(text_bytes.to_vec())
        };
        ScanToken {
            token_kind,
            token_value,
        }
    }

    fn make_char_token(&self, token_char: u8) -> ScanToken {
        ScanToken {
            token_kind: TokenKind::Char(token_char),
            token_value: IniValue::Text(Vec::new()),
        }
    }

    /// The length of a newline at the cursor plus `ahead_count`, if any.
    fn match_newline(&self, ahead_count: usize) -> Option<usize> {
        match self.peek_byte(ahead_count) {
            Some(b'\r') if self.peek_byte(ahead_count + 1) == Some(b'\n') => Some(2),
            Some(b'\r') | Some(b'\n') => Some(1),
            _ => None,
        }
    }

    /// Counts the tabs and spaces at the cursor plus `ahead_count`.
    fn count_tabs_and_spaces(&self, ahead_count: usize) -> usize {
        let mut space_count = 0;
        while self
            .peek_byte(ahead_count + space_count)
            .is_some_and(is_tab_or_space)
        {
            space_count += 1;
        }
        space_count
    }

    /// `{TABS}*[;][^\r\n]*{NEWLINE}`: the length of a comment to the end
    /// of its line.
    fn match_comment_line(&self) -> Option<usize> {
        let space_count = self.count_tabs_and_spaces(0);
        if self.peek_byte(space_count) != Some(b';') {
            return None;
        }
        let mut comment_length = space_count + 1;
        while let Some(comment_byte) = self.peek_byte(comment_length) {
            if comment_byte == b'\r' || comment_byte == b'\n' {
                break;
            }
            comment_length += 1;
        }
        self.match_newline(comment_length)
            .map(|newline_length| comment_length + newline_length)
    }

    /// `("true"|"on"|"yes")` or the false words, any case, followed by
    /// tabs and spaces: the length and the token.
    fn match_bool_word(&self) -> Option<(usize, TokenKind)> {
        const WORD_ITEMS: &[(&[u8], TokenKind)] = &[
            (b"true", TokenKind::BoolTrue),
            (b"yes", TokenKind::BoolTrue),
            (b"on", TokenKind::BoolTrue),
            (b"false", TokenKind::BoolFalse),
            (b"none", TokenKind::BoolFalse),
            (b"off", TokenKind::BoolFalse),
            (b"no", TokenKind::BoolFalse),
            (b"null", TokenKind::NullValue),
        ];
        let rest_bytes = &self.source_bytes[self.byte_offset..];
        WORD_ITEMS
            .iter()
            .filter(|(word_bytes, _)| {
                rest_bytes.len() >= word_bytes.len()
                    && rest_bytes[..word_bytes.len()].eq_ignore_ascii_case(word_bytes)
            })
            .map(|(word_bytes, token_kind)| {
                (
                    word_bytes.len() + self.count_tabs_and_spaces(word_bytes.len()),
                    *token_kind,
                )
            })
            .max_by_key(|(word_length, _)| *word_length)
    }

    /// `{CONSTANT}`: `[a-zA-Z_][a-zA-Z0-9_]*`.
    fn match_constant(&self) -> usize {
        match self.peek_byte(0) {
            Some(first_byte) if first_byte.is_ascii_alphabetic() || first_byte == b'_' => {
                let mut constant_length = 1;
                while self
                    .peek_byte(constant_length)
                    .is_some_and(|name_byte| name_byte.is_ascii_alphanumeric() || name_byte == b'_')
                {
                    constant_length += 1;
                }
                constant_length
            }
            _ => 0,
        }
    }

    /// `{NUMBER}`: `-?[0-9]+`, or a decimal number with a dot.
    fn match_number(&self) -> usize {
        let count_digits = |start_index: usize| {
            let mut digit_count = 0;
            while self
                .peek_byte(start_index + digit_count)
                .is_some_and(|digit_byte| digit_byte.is_ascii_digit())
            {
                digit_count += 1;
            }
            digit_count
        };
        let sign_length = usize::from(self.peek_byte(0) == Some(b'-'));
        let integer_length = sign_length + count_digits(sign_length);
        let integer_match = if integer_length > sign_length {
            integer_length
        } else {
            0
        };
        // DNUM has no sign: `[0-9]*[.][0-9]+` or `[0-9]+[.][0-9]*`.
        let leading_digits = count_digits(0);
        let decimal_match = if self.peek_byte(leading_digits) == Some(b'.') {
            let trailing_digits = count_digits(leading_digits + 1);
            if leading_digits + trailing_digits > 0 {
                leading_digits + 1 + trailing_digits
            } else {
                0
            }
        } else {
            0
        };
        integer_match.max(decimal_match)
    }

    /// The length of a run of characters that `is_member` accepts, where
    /// `$` counts only when not followed by `{` (and `\` escapes the next
    /// character when `has_escapes`).
    fn match_char_run(&self, is_member: fn(u8) -> bool, has_escapes: bool) -> usize {
        let mut run_length = 0;
        while let Some(run_byte) = self.peek_byte(run_length) {
            if run_byte == b'$' {
                match self.peek_byte(run_length + 1) {
                    Some(b'\\') if self.peek_byte(run_length + 2).is_some() => run_length += 3,
                    Some(next_byte) if next_byte != b'{' && next_byte != 0 => run_length += 2,
                    _ => break,
                }
            } else if has_escapes && run_byte == b'\\' {
                if self.peek_byte(run_length + 1).is_some() {
                    run_length += 2;
                } else {
                    break;
                }
            } else if is_member(run_byte) {
                run_length += 1;
            } else {
                break;
            }
        }
        run_length
    }

    /// `'...'` (at least one character): the raw string's length.
    fn match_single_quoted(&self) -> Option<usize> {
        if self.peek_byte(0) != Some(b'\'') {
            return None;
        }
        let close_offset = self.source_bytes[self.byte_offset + 1..]
            .iter()
            .position(|quoted_byte| *quoted_byte == b'\'')?;
        (close_offset > 0).then_some(close_offset + 2)
    }

    fn count_lines(&mut self, text_bytes: &[u8]) {
        let mut byte_index = 0;
        while byte_index < text_bytes.len() {
            if text_bytes[byte_index] == b'\n'
                || (text_bytes[byte_index] == b'\r'
                    && text_bytes.get(byte_index + 1) != Some(&b'\n'))
            {
                self.line_number += 1;
            }
            byte_index += 1;
        }
    }

    fn advance_by(&mut self, byte_count: usize) -> &'source [u8] {
        let start_offset = self.byte_offset;
        self.byte_offset = (self.byte_offset + byte_count).min(self.source_bytes.len());
        &self.source_bytes[start_offset..self.byte_offset]
    }

    fn scan_token(&mut self) -> ScanToken {
        loop {
            if self.byte_offset >= self.source_bytes.len() {
                if matches!(self.scan_state, ScanState::Value | ScanState::Raw) {
                    self.scan_state = ScanState::Initial;
                    return self.make_char_token(0).with_kind(TokenKind::EndOfLine);
                }
                return self.make_char_token(0).with_kind(TokenKind::End);
            }
            if let Some(scan_token) = self.scan_in_state() {
                return scan_token;
            }
        }
    }

    /// One rule of the current state; `None` to scan again (whitespace
    /// skipped).
    fn scan_in_state(&mut self) -> Option<ScanToken> {
        let current_byte = self.peek_byte(0).unwrap_or(0);
        match self.scan_state {
            ScanState::Initial => self.scan_initial(current_byte),
            ScanState::Value => self.scan_value(current_byte),
            ScanState::Raw => self.scan_raw(current_byte),
            ScanState::SectionRaw => {
                if current_byte == b']' {
                    return Some(self.scan_section_end());
                }
                let mut raw_length = 0;
                while self
                    .peek_byte(raw_length)
                    .is_some_and(|raw_byte| !matches!(raw_byte, b']' | b'\n' | b'\r'))
                {
                    raw_length += 1;
                }
                if raw_length == 0 {
                    self.advance_by(1);
                    return Some(self.make_char_token(0).with_kind(TokenKind::End));
                }
                let raw_bytes = self.advance_by(raw_length);
                Some(self.make_token(TokenKind::Raw, raw_bytes))
            }
            ScanState::SectionValue | ScanState::Offset => self.scan_section_value(current_byte),
            ScanState::DoubleQuotes => Some(self.scan_double_quotes(current_byte)),
            ScanState::VarName => Some(self.scan_var_name(current_byte)),
            ScanState::VarFallback => self.scan_var_fallback(current_byte),
        }
    }

    fn scan_initial(&mut self, current_byte: u8) -> Option<ScanToken> {
        if current_byte == b'[' {
            self.advance_by(1);
            self.scan_state = if self.scanner_mode == IniScannerMode::Raw {
                ScanState::SectionRaw
            } else {
                ScanState::SectionValue
            };
            return Some(self.make_char_token(0).with_kind(TokenKind::Section));
        }
        if let Some(comment_length) = self.match_comment_line() {
            self.advance_by(comment_length);
            self.line_number += 1;
            return Some(self.make_char_token(0).with_kind(TokenKind::EndOfLine));
        }
        let space_count = self.count_tabs_and_spaces(0);
        if let Some(newline_length) = self.match_newline(space_count) {
            self.advance_by(space_count + newline_length);
            self.line_number += 1;
            return Some(self.make_char_token(0).with_kind(TokenKind::EndOfLine));
        }
        if self.peek_byte(space_count) == Some(b'=') {
            let equals_length = space_count + 1 + self.count_tabs_and_spaces(space_count + 1);
            self.advance_by(equals_length);
            self.scan_state = if self.scanner_mode == IniScannerMode::Raw {
                ScanState::Raw
            } else {
                ScanState::Value
            };
            return Some(self.make_char_token(b'='));
        }
        // The label, possibly an option with an offset (`name[`).
        let mut label_length = 0;
        while self.peek_byte(label_length).is_some_and(is_label_char) {
            label_length += 1;
        }
        let bool_match = self.match_bool_word();
        let offset_length = if label_length > 0 && self.peek_byte(label_length) == Some(b'[') {
            Some(label_length + 1 + self.count_tabs_and_spaces(label_length + 1))
        } else {
            None
        };
        if let Some(offset_length) = offset_length
            && bool_match.is_none_or(|(bool_length, _)| offset_length > bool_length)
        {
            let label_bytes = trim_ini_whitespace(&self.advance_by(offset_length)[..label_length]);
            self.scan_state = ScanState::Offset;
            return Some(self.make_token(TokenKind::Offset, label_bytes));
        }
        if let Some((bool_length, token_kind)) = bool_match
            && bool_length >= label_length
        {
            self.advance_by(bool_length);
            return Some(self.make_bool_token(token_kind));
        }
        if label_length > 0 && is_tab_or_space(current_byte) && space_count == label_length {
            // Only tabs and spaces: skipped.
            self.advance_by(space_count);
            return None;
        }
        if label_length > 0 {
            let label_bytes = trim_ini_whitespace(self.advance_by(label_length));
            if label_bytes.is_empty() {
                return None;
            }
            return Some(self.make_token(TokenKind::Label, label_bytes));
        }
        if is_tab_or_space(current_byte) {
            self.advance_by(space_count);
            return None;
        }
        self.advance_by(1);
        if b":,.[]\"'()&|^+-/*=%$!~<>?@{}".contains(&current_byte) {
            return Some(self.make_char_token(current_byte));
        }
        Some(self.make_char_token(0).with_kind(TokenKind::End))
    }

    fn make_bool_token(&self, token_kind: TokenKind) -> ScanToken {
        let text_bytes: &[u8] = if token_kind == TokenKind::BoolTrue {
            b"1"
        } else {
            b""
        };
        self.make_token(token_kind, text_bytes)
    }

    fn scan_value(&mut self, current_byte: u8) -> Option<ScanToken> {
        if let Some(quoted_length) = self.match_single_quoted() {
            let quoted_bytes = self.advance_by(quoted_length);
            let raw_bytes = &quoted_bytes[1..quoted_bytes.len() - 1];
            self.count_lines(raw_bytes);
            return Some(self.make_token(TokenKind::Raw, raw_bytes));
        }
        if current_byte == b'$' && self.peek_byte(1) == Some(b'{') {
            self.advance_by(2);
            self.push_state(ScanState::VarName);
            return Some(self.make_char_token(0).with_kind(TokenKind::DollarCurly));
        }
        if let Some(comment_length) = self.match_comment_line() {
            self.advance_by(comment_length);
            self.line_number += 1;
            self.scan_state = ScanState::Initial;
            return Some(self.make_char_token(0).with_kind(TokenKind::EndOfLine));
        }
        let space_count = self.count_tabs_and_spaces(0);
        if let Some(newline_length) = self.match_newline(space_count) {
            self.advance_by(space_count + newline_length);
            self.line_number += 1;
            self.scan_state = ScanState::Initial;
            return Some(self.make_char_token(0).with_kind(TokenKind::EndOfLine));
        }
        if self.peek_byte(space_count) == Some(b'"') {
            self.advance_by(space_count + 1);
            self.push_state(ScanState::DoubleQuotes);
            return Some(self.make_char_token(b'"'));
        }
        if space_count > 0 {
            let space_bytes = self.advance_by(space_count);
            return Some(self.make_token(TokenKind::Whitespace, space_bytes));
        }
        if matches!(current_byte, b'&' | b'|' | b'^' | b'~' | b'(' | b')' | b'!') {
            let operator_length = 1 + self.count_tabs_and_spaces(1);
            self.advance_by(operator_length);
            return Some(self.make_char_token(current_byte));
        }
        if current_byte == b'=' {
            self.scan_state = ScanState::Initial;
            return Some(self.make_char_token(0).with_kind(TokenKind::EndOfLine));
        }
        // The longest of: a bool word, a constant, a number, a string.
        let bool_match = self.match_bool_word();
        let constant_length = self.match_constant();
        let number_length = self.match_number();
        let string_length = self.match_char_run(is_value_char, false);
        let longest_length = constant_length
            .max(number_length)
            .max(string_length)
            .max(bool_match.map_or(0, |(bool_length, _)| bool_length));
        if longest_length == 0 {
            self.advance_by(1);
            self.scan_state = ScanState::Initial;
            return Some(self.make_char_token(0).with_kind(TokenKind::EndOfLine));
        }
        if let Some((bool_length, token_kind)) = bool_match
            && bool_length == longest_length
        {
            self.advance_by(bool_length);
            return Some(self.make_bool_token(token_kind));
        }
        let token_kind = if constant_length == longest_length {
            TokenKind::Constant
        } else if number_length == longest_length {
            TokenKind::Number
        } else {
            TokenKind::Text
        };
        let token_bytes = self.advance_by(longest_length);
        Some(self.make_token(token_kind, token_bytes))
    }

    fn scan_raw(&mut self, current_byte: u8) -> Option<ScanToken> {
        if let Some(comment_length) = self.match_comment_line() {
            self.advance_by(comment_length);
            self.line_number += 1;
            self.scan_state = ScanState::Initial;
            return Some(self.make_char_token(0).with_kind(TokenKind::EndOfLine));
        }
        let space_count = self.count_tabs_and_spaces(0);
        if let Some(newline_length) = self.match_newline(space_count) {
            self.advance_by(space_count + newline_length);
            self.line_number += 1;
            self.scan_state = ScanState::Initial;
            return Some(self.make_char_token(0).with_kind(TokenKind::EndOfLine));
        }
        if space_count > 0 {
            self.advance_by(space_count);
            return None;
        }
        if matches!(current_byte, b'\n' | b'\r' | b';' | 0) {
            self.advance_by(1);
            self.scan_state = ScanState::Initial;
            return Some(self.make_char_token(0).with_kind(TokenKind::EndOfLine));
        }
        // To the end of the line; a `;` outside double quotes starts a
        // comment.
        let first_byte = current_byte;
        let mut scan_length = 0;
        let mut comment_start = None;
        while let Some(raw_byte) = self.peek_byte(scan_length) {
            match raw_byte {
                b'\n' | b'\r' => break,
                b';' if comment_start.is_none() => comment_start = Some(scan_length),
                b'"' if first_byte == b'"' => comment_start = None,
                _ => {}
            }
            scan_length += 1;
        }
        let value_length = comment_start.unwrap_or(scan_length);
        let raw_bytes = &self.source_bytes[self.byte_offset..self.byte_offset + value_length];
        self.advance_by(value_length);
        let mut raw_bytes = trim_ini_whitespace(raw_bytes);
        if raw_bytes.len() > 1 && raw_bytes[0] == b'"' && raw_bytes[raw_bytes.len() - 1] == b'"' {
            raw_bytes = &raw_bytes[1..raw_bytes.len() - 1];
        }
        Some(self.make_token(TokenKind::Raw, raw_bytes))
    }

    fn scan_section_end(&mut self) -> ScanToken {
        let space_count = self.count_tabs_and_spaces(1);
        let newline_length = self.match_newline(1 + space_count).unwrap_or(0);
        self.advance_by(1 + space_count + newline_length);
        self.scan_state = ScanState::Initial;
        self.line_number += 1;
        self.make_char_token(b']')
    }

    fn scan_section_value(&mut self, current_byte: u8) -> Option<ScanToken> {
        if let Some(quoted_length) = self.match_single_quoted() {
            let quoted_bytes = self.advance_by(quoted_length);
            let raw_bytes = &quoted_bytes[1..quoted_bytes.len() - 1];
            return Some(self.make_token(TokenKind::Raw, raw_bytes));
        }
        if self.scan_state == ScanState::SectionValue && current_byte == b']' {
            return Some(self.scan_section_end());
        }
        let space_count = self.count_tabs_and_spaces(0);
        if self.scan_state == ScanState::Offset && self.peek_byte(space_count) == Some(b']') {
            self.advance_by(space_count + 1);
            self.scan_state = ScanState::Initial;
            return Some(self.make_char_token(b']'));
        }
        if current_byte == b'$' && self.peek_byte(1) == Some(b'{') {
            self.advance_by(2);
            self.push_state(ScanState::VarName);
            return Some(self.make_char_token(0).with_kind(TokenKind::DollarCurly));
        }
        if self.peek_byte(space_count) == Some(b'"') {
            self.advance_by(space_count + 1);
            self.push_state(ScanState::DoubleQuotes);
            return Some(self.make_char_token(b'"'));
        }
        if space_count > 0 {
            let space_bytes = self.advance_by(space_count);
            return Some(self.make_token(TokenKind::Whitespace, space_bytes));
        }
        let constant_length = self.match_constant();
        let number_length = self.match_number();
        let string_length = self.match_char_run(is_section_value_char, true);
        let longest_length = constant_length.max(number_length).max(string_length);
        if longest_length == 0 {
            self.advance_by(1);
            return Some(self.make_char_token(0).with_kind(TokenKind::End));
        }
        let token_kind = if constant_length == longest_length {
            TokenKind::Constant
        } else if number_length == longest_length {
            TokenKind::Number
        } else {
            TokenKind::Text
        };
        let token_bytes = self.advance_by(longest_length);
        Some(self.make_token(token_kind, token_bytes))
    }

    fn scan_double_quotes(&mut self, current_byte: u8) -> ScanToken {
        if current_byte == b'"' {
            let closing_length = 1 + self.count_tabs_and_spaces(1);
            self.advance_by(closing_length);
            self.pop_state();
            return self.make_char_token(b'"');
        }
        if current_byte == b'$' && self.peek_byte(1) == Some(b'{') {
            self.advance_by(2);
            self.push_state(ScanState::VarName);
            return self.make_char_token(0).with_kind(TokenKind::DollarCurly);
        }
        let start_offset = self.byte_offset;
        let mut scan_offset = start_offset;
        while scan_offset < self.source_bytes.len() {
            let scan_byte = self.source_bytes[scan_offset];
            scan_offset += 1;
            match scan_byte {
                b'"' => {
                    scan_offset -= 1;
                    break;
                }
                b'$' if self.source_bytes.get(scan_offset) == Some(&b'{') => {
                    scan_offset -= 1;
                    break;
                }
                b'\\' if scan_offset < self.source_bytes.len() => {
                    let escaped_byte = self.source_bytes[scan_offset];
                    scan_offset += 1;
                    // `key="C:\path\"`: a backslash before the closing
                    // quote at the end of a line.
                    if escaped_byte == b'"'
                        && (scan_offset >= self.source_bytes.len()
                            || matches!(self.source_bytes[scan_offset], b'\n' | b'\r'))
                    {
                        scan_offset -= 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        let quoted_bytes = &self.source_bytes[start_offset..scan_offset];
        self.byte_offset = scan_offset;
        if quoted_bytes.is_empty() {
            return self.make_char_token(0).with_kind(TokenKind::End);
        }
        let escaped_bytes = unescape_quoted(quoted_bytes);
        self.count_lines(quoted_bytes);
        ScanToken {
            token_kind: TokenKind::QuotedString,
            token_value: IniValue::Text(escaped_bytes),
        }
    }

    fn scan_var_name(&mut self, current_byte: u8) -> ScanToken {
        if current_byte == b':' && self.peek_byte(1) == Some(b'-') {
            self.advance_by(2);
            self.pop_state();
            self.push_state(ScanState::VarFallback);
            return self.make_char_token(0).with_kind(TokenKind::Fallback);
        }
        if current_byte == b'}' {
            self.advance_by(1);
            self.pop_state();
            return self.make_char_token(b'}');
        }
        if !is_label_char(current_byte) {
            self.advance_by(1);
            return self.make_char_token(current_byte);
        }
        // php-src's quirk: a one-character name right before `:-` is
        // swallowed, and the fallback starts (a syntax error follows).
        if self.peek_byte(1) == Some(b':') && self.peek_byte(2) == Some(b'-') {
            self.advance_by(3);
            self.pop_state();
            self.push_state(ScanState::VarFallback);
            return self.make_char_token(0).with_kind(TokenKind::Fallback);
        }
        let mut name_length = 1;
        while let Some(name_byte) = self.peek_byte(name_length) {
            if name_byte == b':' {
                if self.peek_byte(name_length + 1) == Some(b'-') {
                    break;
                }
            } else if !is_label_char(name_byte) {
                break;
            }
            name_length += 1;
        }
        let name_bytes = trim_ini_whitespace(self.advance_by(name_length));
        self.make_token(TokenKind::VarName, name_bytes)
    }

    fn scan_var_fallback(&mut self, current_byte: u8) -> Option<ScanToken> {
        if current_byte == b'}' {
            self.advance_by(1);
            self.pop_state();
            return Some(self.make_char_token(b'}'));
        }
        if let Some(quoted_length) = self.match_single_quoted() {
            let quoted_bytes = self.advance_by(quoted_length);
            let raw_bytes = &quoted_bytes[1..quoted_bytes.len() - 1];
            return Some(self.make_token(TokenKind::Raw, raw_bytes));
        }
        if current_byte == b'$' && self.peek_byte(1) == Some(b'{') {
            self.advance_by(2);
            self.push_state(ScanState::VarName);
            return Some(self.make_char_token(0).with_kind(TokenKind::DollarCurly));
        }
        let space_count = self.count_tabs_and_spaces(0);
        if self.peek_byte(space_count) == Some(b'"') {
            self.advance_by(space_count + 1);
            self.push_state(ScanState::DoubleQuotes);
            return Some(self.make_char_token(b'"'));
        }
        if space_count > 0 {
            let space_bytes = self.advance_by(space_count);
            return Some(self.make_token(TokenKind::Whitespace, space_bytes));
        }
        let constant_length = self.match_constant();
        let number_length = self.match_number();
        let string_length = self.match_char_run(is_fallback_char, true);
        let longest_length = constant_length.max(number_length).max(string_length);
        if longest_length == 0 {
            self.advance_by(1);
            return Some(self.make_char_token(0).with_kind(TokenKind::End));
        }
        let token_kind = if constant_length == longest_length {
            TokenKind::Constant
        } else if number_length == longest_length {
            TokenKind::Number
        } else {
            TokenKind::Text
        };
        let token_bytes = self.advance_by(longest_length);
        Some(self.make_token(token_kind, token_bytes))
    }
}

impl ScanToken {
    fn with_kind(mut self, token_kind: TokenKind) -> Self {
        self.token_kind = token_kind;
        self
    }
}

/// `VALUE_CHARS` without `$`: `[^$= \t\n\r;&|^~()!"'\0]`.
fn is_value_char(scan_byte: u8) -> bool {
    !matches!(
        scan_byte,
        b'$' | b'='
            | b' '
            | b'\t'
            | b'\n'
            | b'\r'
            | b';'
            | b'&'
            | b'|'
            | b'^'
            | b'~'
            | b'('
            | b')'
            | b'!'
            | b'"'
            | b'\''
            | 0
    )
}

/// `SECTION_VALUE_CHARS` without `$` and `\`: `[^$\n\r;"'\]\\]`.
fn is_section_value_char(scan_byte: u8) -> bool {
    !matches!(
        scan_byte,
        b'$' | b'\n' | b'\r' | b';' | b'"' | b'\'' | b']' | b'\\'
    )
}

/// `FALLBACK_CHARS` without `$` and `\`: `[^$\n\r;"'}\\]`.
fn is_fallback_char(scan_byte: u8) -> bool {
    !matches!(
        scan_byte,
        b'$' | b'\n' | b'\r' | b';' | b'"' | b'\'' | b'}' | b'\\'
    )
}

/// Trims spaces, tabs and line breaks at both ends (the scanner's
/// `EAT_LEADING_WHITESPACE` and `EAT_TRAILING_WHITESPACE`).
fn trim_ini_whitespace(text_bytes: &[u8]) -> &[u8] {
    let start_index = text_bytes
        .iter()
        .position(|text_byte| !is_tab_or_space(*text_byte))
        .unwrap_or(text_bytes.len());
    let mut end_index = text_bytes.len();
    while end_index > start_index
        && matches!(text_bytes[end_index - 1], b' ' | b'\t' | b'\n' | b'\r')
    {
        end_index -= 1;
    }
    &text_bytes[start_index..end_index]
}

/// `zend_ini_escape_string()` for a double-quoted string: `\"`, `\\` and
/// `\$` lose their backslash; other escapes stay as written.
fn unescape_quoted(quoted_bytes: &[u8]) -> Vec<u8> {
    let mut result_bytes = Vec::with_capacity(quoted_bytes.len());
    let mut byte_index = 0;
    while byte_index < quoted_bytes.len() {
        let quoted_byte = quoted_bytes[byte_index];
        if quoted_byte == b'\\' {
            byte_index += 1;
            match quoted_bytes.get(byte_index) {
                None => result_bytes.push(b'\\'),
                Some(escaped_byte @ (b'"' | b'\\' | b'$')) => result_bytes.push(*escaped_byte),
                Some(escaped_byte) => {
                    result_bytes.push(b'\\');
                    result_bytes.push(*escaped_byte);
                }
            }
        } else {
            result_bytes.push(quoted_byte);
        }
        byte_index += 1;
    }
    result_bytes
}

// ---------------------------------------------------------------------
// The parser.

/// A value while it is built: its text or typed value, and whether it is
/// one number (typed mode turns it into an int or a float).
#[derive(Debug, Clone)]
struct PartialValue {
    ini_value: IniValue,
    is_number: bool,
}

impl PartialValue {
    fn create_empty() -> Self {
        Self {
            ini_value: IniValue::Text(Vec::new()),
            is_number: false,
        }
    }

    fn from_token(scan_token: ScanToken) -> Self {
        Self {
            ini_value: scan_token.token_value,
            is_number: false,
        }
    }

    /// `zend_ini_add_string()`.
    fn append_value(self, other_value: PartialValue) -> Self {
        let mut joined_bytes = self.ini_value.convert_to_bytes();
        joined_bytes.extend_from_slice(&other_value.ini_value.convert_to_bytes());
        Self {
            ini_value: IniValue::Text(joined_bytes),
            is_number: false,
        }
    }
}

struct IniParser<'source, 'lookup> {
    ini_scanner: IniScanner<'source>,
    scanner_mode: IniScannerMode,
    ini_lookup: &'lookup dyn IniLookup,
    peeked_token: Option<ScanToken>,
}

impl IniParser<'_, '_> {
    fn peek_token(&mut self) -> &ScanToken {
        if self.peeked_token.is_none() {
            self.peeked_token = Some(self.ini_scanner.scan_token());
        }
        self.peeked_token.as_ref().expect("a token was just read")
    }

    fn peek_kind(&mut self) -> TokenKind {
        self.peek_token().token_kind
    }

    fn take_token(&mut self) -> ScanToken {
        self.peek_token();
        self.peeked_token.take().expect("a token was peeked")
    }

    fn make_error(&mut self, scan_token: &ScanToken) -> IniSyntaxError {
        IniSyntaxError {
            error_message: format!(
                "syntax error, unexpected {}",
                scan_token.token_kind.describe_token()
            ),
            line_number: self.ini_scanner.line_number,
        }
    }

    fn make_expecting_error(
        &mut self,
        scan_token: &ScanToken,
        expected_text: &str,
    ) -> IniSyntaxError {
        let mut syntax_error = self.make_error(scan_token);
        syntax_error.error_message.push_str(", expecting ");
        syntax_error.error_message.push_str(expected_text);
        syntax_error
    }

    fn expect_char(&mut self, token_char: u8) -> Result<(), IniSyntaxError> {
        let scan_token = self.take_token();
        if scan_token.token_kind == TokenKind::Char(token_char) {
            Ok(())
        } else {
            let mut syntax_error = self.make_error(&scan_token);
            syntax_error.error_message.push_str(&format!(
                ", expecting {}",
                TokenKind::Char(token_char).describe_token()
            ));
            Err(syntax_error)
        }
    }

    fn parse_statement_list(
        &mut self,
        handle_event: &mut dyn FnMut(IniEvent),
    ) -> Result<(), IniSyntaxError> {
        loop {
            let scan_token = self.take_token();
            match scan_token.token_kind {
                TokenKind::End => return Ok(()),
                TokenKind::EndOfLine => {}
                TokenKind::Section => {
                    let section_value = if self.peek_kind() == TokenKind::Char(b']') {
                        PartialValue::create_empty()
                    } else {
                        self.parse_var_string_list(true)?
                    };
                    self.expect_char(b']')?;
                    handle_event(IniEvent::Section(
                        section_value.ini_value.convert_to_bytes(),
                    ));
                }
                TokenKind::Label => {
                    let entry_name = scan_token.token_value.convert_to_bytes();
                    if self.peek_kind() == TokenKind::Char(b'=') {
                        self.take_token();
                        let entry_value = self.parse_string_or_value()?;
                        handle_event(IniEvent::Entry {
                            entry_name,
                            entry_value: Some(entry_value),
                        });
                    } else {
                        handle_event(IniEvent::Entry {
                            entry_name,
                            entry_value: None,
                        });
                    }
                }
                TokenKind::Offset => {
                    let entry_name = scan_token.token_value.convert_to_bytes();
                    let entry_offset = if self.peek_kind() == TokenKind::Char(b']') {
                        PartialValue::create_empty()
                    } else {
                        self.parse_var_string_list(false)?
                    };
                    self.expect_char(b']')?;
                    self.expect_char(b'=')?;
                    let entry_value = self.parse_string_or_value()?;
                    handle_event(IniEvent::OffsetEntry {
                        entry_name,
                        entry_offset: entry_offset.ini_value.convert_to_bytes(),
                        entry_value,
                    });
                }
                _ => return Err(self.make_error(&scan_token)),
            }
        }
    }

    /// `string_or_value`: an expression, a bool word, null or nothing.
    fn parse_string_or_value(&mut self) -> Result<IniValue, IniSyntaxError> {
        match self.peek_kind() {
            TokenKind::BoolTrue | TokenKind::BoolFalse | TokenKind::NullValue => {
                Ok(self.take_token().token_value)
            }
            TokenKind::EndOfLine => {
                self.take_token();
                Ok(IniValue::Text(Vec::new()))
            }
            _ => {
                let expression_value = self.parse_expression()?;
                Ok(self.normalize_value(expression_value))
            }
        }
    }

    /// `normalize_value()`: in typed mode a lone number becomes an int or
    /// a float.
    fn normalize_value(&self, partial_value: PartialValue) -> IniValue {
        if self.scanner_mode == IniScannerMode::Typed
            && partial_value.is_number
            && let IniValue::Text(number_bytes) = &partial_value.ini_value
        {
            let number_text = String::from_utf8_lossy(number_bytes);
            if let Ok(int_value) = number_text.parse::<i64>() {
                return IniValue::Int(int_value);
            }
            if let Ok(float_value) = number_text.parse::<f64>() {
                return IniValue::Float(float_value);
            }
        }
        partial_value.ini_value
    }

    /// `expr`: `|`, `&` and `^` are left-associative with the same
    /// precedence (bison's `%left '|' '&' '^'`); `~` and `!` bind tighter.
    fn parse_expression(&mut self) -> Result<PartialValue, IniSyntaxError> {
        let mut left_value = self.parse_unary_expression()?;
        while let TokenKind::Char(operator_char @ (b'|' | b'&' | b'^')) = self.peek_kind() {
            self.take_token();
            let right_value = self.parse_unary_expression()?;
            left_value = self.apply_operator(operator_char, &left_value, Some(&right_value));
        }
        Ok(left_value)
    }

    fn parse_unary_expression(&mut self) -> Result<PartialValue, IniSyntaxError> {
        match self.peek_kind() {
            TokenKind::Char(operator_char @ (b'~' | b'!')) => {
                self.take_token();
                let operand_value = self.parse_unary_expression()?;
                Ok(self.apply_operator(operator_char, &operand_value, None))
            }
            TokenKind::Char(b'(') => {
                self.take_token();
                let inner_value = self.parse_expression()?;
                self.expect_char(b')')?;
                Ok(inner_value)
            }
            _ => self.parse_var_string_list(false),
        }
    }

    /// `zend_ini_do_op()`: the operands as C ints.
    fn apply_operator(
        &self,
        operator_char: u8,
        left_value: &PartialValue,
        right_value: Option<&PartialValue>,
    ) -> PartialValue {
        let read_int = |partial_value: &PartialValue| -> i32 {
            match &partial_value.ini_value {
                IniValue::Int(int_value) => *int_value as i32,
                IniValue::Float(float_value) => *float_value as i32,
                IniValue::Bool(bool_value) => i32::from(*bool_value),
                IniValue::Null => 0,
                IniValue::Text(text_bytes) => parse_leading_c_int(text_bytes),
            }
        };
        let left_int = read_int(left_value);
        let right_int = right_value.map_or(0, read_int);
        let result_int = match operator_char {
            b'|' => left_int | right_int,
            b'&' => left_int & right_int,
            b'^' => left_int ^ right_int,
            b'~' => !left_int,
            b'!' => i32::from(left_int == 0),
            _ => 0,
        };
        PartialValue {
            ini_value: if self.scanner_mode == IniScannerMode::Typed {
                IniValue::Int(i64::from(result_int))
            } else {
                IniValue::Text(result_int.to_string().into_bytes())
            },
            is_number: false,
        }
    }

    /// `var_string_list` (or `var_string_list_section`, where constants
    /// keep their names): strings, numbers, constants, quoted strings and
    /// `${...}` references, joined.
    fn parse_var_string_list(&mut self, is_section: bool) -> Result<PartialValue, IniSyntaxError> {
        let mut joined_value: Option<PartialValue> = None;
        loop {
            let part_value = match self.peek_kind() {
                TokenKind::DollarCurly => self.parse_variable_reference()?,
                TokenKind::Constant => {
                    let scan_token = self.take_token();
                    let constant_name = scan_token.token_value.convert_to_bytes();
                    if !is_section
                        && !constant_name.contains(&b':')
                        && let Some(constant_value) = self.ini_lookup.find_constant(&constant_name)
                    {
                        PartialValue {
                            ini_value: IniValue::Text(constant_value),
                            is_number: false,
                        }
                    } else {
                        PartialValue::from_token(scan_token)
                    }
                }
                TokenKind::Number => {
                    let scan_token = self.take_token();
                    PartialValue {
                        ini_value: scan_token.token_value,
                        is_number: !is_section,
                    }
                }
                TokenKind::Raw | TokenKind::Text | TokenKind::Whitespace => {
                    PartialValue::from_token(self.take_token())
                }
                TokenKind::Char(b'"') => {
                    self.take_token();
                    let quoted_value = self.parse_encapsed_list()?;
                    let closing_token = self.take_token();
                    if closing_token.token_kind != TokenKind::Char(b'"') {
                        return Err(self.make_expecting_error(
                            &closing_token,
                            "TC_DOLLAR_CURLY or TC_QUOTED_STRING or '\"'",
                        ));
                    }
                    quoted_value
                }
                _ => break,
            };
            joined_value = Some(match joined_value {
                None => part_value,
                Some(previous_value) => previous_value.append_value(part_value),
            });
        }
        match joined_value {
            Some(joined_value) => Ok(joined_value),
            None => {
                let scan_token = self.take_token();
                Err(self.make_error(&scan_token))
            }
        }
    }

    /// `encapsed_list`: the inside of a double-quoted string.
    fn parse_encapsed_list(&mut self) -> Result<PartialValue, IniSyntaxError> {
        let mut joined_value = PartialValue::create_empty();
        loop {
            match self.peek_kind() {
                TokenKind::QuotedString => {
                    let part_value = PartialValue::from_token(self.take_token());
                    joined_value = joined_value.append_value(part_value);
                }
                TokenKind::DollarCurly => {
                    let part_value = self.parse_variable_reference()?;
                    joined_value = joined_value.append_value(part_value);
                }
                _ => return Ok(joined_value),
            }
        }
    }

    /// `${name}` or `${name:-fallback}`: a setting already read, then the
    /// environment, then the fallback.
    fn parse_variable_reference(&mut self) -> Result<PartialValue, IniSyntaxError> {
        self.take_token();
        let name_token = self.take_token();
        if name_token.token_kind != TokenKind::VarName {
            return Err(self.make_expecting_error(&name_token, "TC_VARNAME"));
        }
        let variable_name = name_token.token_value.convert_to_bytes();
        let mut fallback_value = None;
        if self.peek_kind() == TokenKind::Fallback {
            self.take_token();
            fallback_value = Some(if self.peek_kind() == TokenKind::Char(b'}') {
                Vec::new()
            } else {
                let fallback_bytes = self
                    .parse_var_string_list(false)?
                    .ini_value
                    .convert_to_bytes();
                // A bool word or null as the whole fallback is its value.
                match fallback_bytes.trim_ascii().to_ascii_lowercase().as_slice() {
                    b"true" | b"on" | b"yes" => b"1".to_vec(),
                    b"false" | b"off" | b"no" | b"none" | b"null" => Vec::new(),
                    _ => fallback_bytes,
                }
            });
        }
        let closing_token = self.take_token();
        if closing_token.token_kind != TokenKind::Char(b'}') {
            let expected_text = if fallback_value.is_some() {
                "'}'"
            } else {
                "TC_FALLBACK or '}'"
            };
            return Err(self.make_expecting_error(&closing_token, expected_text));
        }
        // `${name:-fallback}` takes the fallback when the variable is
        // unset or empty.
        let variable_value = match (
            self.ini_lookup.find_variable(&variable_name),
            fallback_value,
        ) {
            (Some(found_value), Some(fallback_value)) if found_value.is_empty() => fallback_value,
            (Some(found_value), _) => found_value,
            (None, fallback_value) => fallback_value.unwrap_or_default(),
        };
        Ok(PartialValue {
            ini_value: IniValue::Text(variable_value),
            is_number: false,
        })
    }
}

/// C's `atoi()`: leading whitespace, a sign and digits.
fn parse_leading_c_int(text_bytes: &[u8]) -> i32 {
    let text_bytes = text_bytes.trim_ascii_start();
    let (is_negative, digit_bytes) = match text_bytes.first() {
        Some(b'-') => (true, &text_bytes[1..]),
        Some(b'+') => (false, &text_bytes[1..]),
        _ => (false, text_bytes),
    };
    let mut parsed_value: i64 = 0;
    for digit_byte in digit_bytes
        .iter()
        .take_while(|digit_byte| digit_byte.is_ascii_digit())
    {
        parsed_value =
            (parsed_value * 10 + i64::from(digit_byte - b'0')).min(i64::from(u32::MAX) + 1);
    }
    let signed_value = if is_negative {
        -parsed_value
    } else {
        parsed_value
    };
    signed_value as i32
}

// ---------------------------------------------------------------------
// Quantities.

/// `zend_ini_parse_quantity()` (`is_unsigned` false) or
/// `zend_ini_parse_uquantity()`: the value, and the warning text when the
/// quantity isn't well formed.
pub fn parse_quantity_with_error(
    quantity_bytes: &[u8],
    is_unsigned: bool,
) -> (i64, Option<String>) {
    let escaped_text = || escape_quantity_text(quantity_bytes);
    let mut digit_start = 0;
    let mut text_end = quantity_bytes.len();
    while digit_start < text_end && is_quantity_space(quantity_bytes[digit_start]) {
        digit_start += 1;
    }
    while digit_start < text_end && is_quantity_space(quantity_bytes[text_end - 1]) {
        text_end -= 1;
    }
    if digit_start == text_end {
        return (0, None);
    }
    let mut is_negative = false;
    if quantity_bytes[digit_start] == b'+' {
        digit_start += 1;
    } else if quantity_bytes[digit_start] == b'-' {
        is_negative = true;
        digit_start += 1;
    }
    let digit_at = |byte_index: usize| quantity_bytes.get(byte_index).copied().unwrap_or(0);
    if !digit_at(digit_start).is_ascii_digit() || digit_start >= text_end {
        return (
            0,
            Some(format!(
                "Invalid quantity \"{}\": no valid leading digits, interpreting as \"0\" for backwards compatibility",
                escaped_text()
            )),
        );
    }
    let mut number_base = 0;
    if digit_at(digit_start) == b'0' && !digit_at(digit_start + 1).is_ascii_digit() {
        if digit_start + 1 == text_end {
            return (0, None);
        }
        match digit_at(digit_start + 1) {
            b'g' | b'G' | b'm' | b'M' | b'k' | b'K' => {}
            prefix_char => {
                number_base = match prefix_char {
                    b'x' | b'X' => 16,
                    b'o' | b'O' => 8,
                    b'b' | b'B' => 2,
                    _ => {
                        return (
                            0,
                            Some(format!(
                                "Invalid prefix \"0{}\", interpreting as \"0\" for backwards compatibility",
                                prefix_char as char
                            )),
                        );
                    }
                };
                digit_start += 2;
                let has_digit =
                    digit_start < text_end && is_base_digit(digit_at(digit_start), number_base);
                if !has_digit {
                    return (
                        0,
                        Some(format!(
                            "Invalid quantity \"{}\": no digits after base prefix, interpreting as \"0\" for backwards compatibility",
                            escaped_text()
                        )),
                    );
                }
            }
        }
    }
    // `strtoull()` with base 0 (auto: `0x`, leading `0` for octal) or the
    // base of the prefix.
    let mut digit_index = digit_start;
    let mut effective_base = number_base;
    if effective_base == 0 {
        if digit_at(digit_index) == b'0'
            && matches!(digit_at(digit_index + 1), b'x' | b'X')
            && is_base_digit(digit_at(digit_index + 2), 16)
        {
            effective_base = 16;
            digit_index += 2;
        } else if digit_at(digit_index) == b'0' {
            effective_base = 8;
        } else {
            effective_base = 10;
        }
    }
    let mut parsed_value: u64 = 0;
    let mut is_overflow = false;
    let digits_begin = digit_index;
    while digit_index < text_end && is_base_digit(digit_at(digit_index), effective_base) {
        let digit_value = (digit_at(digit_index) as char).to_digit(36).unwrap_or(0) as u64;
        match parsed_value
            .checked_mul(effective_base as u64)
            .and_then(|scaled_value| scaled_value.checked_add(digit_value))
        {
            Some(next_value) => parsed_value = next_value,
            None => {
                is_overflow = true;
                parsed_value = u64::MAX;
            }
        }
        digit_index += 1;
    }
    if digit_index == digits_begin {
        return (
            0,
            Some(format!(
                "Invalid quantity \"{}\": no valid leading digits, interpreting as \"0\" for backwards compatibility",
                escaped_text()
            )),
        );
    }
    let mut result_value = parsed_value;
    if !is_overflow {
        if is_unsigned {
            if is_negative {
                if parsed_value == 1 && digit_index == text_end {
                    result_value = u64::MAX;
                } else {
                    is_overflow = true;
                    result_value = parsed_value.wrapping_neg();
                }
            }
        } else if is_negative && parsed_value == (i64::MAX as u64) + 1 {
            result_value = parsed_value.wrapping_neg();
        } else if parsed_value > i64::MAX as u64 {
            is_overflow = true;
        } else if is_negative {
            result_value = parsed_value.wrapping_neg();
        }
    } else if is_negative {
        result_value = parsed_value.wrapping_neg();
    }
    let mut digits_end = digit_index;
    while digits_end < text_end && is_quantity_space(quantity_bytes[digits_end]) {
        digits_end += 1;
    }
    let interpreted_text = || escape_quantity_text(&quantity_bytes[..digits_end]);
    if digits_end < text_end {
        let last_char = quantity_bytes[text_end - 1];
        let factor_shift = match last_char {
            b'g' | b'G' => 30,
            b'm' | b'M' => 20,
            b'k' | b'K' => 10,
            _ => {
                return (
                    result_value as i64,
                    Some(format!(
                        "Invalid quantity \"{}\": unknown multiplier \"{}\", interpreting as \"{}\" for backwards compatibility",
                        escaped_text(),
                        escape_quantity_text(&[last_char]),
                        interpreted_text()
                    )),
                );
            }
        };
        let factor_value: u64 = 1 << factor_shift;
        if !is_overflow {
            if is_unsigned {
                is_overflow = result_value > u64::MAX / factor_value;
            } else {
                let signed_value = result_value as i64;
                is_overflow = if signed_value > 0 {
                    signed_value > i64::MAX / factor_value as i64
                } else {
                    signed_value < i64::MIN / factor_value as i64
                };
            }
        }
        result_value = result_value.wrapping_mul(factor_value);
        if digits_end != text_end - 1 {
            return (
                result_value as i64,
                Some(format!(
                    "Invalid quantity \"{}\", interpreting as \"{}{}\" for backwards compatibility",
                    escaped_text(),
                    interpreted_text(),
                    escape_quantity_text(&[last_char])
                )),
            );
        }
    }
    if is_overflow {
        return (
            result_value as i64,
            Some(format!(
                "Invalid quantity \"{}\": value is out of range, using overflow result for backwards compatibility",
                escaped_text()
            )),
        );
    }
    (result_value as i64, None)
}

/// `zend_is_whitespace()`... as the quantity parser uses it.
fn is_quantity_space(scan_byte: u8) -> bool {
    matches!(scan_byte, b' ' | b'\t' | b'\n' | b'\r' | b'\x0b' | b'\x0c')
}

fn is_base_digit(digit_byte: u8, number_base: u32) -> bool {
    (digit_byte as char)
        .to_digit(36)
        .is_some_and(|digit_value| digit_value < number_base)
}

/// `smart_str_append_escaped()`: printable ASCII as it is, `\\` doubled,
/// the usual escapes, and other bytes as `\xHH`.
pub fn escape_quantity_text(text_bytes: &[u8]) -> String {
    let mut escaped_text = String::new();
    for text_byte in text_bytes {
        match text_byte {
            b'\n' => escaped_text.push_str("\\n"),
            b'\r' => escaped_text.push_str("\\r"),
            b'\t' => escaped_text.push_str("\\t"),
            b'\x0c' => escaped_text.push_str("\\f"),
            b'\x0b' => escaped_text.push_str("\\v"),
            b'\\' => escaped_text.push_str("\\\\"),
            b'\x1b' => escaped_text.push_str("\\e"),
            32..=126 => escaped_text.push(*text_byte as char),
            _ => escaped_text.push_str(&format!("\\x{text_byte:02X}")),
        }
    }
    escaped_text
}

#[cfg(test)]
mod ini_syntax_tests {
    use super::*;

    fn collect_event_items(source_text: &str, scanner_mode: IniScannerMode) -> Vec<IniEvent> {
        let mut event_items = Vec::new();
        parse_ini_source(
            source_text.as_bytes(),
            scanner_mode,
            &EnvironmentLookup,
            &mut |ini_event| event_items.push(ini_event),
        )
        .expect("the source parses");
        event_items
    }

    #[test]
    fn parses_entries_and_sections() {
        let event_items = collect_event_items(
            "; comment\n[PHP]\nmemory_limit = 128M\nerror = E_ALL & ~E_DEPRECATED ; x\nname = \"a b\"\ntrue_value = On\nlist[] = 1\nmap[k] = v\n",
            IniScannerMode::Normal,
        );
        assert_eq!(
            event_items,
            vec![
                IniEvent::Section(b"PHP".to_vec()),
                IniEvent::Entry {
                    entry_name: b"memory_limit".to_vec(),
                    entry_value: Some(IniValue::Text(b"128M".to_vec())),
                },
                IniEvent::Entry {
                    entry_name: b"error".to_vec(),
                    // No constants without a lookup: "E_ALL" reads as 0.
                    entry_value: Some(IniValue::Text(b"0".to_vec())),
                },
                IniEvent::Entry {
                    entry_name: b"name".to_vec(),
                    entry_value: Some(IniValue::Text(b"a b".to_vec())),
                },
                IniEvent::Entry {
                    entry_name: b"true_value".to_vec(),
                    entry_value: Some(IniValue::Text(b"1".to_vec())),
                },
                IniEvent::OffsetEntry {
                    entry_name: b"list".to_vec(),
                    entry_offset: Vec::new(),
                    entry_value: IniValue::Text(b"1".to_vec()),
                },
                IniEvent::OffsetEntry {
                    entry_name: b"map".to_vec(),
                    entry_offset: b"k".to_vec(),
                    entry_value: IniValue::Text(b"v".to_vec()),
                },
            ]
        );
    }

    #[test]
    fn parses_typed_and_raw_values() {
        let event_items = collect_event_items(
            "a = 12\nb = 1.5\nc = off\nd = null\n",
            IniScannerMode::Typed,
        );
        let value_items: Vec<_> = event_items
            .into_iter()
            .map(|ini_event| match ini_event {
                IniEvent::Entry { entry_value, .. } => entry_value,
                _ => None,
            })
            .collect();
        assert_eq!(
            value_items,
            vec![
                Some(IniValue::Int(12)),
                Some(IniValue::Float(1.5)),
                Some(IniValue::Bool(false)),
                Some(IniValue::Null)
            ]
        );
        let raw_items = collect_event_items("a = \"x;y\" ; c\nb = on\n", IniScannerMode::Raw);
        assert_eq!(
            raw_items[0],
            IniEvent::Entry {
                entry_name: b"a".to_vec(),
                entry_value: Some(IniValue::Text(b"x;y".to_vec())),
            }
        );
        assert_eq!(
            raw_items[1],
            IniEvent::Entry {
                entry_name: b"b".to_vec(),
                entry_value: Some(IniValue::Text(b"on".to_vec())),
            }
        );
    }

    #[test]
    fn reports_syntax_errors() {
        let parse_result = parse_ini_source(
            b"a = b = c\n",
            IniScannerMode::Normal,
            &EnvironmentLookup,
            &mut |_| {},
        );
        assert_eq!(
            parse_result.unwrap_err().error_message,
            "syntax error, unexpected '='"
        );
    }

    #[test]
    fn parses_quantities_like_php() {
        assert_eq!(parse_quantity_with_error(b"1K", false), (1024, None));
        assert_eq!(parse_quantity_with_error(b" 0x1fk", false), (31744, None));
        assert_eq!(parse_quantity_with_error(b"-1", true), (-1, None));
        assert_eq!(
            parse_quantity_with_error(b"abc", false),
            (
                0,
                Some("Invalid quantity \"abc\": no valid leading digits, interpreting as \"0\" for backwards compatibility".to_string())
            )
        );
        assert_eq!(
            parse_quantity_with_error(b"1Q", false),
            (
                1,
                Some("Invalid quantity \"1Q\": unknown multiplier \"Q\", interpreting as \"1\" for backwards compatibility".to_string())
            )
        );
    }
}
