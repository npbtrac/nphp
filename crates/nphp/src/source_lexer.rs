//! Splits a PHP file into tokens, as PHP 8.5's lexer does for what nphp
//! understands, and recognizes enough of the rest of PHP to name it when
//! it refuses it (`the operator "<=>"`, `attributes`).
//!
//! - Text outside `<?php ... ?>` is printed as it is. `<?php` (in any
//!   case) must be followed by whitespace or the end of the file, and
//!   takes one whitespace character (or `\r\n`) with it; `?>` takes one
//!   newline after it with it. `<?=` and the short tag `<?` are refused.
//! - The file is bytes: text outside the tags may hold any bytes.

use crate::php_messages::{E_COMPILE_WARNING, E_DEPRECATED};
use crate::script_error::{ErrorKind, ScriptError};
use crate::source_words::{MarkKind, WordKind, mark};
use crate::value_rules::{GLOBALS_NAME, SUPERGLOBAL_NAMES};
use alloc::borrow::Cow;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// A file's tokens, and what PHP warns about while it reads the file. A
/// name, and a string written with no escape, is its bytes in the source.
#[derive(Debug)]
pub struct SourceTokens<'source> {
    pub token_items: TokenList<'source>,
    pub notice_items: Vec<SourceNotice>,
}

/// A file's tokens.
#[derive(Debug)]
pub struct TokenList<'source> {
    token_items: Vec<SourceToken<'source>>,
    /// Whether one of them has memory of its own: most files' have none,
    /// and then nothing looks at each token to free it.
    owns_memory: bool,
}

impl<'source> core::ops::Deref for TokenList<'source> {
    type Target = [SourceToken<'source>];

    fn deref(&self) -> &[SourceToken<'source>] {
        &self.token_items
    }
}

impl Drop for TokenList<'_> {
    fn drop(&mut self) {
        if !self.owns_memory {
            // Safety: no tokens are fewer than there are. Those forgotten
            // have nothing to free.
            unsafe { self.token_items.set_len(0) };
        }
    }
}

/// A warning or a deprecation about how the source is written, which PHP
/// gives before the file runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceNotice {
    pub error_level: i64,
    pub error_message: String,
    pub line_number: u32,
}

/// One token and the line it starts on.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceToken<'source> {
    pub token_kind: TokenKind<'source>,
    pub line_number: u32,
    /// Which word of PHP's language a [`TokenKind::NameWord`] is.
    pub word_kind: WordKind,
}

impl SourceToken<'_> {
    #[inline]
    pub fn is_mark(&self, mark_kind: MarkKind) -> bool {
        matches!(self.token_kind, TokenKind::PunctuationMark(own_mark) if own_mark == mark_kind)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind<'source> {
    /// Text outside the tags, printed as it is.
    InlineText(Vec<u8>),
    /// `?>`, which also ends a statement.
    CloseTag,
    /// `$name` (without the `$`).
    VariableName(Cow<'source, str>),
    /// A whole number written in decimal.
    IntegerLiteral(i64),
    /// A float (`1.5`, `.5`, `1.`, `1e3`), or a whole number too large
    /// for 64 bits.
    FloatLiteral(f64),
    /// A name: a keyword (`for`, `echo`, `include`) or a function's.
    NameWord(Cow<'source, str>),
    /// `'...'`, `"..."`, a heredoc or a nowdoc with no variable in it, as
    /// its bytes once its escapes are read.
    QuotedString(Cow<'source, [u8]>),
    /// The start of a string with variables in it (`"..."` or a heredoc):
    /// its parts follow, up to [`TokenKind::TemplateEnd`].
    TemplateStart,
    /// Bytes between a string's variables, once their escapes are read.
    TemplateText(Vec<u8>),
    /// `[key]` after a [`TokenKind::VariableName`] part of a string.
    TemplateOffset(TemplateKey),
    /// `{` before `$`: the tokens of a variable, then `}`.
    TemplateCurly,
    /// `${`, with the name when one and a `}` or `[` follow: the tokens
    /// after it, then `}`.
    TemplateDollar(Option<String>),
    TemplateEnd,
    /// `( ) { } [ ] ; , = + - * / % . ++ -- == != === !== < <= > >= ! && || @`,
    /// and `$` before `$` or `{` (a variable found by its name).
    PunctuationMark(MarkKind),
    /// `(int)` and PHP's other casts, by the name PHP gives it: its
    /// parentheses hold nothing else but spaces and tabs.
    CastMark(&'static str),
    /// One of PHP's operators that nphp doesn't understand (`**`, `==`,
    /// ...).
    UnknownOperator(&'static str),
    /// The end of the file.
    FileEnd,
}

/// The offset in `"$name[key]"`.
#[derive(Debug, Clone, PartialEq)]
pub enum TemplateKey {
    WholeNumber(i64),
    /// A bare word, or a number written another way (`01`, `0x1`) or too
    /// large: PHP takes its text.
    KeyText(Vec<u8>),
    KeyVariable(String),
}

/// PHP's operators and marks, with nphp's number when it has them: in the
/// order of their first bytes ([`OPERATOR_RANGE_ITEMS`]), and those that
/// start the same, the longest first. The others are there to name them
/// when they are refused.
const OPERATOR_ITEMS: &[(&str, Option<MarkKind>)] = &[
    ("!==", Some(mark!("!=="))),
    ("!=", Some(mark!("!="))),
    ("!", Some(mark!("!"))),
    ("%=", Some(mark!("%="))),
    ("%", Some(mark!("%"))),
    ("&&", Some(mark!("&&"))),
    ("&=", Some(mark!("&="))),
    ("&", Some(mark!("&"))),
    ("(", Some(mark!("("))),
    (")", Some(mark!(")"))),
    ("**=", Some(mark!("**="))),
    ("**", Some(mark!("**"))),
    ("*=", Some(mark!("*="))),
    ("*", Some(mark!("*"))),
    ("++", Some(mark!("++"))),
    ("+=", Some(mark!("+="))),
    ("+", Some(mark!("+"))),
    (",", Some(mark!(","))),
    ("--", Some(mark!("--"))),
    ("-=", Some(mark!("-="))),
    ("->", None),
    ("-", Some(mark!("-"))),
    ("...", None),
    (".=", Some(mark!(".="))),
    (".", Some(mark!("."))),
    ("/=", Some(mark!("/="))),
    ("/", Some(mark!("/"))),
    ("::", None),
    (":", Some(mark!(":"))),
    (";", Some(mark!(";"))),
    ("<<=", Some(mark!("<<="))),
    ("<=>", Some(mark!("<=>"))),
    ("<<", Some(mark!("<<"))),
    ("<=", Some(mark!("<="))),
    ("<>", Some(mark!("<>"))),
    ("<", Some(mark!("<"))),
    ("===", Some(mark!("==="))),
    ("==", Some(mark!("=="))),
    ("=>", Some(mark!("=>"))),
    ("=", Some(mark!("="))),
    (">>=", Some(mark!(">>="))),
    (">=", Some(mark!(">="))),
    (">>", Some(mark!(">>"))),
    (">", Some(mark!(">"))),
    ("?->", None),
    ("??=", Some(mark!("??="))),
    ("??", Some(mark!("??"))),
    ("?", Some(mark!("?"))),
    ("@", Some(mark!("@"))),
    ("[", Some(mark!("["))),
    ("\\", None),
    ("]", Some(mark!("]"))),
    ("^=", Some(mark!("^="))),
    ("^", Some(mark!("^"))),
    ("`", None),
    ("{", Some(mark!("{"))),
    ("|=", Some(mark!("|="))),
    ("|>", Some(mark!("|>"))),
    ("||", Some(mark!("||"))),
    ("|", Some(mark!("|"))),
    ("}", Some(mark!("}"))),
    ("~", Some(mark!("~"))),
];

/// Where the operators that start with each ASCII byte are in
/// [`OPERATOR_ITEMS`]: the first one's index, and the one after the last.
static OPERATOR_RANGE_ITEMS: [(u8, u8); 128] = find_operator_ranges();

const fn find_operator_ranges() -> [(u8, u8); 128] {
    let mut range_items = [(0, 0); 128];
    let mut item_index = 0;
    while item_index < OPERATOR_ITEMS.len() {
        let first_byte = OPERATOR_ITEMS[item_index].0.as_bytes()[0] as usize;
        if range_items[first_byte].1 == 0 {
            range_items[first_byte].0 = item_index as u8;
        }
        range_items[first_byte].1 = item_index as u8 + 1;
        item_index += 1;
    }
    range_items
}

/// The names a cast may have, each with the one PHP gives it. Where they
/// differ, PHP 8.5 deprecates the first.
pub(crate) const CAST_NAME_ITEMS: &[(&str, &str)] = &[
    ("int", "int"),
    ("integer", "int"),
    ("float", "float"),
    ("double", "float"),
    ("real", "real"),
    ("string", "string"),
    ("binary", "string"),
    ("bool", "bool"),
    ("boolean", "bool"),
    ("array", "array"),
    ("object", "object"),
    ("unset", "unset"),
    ("void", "void"),
];

const UNCLOSED_HEREDOC: &str = "a heredoc that is never closed";
/// A heredoc's indentation that mixes tabs and spaces.
const MIXED_INDENTATION: &str = "Invalid indentation - tabs and spaces cannot be mixed";

/// Reads `source_bytes` (the file `file_name`) into tokens, ending with
/// [`TokenKind::FileEnd`].
pub fn read_source_tokens<'source>(
    source_bytes: &'source [u8],
    file_name: &'source str,
) -> Result<SourceTokens<'source>, ScriptError> {
    let mut source_lexer = SourceLexer {
        source_bytes,
        byte_offset: 0,
        line_number: 1,
        file_name,
        // Code has a token for every four bytes or so.
        token_items: Vec::with_capacity((source_bytes.len() / 4).clamp(8, 2048)),
        notice_items: Vec::new(),
        mode_items: Vec::new(),
        may_name_superglobal: false,
        owns_memory: false,
    };
    source_lexer.read_inline_text()?;
    while source_lexer.byte_offset < source_bytes.len() {
        match source_lexer.mode_items.last() {
            Some(LexerMode::TemplateText(_)) => source_lexer.read_template_part()?,
            _ => {
                source_lexer.read_plain_tokens();
                source_lexer.read_code_token()?;
            }
        }
    }
    if let Some(open_template) =
        source_lexer
            .mode_items
            .iter()
            .rev()
            .find_map(|lexer_mode| match lexer_mode {
                LexerMode::TemplateText(open_template) => Some(open_template),
                LexerMode::NestedCode { .. } => None,
            })
    {
        let (error_message, line_number) = if open_template.heredoc_label.is_some() {
            // PHP names the file's last line.
            (UNCLOSED_HEREDOC, source_lexer.line_number)
        } else {
            (
                "a string in quotes that is never closed",
                open_template.start_line,
            )
        };
        return Err(ScriptError::create_error(
            ErrorKind::SyntaxMistake,
            error_message,
            file_name,
            line_number,
        ));
    }
    let checked_count = match source_lexer.may_name_superglobal {
        true => source_lexer.token_items.len(),
        false => 0,
    };
    for source_token in &source_lexer.token_items[..checked_count] {
        // A variable PHP gives every scope: refused, or `isset` of it
        // would give `false` where PHP gives `true`.
        let variable_name: &str = match &source_token.token_kind {
            TokenKind::VariableName(variable_name) => variable_name,
            TokenKind::TemplateDollar(Some(variable_name))
            | TokenKind::TemplateOffset(TemplateKey::KeyVariable(variable_name)) => variable_name,
            _ => continue,
        };
        if variable_name.as_bytes() != GLOBALS_NAME
            && SUPERGLOBAL_NAMES.contains(&variable_name.as_bytes())
        {
            return Err(ScriptError::create_error(
                ErrorKind::NotSupported,
                format!("the variable ${variable_name} (an array in PHP)"),
                file_name,
                source_token.line_number,
            ));
        }
    }
    let line_number = source_lexer.line_number;
    source_lexer.token_items.push(SourceToken {
        token_kind: TokenKind::FileEnd,
        line_number,
        word_kind: WordKind::OTHER_NAME,
    });
    Ok(SourceTokens {
        token_items: TokenList {
            token_items: source_lexer.token_items,
            owns_memory: source_lexer.owns_memory,
        },
        notice_items: source_lexer.notice_items,
    })
}

/// Where the lexer is inside a string with variables: strings nest
/// (`"{$names["{$index}"]}"`), so it keeps a list of these, not calls.
enum LexerMode {
    /// In a string's text.
    TemplateText(OpenTemplate),
    /// In the code of `{$...}` or `${...}`, `brace_depth` braces deep.
    NestedCode { brace_depth: u32 },
}

/// What the line that closes a heredoc is indented with.
#[derive(Clone, Copy, PartialEq)]
enum HeredocIndentation {
    NoIndentation,
    OneByte(u8),
    /// Tabs and spaces: PHP's parse error.
    MixedBytes,
}

/// A string in double quotes or a heredoc being read.
struct OpenTemplate {
    /// The word that closes a heredoc; `None` for double quotes.
    heredoc_label: Option<Vec<u8>>,
    start_line: u32,
    /// Where its [`TokenKind::TemplateStart`] is in the tokens.
    start_index: usize,
    /// Where its own texts are in the tokens. A heredoc's are kept as
    /// they are written until its end gives the indentation to remove.
    text_index_items: Vec<usize>,
}

struct SourceLexer<'source> {
    source_bytes: &'source [u8],
    byte_offset: usize,
    line_number: u32,
    file_name: &'source str,
    token_items: Vec<SourceToken<'source>>,
    notice_items: Vec<SourceNotice>,
    mode_items: Vec<LexerMode>,
    /// Whether a variable's name may be one PHP gives every scope: names
    /// are only compared then.
    may_name_superglobal: bool,
    /// Whether a token has memory of its own to free.
    owns_memory: bool,
}

impl<'source> SourceLexer<'source> {
    fn create_error(&self, error_kind: ErrorKind, error_message: String) -> ScriptError {
        ScriptError::create_error(error_kind, error_message, self.file_name, self.line_number)
    }

    fn peek_byte(&self, byte_distance: usize) -> Option<u8> {
        self.source_bytes
            .get(self.byte_offset + byte_distance)
            .copied()
    }

    fn push_token(&mut self, token_kind: TokenKind<'source>, line_number: u32) {
        self.owns_memory |= matches!(
            &token_kind,
            TokenKind::InlineText(_)
                | TokenKind::TemplateText(_)
                | TokenKind::TemplateOffset(_)
                | TokenKind::TemplateDollar(_)
                | TokenKind::QuotedString(Cow::Owned(_))
                | TokenKind::VariableName(Cow::Owned(_))
        );
        self.token_items.push(SourceToken {
            token_kind,
            line_number,
            word_kind: WordKind::OTHER_NAME,
        });
    }

    /// A function of its own in a compiled program, where its size counts.
    #[cfg_attr(nphp_runtime, inline(never))]
    fn push_name(&mut self, name_text: Cow<'source, str>, line_number: u32) {
        let word_kind = WordKind::find_kind(&name_text);
        self.owns_memory |= matches!(name_text, Cow::Owned(_));
        self.token_items.push(SourceToken {
            token_kind: TokenKind::NameWord(name_text),
            line_number,
            word_kind,
        });
    }

    /// `// ...` or `# ...`: up to the end of the line, or to a `?>`,
    /// which still closes the tag, as in PHP.
    fn skip_line_comment(&mut self) {
        let comment_bytes = &self.source_bytes[self.byte_offset..];
        let comment_length = comment_bytes
            .iter()
            .enumerate()
            .find(|&(byte_offset, &comment_byte)| {
                comment_byte == b'\n'
                    || (comment_byte == b'?' && comment_bytes.get(byte_offset + 1) == Some(&b'>'))
            })
            .map_or(comment_bytes.len(), |(byte_offset, _)| byte_offset);
        self.advance_bytes(comment_length);
    }

    /// Moves past `byte_count` bytes, counting the lines in them.
    fn advance_bytes(&mut self, byte_count: usize) {
        let end_offset = (self.byte_offset + byte_count).min(self.source_bytes.len());
        let newline_count = self.source_bytes[self.byte_offset..end_offset]
            .iter()
            .filter(|&&source_byte| source_byte == b'\n')
            .count();
        self.line_number = self.line_number.saturating_add(newline_count as u32);
        self.byte_offset = end_offset;
    }

    /// Text up to the next opening tag (or the end), then the tag.
    fn read_inline_text(&mut self) -> Result<(), ScriptError> {
        let text_start = self.byte_offset;
        let text_line = self.line_number;
        let remaining_bytes = &self.source_bytes[text_start..];
        let tag_distance = remaining_bytes
            .windows(2)
            .position(|byte_pair| byte_pair == b"<?");
        let text_end = tag_distance.map_or(self.source_bytes.len(), |tag_distance| {
            text_start + tag_distance
        });
        if text_end > text_start {
            let text_bytes = self.source_bytes[text_start..text_end].to_vec();
            self.advance_bytes(text_end - text_start);
            self.push_token(TokenKind::InlineText(text_bytes), text_line);
        }
        if tag_distance.is_none() {
            return Ok(());
        }
        // At "<?".
        let tag_bytes = &self.source_bytes[self.byte_offset..];
        let is_long_tag = tag_bytes.len() >= 5 && tag_bytes[2..5].eq_ignore_ascii_case(b"php");
        if is_long_tag {
            match tag_bytes.get(5) {
                None => {
                    self.advance_bytes(5);
                    Ok(())
                }
                Some(b'\r') if tag_bytes.get(6) == Some(&b'\n') => {
                    self.advance_bytes(7);
                    Ok(())
                }
                Some(b' ' | b'\t' | b'\n' | b'\r') => {
                    self.advance_bytes(6);
                    Ok(())
                }
                Some(_) => Err(self.create_error(
                    ErrorKind::NotSupported,
                    "the short open tag \"<?\"".to_string(),
                )),
            }
        } else if tag_bytes.get(2) == Some(&b'=') {
            // `<?= <values> ?>` is `<?php echo <values> ?>`.
            let tag_line = self.line_number;
            self.advance_bytes(3);
            self.push_name("echo".into(), tag_line);
            Ok(())
        } else {
            Err(self.create_error(
                ErrorKind::NotSupported,
                "the short open tag \"<?\"".to_string(),
            ))
        }
    }

    /// The tokens most code is made of, up to one that isn't: names,
    /// variables, whole numbers, and marks that are one byte and start no
    /// other. [`Self::read_code_token`] reads the next one, whatever it is.
    fn read_plain_tokens(&mut self) {
        let source_bytes = self.source_bytes;
        let mut byte_offset = self.byte_offset;
        while let Some(&first_byte) = source_bytes.get(byte_offset) {
            let token_kind = match PLAIN_KIND_ITEMS[first_byte as usize] {
                PlainKind::BlankByte => {
                    let (blank_count, newline_count) =
                        measure_blank_bytes(&source_bytes[byte_offset..]);
                    self.line_number = self.line_number.saturating_add(newline_count);
                    byte_offset += blank_count;
                    continue;
                }
                PlainKind::NameByte => {
                    let (name_length, is_ascii) = measure_name_bytes(&source_bytes[byte_offset..]);
                    let name_end = byte_offset + name_length;
                    // `b'...'` is a string.
                    if !is_ascii
                        || (name_length == 1
                            && matches!(source_bytes.get(name_end), Some(b'\'' | b'"' | b'<')))
                    {
                        break;
                    }
                    // Safety: ASCII bytes are UTF-8.
                    let name_text = unsafe {
                        core::str::from_utf8_unchecked(&source_bytes[byte_offset..name_end])
                    };
                    let word_kind =
                        WordKind::find_kind_at(&source_bytes[byte_offset..], name_length);
                    byte_offset = name_end;
                    self.token_items.push(SourceToken {
                        token_kind: TokenKind::NameWord(Cow::Borrowed(name_text)),
                        line_number: self.line_number,
                        word_kind,
                    });
                    continue;
                }
                PlainKind::DollarSign => {
                    let name_start = byte_offset + 1;
                    let (name_length, is_ascii) = measure_name_bytes(&source_bytes[name_start..]);
                    if name_length == 0 || !is_ascii || source_bytes[name_start].is_ascii_digit() {
                        break;
                    }
                    byte_offset = name_start + name_length;
                    // Safety: as above.
                    let variable_name = unsafe {
                        core::str::from_utf8_unchecked(&source_bytes[name_start..byte_offset])
                    };
                    self.may_name_superglobal |= matches!(source_bytes[name_start], b'_' | b'G');
                    TokenKind::VariableName(Cow::Borrowed(variable_name))
                }
                PlainKind::DigitByte => {
                    let Some((digits_value, digit_count)) =
                        read_plain_digits(&source_bytes[byte_offset..])
                    else {
                        break;
                    };
                    byte_offset += digit_count;
                    TokenKind::IntegerLiteral(digits_value)
                }
                PlainKind::SingleMark(mark_kind) => {
                    byte_offset += 1;
                    TokenKind::PunctuationMark(mark_kind)
                }
                PlainKind::OtherByte => break,
            };
            self.token_items.push(SourceToken {
                token_kind,
                line_number: self.line_number,
                word_kind: WordKind::OTHER_NAME,
            });
        }
        self.byte_offset = byte_offset;
    }

    /// One token of code, or the closing tag and the text after it.
    fn read_code_token(&mut self) -> Result<(), ScriptError> {
        let Some(first_byte) = self.peek_byte(0) else {
            return Ok(());
        };
        let token_line = self.line_number;
        match first_byte {
            b' ' | b'\t' | b'\n' | b'\r' => {
                // All of them at once: lines are often indented.
                let source_bytes = self.source_bytes;
                while let Some(&space_byte @ (b' ' | b'\t' | b'\n' | b'\r')) =
                    source_bytes.get(self.byte_offset)
                {
                    self.line_number = self
                        .line_number
                        .saturating_add(u32::from(space_byte == b'\n'));
                    self.byte_offset += 1;
                }
                Ok(())
            }
            b'?' if self.peek_byte(1) == Some(b'>') => {
                self.advance_bytes(2);
                self.push_token(TokenKind::CloseTag, token_line);
                // "?>" takes one newline with it.
                if self.peek_byte(0) == Some(b'\n') {
                    self.advance_bytes(1);
                } else if self.peek_byte(0) == Some(b'\r') && self.peek_byte(1) == Some(b'\n') {
                    self.advance_bytes(2);
                }
                self.read_inline_text()
            }
            b'#' if self.peek_byte(1) == Some(b'[') => {
                Err(self.create_error(ErrorKind::NotSupported, "attributes (\"#[\")".to_string()))
            }
            b'#' => {
                self.skip_line_comment();
                Ok(())
            }
            b'/' if self.peek_byte(1) == Some(b'/') => {
                self.skip_line_comment();
                Ok(())
            }
            b'/' if self.peek_byte(1) == Some(b'*') => {
                let comment_bytes = &self.source_bytes[self.byte_offset + 2..];
                let Some(end_offset) = comment_bytes
                    .windows(2)
                    .position(|end_bytes| end_bytes == b"*/")
                else {
                    return Err(self.create_error(
                        ErrorKind::SyntaxMistake,
                        "a comment that is never closed (\"/*\" with no \"*/\")".to_string(),
                    ));
                };
                self.advance_bytes(end_offset + 4);
                Ok(())
            }
            b'$' => self.read_variable_name(token_line),
            b'0'..=b'9' => self.read_number_literal(token_line),
            b'.' if self
                .peek_byte(1)
                .is_some_and(|next_byte| next_byte.is_ascii_digit()) =>
            {
                self.read_number_literal(token_line)
            }
            b'\'' => self.read_single_quoted(token_line),
            b'"' => {
                // With no variable and no escape in it, it is its bytes in
                // the source.
                let source_bytes = self.source_bytes;
                let body_start = self.byte_offset + 1;
                if let Some(body_length) = source_bytes[body_start..]
                    .iter()
                    .position(|&body_byte| matches!(body_byte, b'"' | b'\\' | b'$' | b'{'))
                    && source_bytes[body_start + body_length] == b'"'
                {
                    self.advance_bytes(body_length + 2);
                    let body_bytes = &source_bytes[body_start..body_start + body_length];
                    self.push_token(
                        TokenKind::QuotedString(Cow::Borrowed(body_bytes)),
                        token_line,
                    );
                    return Ok(());
                }
                self.advance_bytes(1);
                self.open_template(None, token_line);
                Ok(())
            }
            b'<' if let Some((heredoc_label, is_nowdoc, start_length)) =
                self.find_heredoc_start() =>
            {
                self.advance_bytes(start_length);
                if is_nowdoc {
                    return self.read_nowdoc(&heredoc_label, token_line);
                }
                self.open_template(Some(heredoc_label), token_line);
                // The closing word may be on the first line.
                match self.find_heredoc_end(self.byte_offset, &self.find_open_label()) {
                    Some(indentation_length) => self.close_heredoc(indentation_length),
                    None => Ok(()),
                }
            }
            // `b'...'`, `b"..."` and `b<<<TEXT`: the same strings.
            b'b' | b'B' if self.is_string_prefix() => {
                self.advance_bytes(1);
                self.read_code_token()
            }
            _ if is_name_start(first_byte) => {
                let name_length = self.measure_name(self.byte_offset);
                let name_text = self.find_name_text(self.byte_offset, name_length);
                self.byte_offset += name_length;
                self.push_name(name_text, token_line);
                Ok(())
            }
            _ => self.read_operator(token_line),
        }
    }

    /// Whether the `b` here is the start of a string.
    fn is_string_prefix(&mut self) -> bool {
        match self.peek_byte(1) {
            Some(b'\'' | b'"') => true,
            Some(b'<') => {
                self.byte_offset += 1;
                let starts_heredoc = self.find_heredoc_start().is_some();
                self.byte_offset -= 1;
                starts_heredoc
            }
            _ => false,
        }
    }

    /// The length of the name that starts at `name_start`.
    fn measure_name(&self, name_start: usize) -> usize {
        measure_name_bytes(&self.source_bytes[name_start..]).0
    }

    /// The text of the name of `name_length` bytes at `name_start`.
    fn find_name_text(&self, name_start: usize, name_length: usize) -> Cow<'source, str> {
        let name_bytes = &self.source_bytes[name_start..name_start + name_length];
        if name_bytes.is_ascii() {
            // Safety: ASCII bytes are UTF-8.
            return Cow::Borrowed(unsafe { core::str::from_utf8_unchecked(name_bytes) });
        }
        String::from_utf8_lossy(name_bytes)
    }

    fn read_variable_name(&mut self, token_line: u32) -> Result<(), ScriptError> {
        // `$$name` and `${...}`: a variable found by its name, which the
        // reader reads after the `$`.
        if matches!(self.peek_byte(1), Some(b'$' | b'{')) {
            self.advance_bytes(1);
            self.push_token(TokenKind::PunctuationMark(mark!("$")), token_line);
            return Ok(());
        }
        if !self.peek_byte(1).is_some_and(is_name_start) {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                "a \"$\" that doesn't start a variable's name".to_string(),
            ));
        }
        let name_length = self.measure_name(self.byte_offset + 1);
        let variable_name = self.find_name_text(self.byte_offset + 1, name_length);
        self.byte_offset += 1 + name_length;
        self.may_name_superglobal |= variable_name.starts_with(['_', 'G']);
        self.push_token(TokenKind::VariableName(variable_name), token_line);
        Ok(())
    }

    /// A number as PHP writes it: `12`, `1.5`, `.5`, `1.`, `1e3`,
    /// `1.5E-3`, `0x1A`, `0b101`, `017`, `0o17`, with `_` between digits
    /// (`1_000`). A whole number too large for 64 bits is a float, as in
    /// PHP; what follows a number and isn't part of it (`1abc`, `0x`,
    /// `1_`) is the next token, as in PHP, which makes it a syntax error.
    fn read_number_literal(&mut self, token_line: u32) -> Result<(), ScriptError> {
        let number_bytes = &self.source_bytes[self.byte_offset..];
        let radix_number = match number_bytes.get(..2) {
            Some([b'0', b'x' | b'X']) => 16,
            Some([b'0', b'b' | b'B']) => 2,
            Some([b'0', b'o' | b'O']) => 8,
            _ => 10,
        };
        if radix_number != 10 {
            let digits_length = measure_digits(&number_bytes[2..], radix_number);
            if digits_length > 0 {
                let token_kind =
                    find_radix_number(&number_bytes[2..2 + digits_length], radix_number);
                self.advance_bytes(2 + digits_length);
                self.push_token(token_kind, token_line);
                return Ok(());
            }
        }
        let whole_length = measure_digits(number_bytes, 10);
        let mut number_length = whole_length;
        let mut is_float = false;
        if number_bytes.get(number_length) == Some(&b'.') {
            let fraction_length = measure_digits(&number_bytes[number_length + 1..], 10);
            if whole_length > 0 || fraction_length > 0 {
                is_float = true;
                number_length += 1 + fraction_length;
            }
        }
        if matches!(number_bytes.get(number_length), Some(b'e' | b'E')) {
            let sign_length = usize::from(matches!(
                number_bytes.get(number_length + 1),
                Some(b'+' | b'-')
            ));
            let exponent_start = (number_length + 1 + sign_length).min(number_bytes.len());
            let exponent_digits = measure_digits(&number_bytes[exponent_start..], 10);
            if exponent_digits > 0 {
                is_float = true;
                number_length += 1 + sign_length + exponent_digits;
            }
        }
        let number_text: String = number_bytes[..number_length]
            .iter()
            .filter(|number_byte| **number_byte != b'_')
            .map(|number_byte| char::from(*number_byte))
            .collect();
        let token_kind = if is_float {
            TokenKind::FloatLiteral(number_text.parse::<f64>().unwrap_or(f64::INFINITY))
        } else if number_text.len() > 1 && number_text.starts_with('0') {
            // `017` is octal: an 8 or a 9 in it is PHP's parse error.
            if number_text.bytes().any(|digit_byte| digit_byte > b'7') {
                return Err(self.create_error(
                    ErrorKind::SyntaxMistake,
                    "Invalid numeric literal".to_string(),
                ));
            }
            find_radix_number(&number_bytes[1..number_length], 8)
        } else {
            match number_text.parse::<i64>() {
                Ok(integer_value) => TokenKind::IntegerLiteral(integer_value),
                Err(_) => {
                    TokenKind::FloatLiteral(number_text.parse::<f64>().unwrap_or(f64::INFINITY))
                }
            }
        };
        self.advance_bytes(number_length);
        self.push_token(token_kind, token_line);
        Ok(())
    }

    /// A string in `'...'`: only `\'` and `\\` are escapes.
    fn read_single_quoted(&mut self, token_line: u32) -> Result<(), ScriptError> {
        let source_bytes = self.source_bytes;
        let body_start = self.byte_offset + 1;
        // With no escape in it, it is its bytes in the source.
        if let Some(body_length) = source_bytes[body_start..]
            .iter()
            .position(|&body_byte| matches!(body_byte, b'\'' | b'\\'))
            && source_bytes[body_start + body_length] == b'\''
        {
            self.advance_bytes(body_length + 2);
            let body_bytes = &source_bytes[body_start..body_start + body_length];
            self.push_token(
                TokenKind::QuotedString(Cow::Borrowed(body_bytes)),
                token_line,
            );
            return Ok(());
        }
        let mut read_offset = self.byte_offset + 1;
        let mut body_bytes = Vec::new();
        loop {
            let Some(&body_byte) = self.source_bytes.get(read_offset) else {
                return Err(self.create_error(
                    ErrorKind::SyntaxMistake,
                    "a string in quotes that is never closed".to_string(),
                ));
            };
            read_offset += 1;
            match (body_byte, self.source_bytes.get(read_offset)) {
                (b'\'', _) => break,
                (b'\\', Some(&escaped_byte @ (b'\'' | b'\\'))) => {
                    body_bytes.push(escaped_byte);
                    read_offset += 1;
                }
                _ => body_bytes.push(body_byte),
            }
        }
        self.advance_bytes(read_offset - self.byte_offset);
        self.push_token(TokenKind::QuotedString(Cow::Owned(body_bytes)), token_line);
        Ok(())
    }

    /// Starts a string that may have variables in it.
    fn open_template(&mut self, heredoc_label: Option<Vec<u8>>, start_line: u32) {
        let start_index = self.token_items.len();
        self.push_token(TokenKind::TemplateStart, start_line);
        self.mode_items.push(LexerMode::TemplateText(OpenTemplate {
            heredoc_label,
            start_line,
            start_index,
            text_index_items: Vec::new(),
        }));
    }

    /// The word that closes the heredoc being read; empty for a string in
    /// double quotes.
    fn find_open_label(&self) -> Vec<u8> {
        match self.mode_items.last() {
            Some(LexerMode::TemplateText(OpenTemplate {
                heredoc_label: Some(heredoc_label),
                ..
            })) => heredoc_label.clone(),
            _ => Vec::new(),
        }
    }

    /// The next part of a string: the text up to a variable or the end,
    /// and what comes there.
    fn read_template_part(&mut self) -> Result<(), ScriptError> {
        let heredoc_label = self.find_open_label();
        let is_heredoc = !heredoc_label.is_empty();
        let text_start = self.byte_offset;
        let source_bytes = self.source_bytes;
        let mut read_offset = text_start;
        while let Some(&text_byte) = source_bytes.get(read_offset) {
            let next_bytes = &source_bytes[read_offset + 1..];
            match text_byte {
                b'"' if !is_heredoc => {
                    self.push_template_text(read_offset, is_heredoc)?;
                    self.advance_bytes(1);
                    self.close_template();
                    return Ok(());
                }
                b'\\' if !is_heredoc || !matches!(next_bytes.first(), Some(b'\n' | b'\r')) => {
                    read_offset += 1;
                }
                b'\n' if is_heredoc => {
                    if let Some(indentation_length) =
                        self.find_heredoc_end(read_offset + 1, &heredoc_label)
                    {
                        // The newline before the closing word is not the
                        // string's.
                        let is_pair =
                            read_offset > text_start && source_bytes[read_offset - 1] == b'\r';
                        self.push_template_text(read_offset - usize::from(is_pair), is_heredoc)?;
                        self.advance_bytes(read_offset + 1 - self.byte_offset);
                        return self.close_heredoc(indentation_length);
                    }
                }
                b'$' if is_variable_start(next_bytes) => {
                    self.push_template_text(read_offset, is_heredoc)?;
                    return if next_bytes.first() == Some(&b'{') {
                        self.open_dollar_code();
                        Ok(())
                    } else {
                        self.read_template_variable()
                    };
                }
                b'{' if next_bytes.first() == Some(&b'$') => {
                    self.push_template_text(read_offset, is_heredoc)?;
                    let token_line = self.line_number;
                    self.advance_bytes(1);
                    self.push_token(TokenKind::TemplateCurly, token_line);
                    self.mode_items
                        .push(LexerMode::NestedCode { brace_depth: 0 });
                    return Ok(());
                }
                _ => {}
            }
            read_offset += 1;
        }
        // Never closed: the caller says so.
        self.advance_bytes(source_bytes.len() - text_start);
        Ok(())
    }

    /// Adds the text from here to `text_end` to the string being read.
    fn push_template_text(&mut self, text_end: usize, is_heredoc: bool) -> Result<(), ScriptError> {
        let text_start = self.byte_offset;
        if text_end <= text_start {
            return Ok(());
        }
        let token_line = self.line_number;
        let written_bytes = &self.source_bytes[text_start..text_end];
        let text_bytes = if is_heredoc {
            written_bytes.to_vec()
        } else {
            self.decode_escapes(written_bytes, token_line, true)?
        };
        self.advance_bytes(text_end - text_start);
        if let Some(LexerMode::TemplateText(open_template)) = self.mode_items.last_mut() {
            open_template.text_index_items.push(self.token_items.len());
        }
        self.push_token(TokenKind::TemplateText(text_bytes), token_line);
        Ok(())
    }

    /// At `$name` in a string, with the `[key]` after it.
    fn read_template_variable(&mut self) -> Result<(), ScriptError> {
        let token_line = self.line_number;
        self.read_variable_name(token_line)?;
        if self.peek_byte(0) == Some(b'[') {
            return self.read_template_offset(token_line);
        }
        let after_bytes = &self.source_bytes[self.byte_offset..];
        let property_bytes = after_bytes
            .strip_prefix(b"->")
            .or_else(|| after_bytes.strip_prefix(b"?->"));
        if property_bytes
            .and_then(|property_bytes| property_bytes.first())
            .is_some_and(|&property_byte| is_name_start(property_byte))
        {
            return Err(self.create_error(
                ErrorKind::NotSupported,
                "an object's property inside a string (\"$name->property\")".to_string(),
            ));
        }
        Ok(())
    }

    /// At the `[` of `"$name[key]"`: a whole number, a bare word or a
    /// variable, with nothing around it, as PHP reads it there.
    fn read_template_offset(&mut self, token_line: u32) -> Result<(), ScriptError> {
        let key_bytes = &self.source_bytes[self.byte_offset + 1..];
        let sign_length = usize::from(key_bytes.first() == Some(&b'-'));
        let number_bytes = &key_bytes[sign_length..];
        let radix_number = match number_bytes.get(..2) {
            Some([b'0', b'x' | b'X']) => 16,
            Some([b'0', b'b' | b'B']) => 2,
            Some([b'0', b'o' | b'O']) => 8,
            _ => 10,
        };
        let radix_length = if radix_number == 10 {
            0
        } else {
            measure_digits(&number_bytes[2..], radix_number)
        };
        let digits_length = if radix_length > 0 {
            2 + radix_length
        } else {
            measure_digits(number_bytes, 10)
        };
        let key_start = self.byte_offset + 1;
        let (template_key, key_length) = if digits_length > 0 {
            let number_text = &key_bytes[..sign_length + digits_length];
            // Written as PHP writes a whole number, it is one.
            let whole_number = core::str::from_utf8(number_text)
                .ok()
                .and_then(|number_text| {
                    let integer_value = number_text.parse::<i64>().ok()?;
                    (format!("{integer_value}") == number_text).then_some(integer_value)
                });
            (
                match whole_number {
                    Some(integer_value) => TemplateKey::WholeNumber(integer_value),
                    None => TemplateKey::KeyText(number_text.to_vec()),
                },
                number_text.len(),
            )
        } else if sign_length == 0 && key_bytes.first().copied().is_some_and(is_name_start) {
            let name_length = self.measure_name(key_start);
            (
                TemplateKey::KeyText(key_bytes[..name_length].to_vec()),
                name_length,
            )
        } else if key_bytes.first() == Some(&b'$')
            && key_bytes.get(1).copied().is_some_and(is_name_start)
        {
            let name_length = self.measure_name(key_start + 1);
            (
                TemplateKey::KeyVariable(
                    String::from_utf8_lossy(&key_bytes[1..1 + name_length]).into_owned(),
                ),
                1 + name_length,
            )
        } else {
            return Err(self.create_error(
                ErrorKind::SyntaxMistake,
                "an offset inside a string that is not a whole number, a name or a variable (\"$text[0]\")"
                    .to_string(),
            ));
        };
        if key_bytes.get(key_length) != Some(&b']') {
            return Err(self.create_error(
                ErrorKind::SyntaxMistake,
                "an offset inside a string with no \"]\" after it (\"$text[0]\")".to_string(),
            ));
        }
        self.advance_bytes(key_length + 2);
        self.may_name_superglobal |= matches!(template_key, TemplateKey::KeyVariable(_));
        self.push_token(TokenKind::TemplateOffset(template_key), token_line);
        Ok(())
    }

    /// At `${` in a string.
    fn open_dollar_code(&mut self) {
        let token_line = self.line_number;
        self.advance_bytes(2);
        let name_length = self.measure_name(self.byte_offset);
        let is_named = self.peek_byte(0).is_some_and(is_name_start)
            && matches!(self.peek_byte(name_length), Some(b'}' | b'['));
        let variable_name = is_named.then(|| {
            String::from_utf8_lossy(
                &self.source_bytes[self.byte_offset..self.byte_offset + name_length],
            )
            .into_owned()
        });
        if is_named {
            self.advance_bytes(name_length);
        }
        self.may_name_superglobal = true;
        self.push_token(TokenKind::TemplateDollar(variable_name), token_line);
        self.mode_items
            .push(LexerMode::NestedCode { brace_depth: 0 });
    }

    /// Counts the braces in a string's code: the `}` that closes it goes
    /// back to the string's text.
    fn count_brace(&mut self, mark_kind: MarkKind) {
        let Some(LexerMode::NestedCode { brace_depth }) = self.mode_items.last_mut() else {
            return;
        };
        match mark_kind {
            mark!("{") => *brace_depth += 1,
            mark!("}") if *brace_depth == 0 => {
                self.mode_items.pop();
            }
            mark!("}") => *brace_depth -= 1,
            _ => {}
        }
    }

    /// The end of a string: with no variable in it, it is one token.
    fn close_template(&mut self) {
        let Some(LexerMode::TemplateText(open_template)) = self.mode_items.pop() else {
            return;
        };
        let OpenTemplate {
            start_line,
            start_index,
            text_index_items,
            ..
        } = open_template;
        if self.token_items.len() == start_index + 1 + text_index_items.len() {
            let text_bytes = match self
                .token_items
                .pop()
                .map(|last_token| last_token.token_kind)
            {
                Some(TokenKind::TemplateText(text_bytes)) => {
                    self.token_items.pop();
                    text_bytes
                }
                _ => Vec::new(),
            };
            self.push_token(TokenKind::QuotedString(Cow::Owned(text_bytes)), start_line);
            return;
        }
        let end_line = self.line_number;
        self.push_token(TokenKind::TemplateEnd, end_line);
    }

    /// The start of a heredoc or a nowdoc here: the word that closes it,
    /// whether it is a nowdoc, and the length up to its first line.
    fn find_heredoc_start(&self) -> Option<(Vec<u8>, bool, usize)> {
        let start_bytes = self.source_bytes[self.byte_offset..].strip_prefix(b"<<<")?;
        let space_length = start_bytes
            .iter()
            .take_while(|space_byte| matches!(space_byte, b' ' | b'\t'))
            .count();
        let mut label_start = self.byte_offset + 3 + space_length;
        let quote_byte = self
            .source_bytes
            .get(label_start)
            .copied()
            .filter(|quote_byte| matches!(quote_byte, b'\'' | b'"'));
        label_start += usize::from(quote_byte.is_some());
        if !is_name_start(*self.source_bytes.get(label_start)?) {
            return None;
        }
        let mut label_end = label_start + self.measure_name(label_start);
        let heredoc_label = self.source_bytes[label_start..label_end].to_vec();
        if quote_byte.is_some() {
            if self.source_bytes.get(label_end).copied() != quote_byte {
                return None;
            }
            label_end += 1;
        }
        let newline_length = match self.source_bytes[label_end..] {
            [b'\n', ..] => 1,
            [b'\r', b'\n', ..] => 2,
            _ => return None,
        };
        Some((
            heredoc_label,
            quote_byte == Some(b'\''),
            label_end + newline_length - self.byte_offset,
        ))
    }

    /// Whether the line at `line_start` closes the heredoc: the length of
    /// the spaces and tabs before its word.
    fn find_heredoc_end(&self, line_start: usize, heredoc_label: &[u8]) -> Option<usize> {
        let line_bytes = self.source_bytes.get(line_start..)?;
        let indentation_length = line_bytes
            .iter()
            .take_while(|space_byte| matches!(space_byte, b' ' | b'\t'))
            .count();
        let after_bytes = line_bytes[indentation_length..].strip_prefix(heredoc_label)?;
        let is_longer_word = after_bytes
            .first()
            .is_some_and(|&next_byte| is_name_start(next_byte) || next_byte.is_ascii_digit());
        (!is_longer_word).then_some(indentation_length)
    }

    /// A nowdoc's lines, as they are written.
    fn read_nowdoc(&mut self, heredoc_label: &[u8], token_line: u32) -> Result<(), ScriptError> {
        let body_start = self.byte_offset;
        let mut line_start = body_start;
        let indentation_length = loop {
            if let Some(indentation_length) = self.find_heredoc_end(line_start, heredoc_label) {
                break indentation_length;
            }
            let Some(newline_distance) = self.source_bytes[line_start..]
                .iter()
                .position(|&line_byte| line_byte == b'\n')
            else {
                self.advance_bytes(self.source_bytes.len());
                return Err(
                    self.create_error(ErrorKind::SyntaxMistake, UNCLOSED_HEREDOC.to_string())
                );
            };
            line_start += newline_distance + 1;
        };
        let body_bytes = &self.source_bytes[body_start..line_start];
        let body_bytes = body_bytes
            .strip_suffix(b"\r\n")
            .or_else(|| body_bytes.strip_suffix(b"\n"))
            .unwrap_or(body_bytes);
        let body_line = self.line_number;
        self.advance_bytes(line_start - body_start);
        let text_bytes = match self.find_indentation(indentation_length) {
            HeredocIndentation::MixedBytes => return Err(self.create_mixed_error(body_line)),
            heredoc_indentation @ HeredocIndentation::OneByte(_) if !body_bytes.is_empty() => self
                .remove_indentation(
                    body_bytes,
                    body_line,
                    (heredoc_indentation, indentation_length),
                    (true, true),
                )?,
            _ => body_bytes.to_vec(),
        };
        self.push_token(TokenKind::QuotedString(Cow::Owned(text_bytes)), token_line);
        self.leave_heredoc(indentation_length + heredoc_label.len())
    }

    /// At the line that closes a heredoc, `indentation_length` spaces or
    /// tabs before its word: removes as many from each line of its texts,
    /// then reads their escapes.
    fn close_heredoc(&mut self, indentation_length: usize) -> Result<(), ScriptError> {
        let heredoc_indentation = self.find_indentation(indentation_length);
        let (start_index, text_index_items, label_length) = match self.mode_items.last_mut() {
            Some(LexerMode::TemplateText(open_template)) => (
                open_template.start_index,
                core::mem::take(&mut open_template.text_index_items),
                open_template.heredoc_label.as_ref().map_or(0, Vec::len),
            ),
            _ => return Ok(()),
        };
        // Without variables, PHP finds mixed bytes first; with some, after
        // the texts. It names the first line either way.
        let is_mixed = heredoc_indentation == HeredocIndentation::MixedBytes;
        let body_line = self.token_items[start_index].line_number + 1;
        if is_mixed && self.token_items.len() <= start_index + 2 {
            return Err(self.create_mixed_error(body_line));
        }
        // A variable at the start of the first line has no indentation.
        if heredoc_indentation != HeredocIndentation::NoIndentation
            && let Some(first_token) = self.token_items.get(start_index + 1)
            && text_index_items.first() != Some(&(start_index + 1))
        {
            let line_number = first_token.line_number;
            return Err(self.create_indentation_error(indentation_length, line_number));
        }
        for &text_index in &text_index_items {
            let text_line = self.token_items[text_index].line_number;
            let token_kind = core::mem::replace(
                &mut self.token_items[text_index].token_kind,
                TokenKind::TemplateEnd,
            );
            let TokenKind::TemplateText(mut text_bytes) = token_kind else {
                continue;
            };
            if heredoc_indentation != HeredocIndentation::NoIndentation {
                text_bytes = self.remove_indentation(
                    &text_bytes,
                    text_line,
                    (heredoc_indentation, indentation_length),
                    (
                        text_index == start_index + 1,
                        text_index + 1 == self.token_items.len(),
                    ),
                )?;
            }
            let text_bytes = self.decode_escapes(&text_bytes, text_line, false)?;
            self.token_items[text_index].token_kind = TokenKind::TemplateText(text_bytes);
        }
        if is_mixed {
            return Err(self.create_mixed_error(body_line));
        }
        if let Some(LexerMode::TemplateText(open_template)) = self.mode_items.last_mut() {
            open_template.text_index_items = text_index_items;
        }
        self.close_template();
        self.leave_heredoc(indentation_length + label_length)
    }

    /// Moves past the line that closes a heredoc. PHP takes no offset
    /// after one (`TEXT[0]`).
    fn leave_heredoc(&mut self, end_length: usize) -> Result<(), ScriptError> {
        self.advance_bytes(end_length);
        let next_byte = self.source_bytes[self.byte_offset..]
            .iter()
            .find(|next_byte| !matches!(next_byte, b' ' | b'\t' | b'\r' | b'\n'));
        if next_byte == Some(&b'[') {
            return Err(self.create_error(
                ErrorKind::SyntaxMistake,
                "unexpected \"[\" after a heredoc".to_string(),
            ));
        }
        Ok(())
    }

    /// The bytes the line that closes a heredoc is indented with, at its
    /// start.
    fn find_indentation(&self, indentation_length: usize) -> HeredocIndentation {
        let indentation_bytes =
            &self.source_bytes[self.byte_offset..self.byte_offset + indentation_length];
        match indentation_bytes.first() {
            None => HeredocIndentation::NoIndentation,
            Some(first_byte) if indentation_bytes.iter().all(|byte| byte == first_byte) => {
                HeredocIndentation::OneByte(*first_byte)
            }
            Some(_) => HeredocIndentation::MixedBytes,
        }
    }

    fn create_mixed_error(&self, line_number: u32) -> ScriptError {
        ScriptError::create_error(
            ErrorKind::SyntaxMistake,
            MIXED_INDENTATION,
            self.file_name,
            line_number,
        )
    }

    /// A heredoc's text with the indentation (its byte, how many) removed
    /// from the start of each line. `starts_line`: the text starts at the
    /// start of a line; `ends_line`: it ends where a line does. A line
    /// with nothing else may have less of it.
    fn remove_indentation(
        &self,
        text_bytes: &[u8],
        text_line: u32,
        (heredoc_indentation, indentation_length): (HeredocIndentation, usize),
        (starts_line, ends_line): (bool, bool),
    ) -> Result<Vec<u8>, ScriptError> {
        let mut kept_bytes = Vec::with_capacity(text_bytes.len());
        let mut line_number = text_line;
        let mut line_items = text_bytes.split_inclusive(|&text_byte| text_byte == b'\n');
        if !starts_line {
            kept_bytes.extend_from_slice(line_items.next().unwrap_or_default());
            line_number += 1;
        }
        let mut remove_line = |line_bytes: &[u8], ends_here: bool, line_number: u32| {
            let space_length = line_bytes
                .iter()
                .take(indentation_length)
                .take_while(|line_byte| matches!(line_byte, b' ' | b'\t'))
                .count();
            if line_bytes[..space_length]
                .iter()
                .any(|&space_byte| match heredoc_indentation {
                    HeredocIndentation::OneByte(indentation_byte) => space_byte != indentation_byte,
                    _ => false,
                })
            {
                return Err(self.create_mixed_error(line_number));
            }
            let after_bytes = &line_bytes[space_length..];
            let is_empty_line = after_bytes == b"\n"
                || after_bytes == b"\r\n"
                || (ends_here && after_bytes.is_empty());
            if space_length < indentation_length && !is_empty_line {
                return Err(self.create_indentation_error(indentation_length, line_number));
            }
            kept_bytes.extend_from_slice(after_bytes);
            Ok(())
        };
        for line_bytes in line_items {
            remove_line(line_bytes, ends_line, line_number)?;
            line_number += 1;
        }
        // A variable right after the last newline.
        if text_bytes.ends_with(b"\n") {
            remove_line(b"", ends_line, line_number)?;
        }
        Ok(kept_bytes)
    }

    fn create_indentation_error(&self, indentation_length: usize, line_number: u32) -> ScriptError {
        ScriptError::create_error(
            ErrorKind::SyntaxMistake,
            format!(
                "Invalid body indentation level (expecting an indentation level of at least {indentation_length})"
            ),
            self.file_name,
            line_number,
        )
    }

    /// The bytes of a text of a string in double quotes or of a heredoc,
    /// with PHP's escapes read; `\"` is one only in double quotes. What is
    /// not an escape stays, with its backslash (`"\q"` is `\q`).
    fn decode_escapes(
        &mut self,
        written_bytes: &[u8],
        text_line: u32,
        is_quoted: bool,
    ) -> Result<Vec<u8>, ScriptError> {
        let mut decoded_bytes = Vec::with_capacity(written_bytes.len());
        let mut line_number = text_line;
        let mut read_offset = 0;
        while let Some(&written_byte) = written_bytes.get(read_offset) {
            read_offset += 1;
            line_number += u32::from(written_byte == b'\n');
            let escape_bytes = &written_bytes[read_offset..];
            if written_byte != b'\\' || escape_bytes.is_empty() {
                decoded_bytes.push(written_byte);
                continue;
            }
            let (escaped_byte, escape_length) = match escape_bytes[0] {
                b'n' => (b'\n', 1),
                b't' => (b'\t', 1),
                b'r' => (b'\r', 1),
                b'v' => (0x0B, 1),
                b'e' => (0x1B, 1),
                b'f' => (0x0C, 1),
                b'\\' | b'$' => (escape_bytes[0], 1),
                b'"' if is_quoted => (b'"', 1),
                b'0'..=b'7' => {
                    let digits_length = escape_bytes
                        .iter()
                        .take(3)
                        .take_while(|digit_byte| matches!(digit_byte, b'0'..=b'7'))
                        .count();
                    let octal_value = escape_bytes[..digits_length]
                        .iter()
                        .fold(0u32, |octal_value, digit_byte| {
                            octal_value * 8 + u32::from(digit_byte - b'0')
                        });
                    if octal_value > 0xFF {
                        self.notice_items.push(SourceNotice {
                            error_level: E_COMPILE_WARNING,
                            error_message: format!(
                                "Octal escape sequence overflow \\{octal_value:o} is greater than \\377"
                            ),
                            line_number,
                        });
                    }
                    (octal_value as u8, digits_length)
                }
                b'x' | b'X' if escape_bytes.get(1).is_some_and(u8::is_ascii_hexdigit) => {
                    let digits_length = escape_bytes[1..]
                        .iter()
                        .take(2)
                        .take_while(|digit_byte| digit_byte.is_ascii_hexdigit())
                        .count();
                    let hex_value = escape_bytes[1..1 + digits_length]
                        .iter()
                        .filter_map(|&digit_byte| char::from(digit_byte).to_digit(16))
                        .fold(0u32, |hex_value, digit_value| hex_value * 16 + digit_value);
                    (hex_value as u8, 1 + digits_length)
                }
                b'u' if escape_bytes.get(1) == Some(&b'{') => {
                    let escape_length = push_codepoint(&escape_bytes[2..], &mut decoded_bytes)
                        .map_err(|error_message| {
                            ScriptError::create_error(
                                ErrorKind::SyntaxMistake,
                                error_message,
                                self.file_name,
                                line_number,
                            )
                        })?;
                    read_offset += 2 + escape_length;
                    continue;
                }
                _ => {
                    decoded_bytes.push(b'\\');
                    continue;
                }
            };
            decoded_bytes.push(escaped_byte);
            read_offset += escape_length;
        }
        Ok(decoded_bytes)
    }

    /// `(int)`, in any case, with spaces and tabs in its parentheses:
    /// whether one starts here, and is read.
    fn read_cast(&mut self, token_line: u32) -> Result<bool, ScriptError> {
        let remaining_bytes = &self.source_bytes[self.byte_offset..];
        let count_blanks = |from_offset: usize| {
            remaining_bytes[from_offset..]
                .iter()
                .take_while(|text_byte| matches!(text_byte, b' ' | b'\t'))
                .count()
        };
        if remaining_bytes.first() != Some(&b'(') {
            return Ok(false);
        }
        let name_start = 1 + count_blanks(1);
        let name_length = remaining_bytes[name_start..]
            .iter()
            .take(8)
            .take_while(|text_byte| text_byte.is_ascii_alphabetic())
            .count();
        let name_end = name_start + name_length;
        let cast_end = name_end + count_blanks(name_end);
        if remaining_bytes.get(cast_end) != Some(&b')') {
            return Ok(false);
        }
        let written_name = &remaining_bytes[name_start..name_end];
        let Some(&(cast_word, cast_name)) = CAST_NAME_ITEMS
            .iter()
            .find(|(cast_word, _)| cast_word.as_bytes().eq_ignore_ascii_case(written_name))
        else {
            return Ok(false);
        };
        if cast_name == "real" {
            return Err(ScriptError::create_error(
                ErrorKind::SyntaxMistake,
                "The (real) cast has been removed, use (float) instead".to_string(),
                self.file_name,
                token_line,
            ));
        }
        if cast_word != cast_name {
            self.notice_items.push(SourceNotice {
                error_level: E_DEPRECATED,
                error_message: format!(
                    "Non-canonical cast ({cast_word}) is deprecated, use the ({cast_name}) cast instead"
                ),
                line_number: token_line,
            });
        }
        self.advance_bytes(cast_end + 1);
        self.push_token(TokenKind::CastMark(cast_name), token_line);
        Ok(true)
    }

    fn read_operator(&mut self, token_line: u32) -> Result<(), ScriptError> {
        let remaining_bytes = &self.source_bytes[self.byte_offset..];
        if remaining_bytes[0] == b'(' && self.read_cast(token_line)? {
            return Ok(());
        }
        let (range_start, range_end) = OPERATOR_RANGE_ITEMS
            .get(remaining_bytes[0] as usize)
            .copied()
            .unwrap_or_default();
        for &(operator_text, mark_kind) in &OPERATOR_ITEMS[range_start as usize..range_end as usize]
        {
            // The first byte is the range's; a call to compare one or two
            // more would take longer than looking at them.
            let other_bytes = &operator_text.as_bytes()[1..];
            if !other_bytes
                .iter()
                .zip(&remaining_bytes[1..])
                .all(|(operator_byte, source_byte)| operator_byte == source_byte)
                || remaining_bytes.len() <= other_bytes.len()
            {
                continue;
            }
            self.byte_offset += operator_text.len();
            if let Some(mark_kind) = mark_kind {
                self.push_token(TokenKind::PunctuationMark(mark_kind), token_line);
                self.count_brace(mark_kind);
            } else {
                self.push_token(TokenKind::UnknownOperator(operator_text), token_line);
            }
            return Ok(());
        }
        let shown_byte = remaining_bytes[0];
        let error_message = if shown_byte.is_ascii_graphic() {
            format!("unexpected character \"{}\"", shown_byte as char)
        } else {
            format!("unexpected byte 0x{shown_byte:02X}")
        };
        Err(self.create_error(ErrorKind::SyntaxMistake, error_message))
    }
}

/// What [`SourceLexer::read_plain_tokens`] does at a byte.
#[derive(Clone, Copy)]
enum PlainKind {
    BlankByte,
    NameByte,
    DollarSign,
    DigitByte,
    SingleMark(MarkKind),
    OtherByte,
}

static PLAIN_KIND_ITEMS: [PlainKind; 256] = find_plain_kinds();

const fn find_plain_kinds() -> [PlainKind; 256] {
    let mut plain_kind_items = [PlainKind::OtherByte; 256];
    let mut first_byte = 0;
    while first_byte < 256 {
        plain_kind_items[first_byte] = match first_byte as u8 {
            b' ' | b'\t' | b'\n' | b'\r' => PlainKind::BlankByte,
            b'$' => PlainKind::DollarSign,
            b'0'..=b'9' => PlainKind::DigitByte,
            b';' => PlainKind::SingleMark(mark!(";")),
            b',' => PlainKind::SingleMark(mark!(",")),
            b')' => PlainKind::SingleMark(mark!(")")),
            b'[' => PlainKind::SingleMark(mark!("[")),
            b']' => PlainKind::SingleMark(mark!("]")),
            b'@' => PlainKind::SingleMark(mark!("@")),
            name_byte if is_name_start(name_byte) => PlainKind::NameByte,
            _ => PlainKind::OtherByte,
        };
        first_byte += 1;
    }
    plain_kind_items
}

/// How many bytes of a name `name_bytes` starts with, and whether they are
/// all ASCII. Sixteen are looked at in a few steps: the end of a name is
/// nothing the processor could guess.
#[inline]
pub(crate) fn measure_name_bytes(name_bytes: &[u8]) -> (usize, bool) {
    use core::arch::x86_64::{
        __m128i, _mm_add_epi8, _mm_cmpeq_epi8, _mm_cmplt_epi8, _mm_loadu_si128, _mm_movemask_epi8,
        _mm_or_si128, _mm_set1_epi8,
    };
    if let Some(first_bytes) = name_bytes.first_chunk::<16>() {
        // Safety: the load reads the 16 bytes; every x86-64 processor has
        // these instructions.
        let (name_mask, high_mask) = unsafe {
            let byte_items = _mm_loadu_si128(first_bytes.as_ptr() as *const __m128i);
            // Those in a range of `count` bytes from `first` are the lowest
            // signed numbers once moved down by it.
            let find_range = |moved_items: __m128i, range_start: u8, byte_count: u8| {
                _mm_cmplt_epi8(
                    _mm_add_epi8(
                        moved_items,
                        _mm_set1_epi8(0x80u8.wrapping_sub(range_start) as i8),
                    ),
                    _mm_set1_epi8(0x80u8.wrapping_add(byte_count) as i8),
                )
            };
            let letter_items = find_range(_mm_or_si128(byte_items, _mm_set1_epi8(0x20)), b'a', 26);
            let other_items = _mm_or_si128(
                find_range(byte_items, b'0', 10),
                _mm_cmpeq_epi8(byte_items, _mm_set1_epi8(b'_' as i8)),
            );
            let high_mask = _mm_movemask_epi8(byte_items) as u32;
            let name_mask = _mm_movemask_epi8(_mm_or_si128(letter_items, other_items)) as u32;
            (name_mask | high_mask, high_mask)
        };
        let name_length = (!name_mask).trailing_zeros() as usize;
        if name_length < 16 {
            return (name_length, high_mask & ((1 << name_length) - 1) == 0);
        }
    }
    let name_length = name_bytes
        .iter()
        .position(|&name_byte| !NAME_BYTE_ITEMS[name_byte as usize])
        .unwrap_or(name_bytes.len());
    (name_length, name_bytes[..name_length].is_ascii())
}

/// How many of the first bytes are blank, one at least, and how many of
/// them end a line: up to 16 at once.
#[inline]
pub(crate) fn measure_blank_bytes(blank_bytes: &[u8]) -> (usize, u32) {
    use core::arch::x86_64::{
        __m128i, _mm_cmpeq_epi8, _mm_loadu_si128, _mm_movemask_epi8, _mm_or_si128, _mm_set1_epi8,
    };
    let Some(first_bytes) = blank_bytes.first_chunk::<16>() else {
        return (1, u32::from(blank_bytes[0] == b'\n'));
    };
    // Most are one space: a step the processor guesses right, and goes on
    // without waiting for the count.
    if first_bytes[0] == b' ' && first_bytes[1] > b' ' {
        return (1, 0);
    }
    // Safety: the load reads the 16 bytes; every x86-64 processor has
    // these instructions.
    let (blank_mask, newline_mask) = unsafe {
        let byte_items = _mm_loadu_si128(first_bytes.as_ptr() as *const __m128i);
        let find_byte =
            |wanted_byte: u8| _mm_cmpeq_epi8(byte_items, _mm_set1_epi8(wanted_byte as i8));
        let newline_items = find_byte(b'\n');
        let blank_items = _mm_or_si128(
            _mm_or_si128(find_byte(b' '), newline_items),
            _mm_or_si128(find_byte(b'\t'), find_byte(b'\r')),
        );
        (
            _mm_movemask_epi8(blank_items) as u32,
            _mm_movemask_epi8(newline_items) as u32,
        )
    };
    let blank_count = (!blank_mask).trailing_zeros();
    let newline_count = (newline_mask & ((1 << blank_count) - 1)).count_ones();
    (blank_count as usize, newline_count)
}

/// A whole number of a few digits with nothing of a longer number after
/// it, and how many digits it has.
fn read_plain_digits(number_bytes: &[u8]) -> Option<(i64, usize)> {
    let mut digits_value = 0;
    let mut digit_count = 0;
    while let Some(&digit_byte) = number_bytes.get(digit_count)
        && digit_byte.is_ascii_digit()
        && digit_count < 18
    {
        digits_value = digits_value * 10 + i64::from(digit_byte - b'0');
        digit_count += 1;
    }
    let is_whole = (number_bytes[0] != b'0' || digit_count == 1)
        && !number_bytes.get(digit_count).is_some_and(|&next_byte| {
            next_byte == b'.' || next_byte == b'_' || next_byte.is_ascii_alphanumeric()
        });
    is_whole.then_some((digits_value, digit_count))
}

/// Whether each byte can be in a name, after its first.
pub(crate) static NAME_BYTE_ITEMS: [bool; 256] = find_name_bytes();

const fn find_name_bytes() -> [bool; 256] {
    let mut name_byte_items = [false; 256];
    let mut name_byte = 0;
    while name_byte < 256 {
        name_byte_items[name_byte] =
            is_name_start(name_byte as u8) || (name_byte as u8).is_ascii_digit();
        name_byte += 1;
    }
    name_byte_items
}

/// A byte that starts a name in PHP: a letter, `_`, or a byte from
/// 0x80 up.
const fn is_name_start(name_byte: u8) -> bool {
    name_byte.is_ascii_alphabetic() || name_byte == b'_' || name_byte >= 0x80
}

/// Whether a variable starts at the `$` before `next_bytes`.
fn is_variable_start(next_bytes: &[u8]) -> bool {
    next_bytes
        .first()
        .is_some_and(|&next_byte| next_byte == b'{' || is_name_start(next_byte))
}

/// Adds the character of `\u{...}` whose digits start `digit_bytes`, as
/// UTF-8 (a surrogate too, as PHP does); gives the length up to the `}`.
fn push_codepoint(digit_bytes: &[u8], decoded_bytes: &mut Vec<u8>) -> Result<usize, &'static str> {
    let digits_length = digit_bytes
        .iter()
        .take_while(|digit_byte| digit_byte.is_ascii_hexdigit())
        .count();
    if digits_length == 0 || digit_bytes.get(digits_length) != Some(&b'}') {
        return Err("Invalid UTF-8 codepoint escape sequence");
    }
    let mut codepoint_value = 0u32;
    for &digit_byte in &digit_bytes[..digits_length] {
        codepoint_value = codepoint_value * 16 + char::from(digit_byte).to_digit(16).unwrap_or(0);
        if codepoint_value > 0x10_FFFF {
            return Err("Invalid UTF-8 codepoint escape sequence: Codepoint too large");
        }
    }
    let tail_byte = |shift_count: u32| 0x80 | ((codepoint_value >> shift_count) & 0x3F) as u8;
    match codepoint_value {
        0..0x80 => decoded_bytes.push(codepoint_value as u8),
        0x80..0x800 => {
            decoded_bytes.extend([0xC0 | (codepoint_value >> 6) as u8, tail_byte(0)]);
        }
        0x800..0x1_0000 => {
            decoded_bytes.extend([
                0xE0 | (codepoint_value >> 12) as u8,
                tail_byte(6),
                tail_byte(0),
            ]);
        }
        _ => decoded_bytes.extend([
            0xF0 | (codepoint_value >> 18) as u8,
            tail_byte(12),
            tail_byte(6),
            tail_byte(0),
        ]),
    }
    Ok(digits_length + 1)
}

/// The length of the digits in `radix_number` at the start of
/// `number_bytes`, with a `_` between two digits counted (`1_000`; not
/// `1__0` or `1_`).
fn measure_digits(number_bytes: &[u8], radix_number: u32) -> usize {
    let is_digit = |digit_byte: u8| char::from(digit_byte).is_digit(radix_number);
    let mut digits_length = 0;
    while let Some(&digit_byte) = number_bytes.get(digits_length) {
        let is_separator = digit_byte == b'_'
            && digits_length > 0
            && number_bytes
                .get(digits_length + 1)
                .is_some_and(|next_byte| is_digit(*next_byte));
        if !is_digit(digit_byte) && !is_separator {
            break;
        }
        digits_length += 1;
    }
    digits_length
}

/// A whole number written in `radix_number` (2, 8 or 16; `_` between
/// digits): a float past PHP_INT_MAX, worked out as PHP does (a digit
/// at a time, in floats).
fn find_radix_number(digit_bytes: &[u8], radix_number: u32) -> TokenKind<'static> {
    let digit_values = digit_bytes
        .iter()
        .filter_map(|digit_byte| char::from(*digit_byte).to_digit(radix_number));
    let mut integer_value: Option<i64> = Some(0);
    for digit_value in digit_values.clone() {
        integer_value = integer_value
            .and_then(|whole_value| whole_value.checked_mul(i64::from(radix_number)))
            .and_then(|whole_value| whole_value.checked_add(i64::from(digit_value)));
    }
    match integer_value {
        Some(integer_value) => TokenKind::IntegerLiteral(integer_value),
        // `zend_bin_strtod` and `zend_oct_strtod` add the digit's
        // character (`value * 8 + c - '0'`), which rounds once more than
        // `zend_hex_strtod`'s `value * 16 + c`.
        None => TokenKind::FloatLiteral(digit_values.fold(0.0, |float_value, digit_value| {
            if radix_number == 16 {
                float_value * 16.0 + f64::from(digit_value)
            } else {
                float_value * f64::from(radix_number) + f64::from(digit_value + u32::from(b'0'))
                    - f64::from(b'0')
            }
        })),
    }
}

#[cfg(test)]
mod source_lexer_tests {
    use super::{TemplateKey, TokenKind, read_source_tokens};
    use crate::source_words::mark;

    fn read_kind_items(source_text: &str) -> Vec<TokenKind<'_>> {
        read_source_tokens(source_text.as_bytes(), "t.php")
            .expect("valid")
            .token_items
            .iter()
            .map(|source_token| source_token.token_kind.clone())
            .collect()
    }

    /// Names, blanks and numbers are the same whether 16 bytes are left
    /// after them or the source ends, and however long they are.
    #[test]
    fn reads_any_length_the_same() {
        for byte_count in 1..40 {
            let long_name = "n".repeat(byte_count);
            let blank_text = " \n".repeat(byte_count);
            for end_text in ["", " // a comment of more than 16 bytes"] {
                let source_text =
                    format!("<?php {long_name}{blank_text}${long_name}{blank_text}7{end_text}");
                let source_tokens =
                    read_source_tokens(source_text.as_bytes(), "t.php").expect("valid");
                let token_items = &source_tokens.token_items;
                assert_eq!(
                    token_items[0].token_kind,
                    TokenKind::NameWord(long_name.as_str().into())
                );
                assert_eq!(
                    token_items[1].token_kind,
                    TokenKind::VariableName(long_name.as_str().into())
                );
                assert_eq!(token_items[2].token_kind, TokenKind::IntegerLiteral(7));
                assert_eq!(token_items[1].line_number, 1 + byte_count as u32);
                assert_eq!(token_items[2].line_number, 1 + 2 * byte_count as u32);
            }
        }
    }

    fn read_error_text(source_text: &str) -> String {
        read_source_tokens(source_text.as_bytes(), "t.php")
            .expect_err(source_text)
            .to_string()
    }

    /// Comments are skipped; `?>` still ends a one-line comment and the
    /// tag, as in PHP.
    #[test]
    fn skips_comments_like_php() {
        assert_eq!(
            read_kind_items("<?php 1 // a ?>x\n<?php # b\n2 /* c\n * d */ 3 /**/"),
            vec![
                TokenKind::IntegerLiteral(1),
                TokenKind::CloseTag,
                TokenKind::InlineText(b"x\n".to_vec()),
                TokenKind::IntegerLiteral(2),
                TokenKind::IntegerLiteral(3),
                TokenKind::FileEnd,
            ]
        );
        let line_items: Vec<u32> = read_source_tokens(b"<?php /* a\nb */ 1 // c\n2", "t.php")
            .expect("valid")
            .token_items
            .iter()
            .map(|source_token| source_token.line_number)
            .collect();
        assert_eq!(line_items, vec![2, 3, 3]);
    }

    #[test]
    fn reads_tags_like_php() {
        assert_eq!(
            read_kind_items("A<?php echo 1 ?>\nB<?PHP\r\n$x?>\r\nC"),
            vec![
                TokenKind::InlineText(b"A".to_vec()),
                TokenKind::NameWord("echo".into()),
                TokenKind::IntegerLiteral(1),
                TokenKind::CloseTag,
                TokenKind::InlineText(b"B".to_vec()),
                TokenKind::VariableName("x".into()),
                TokenKind::CloseTag,
                TokenKind::InlineText(b"C".to_vec()),
                TokenKind::FileEnd,
            ]
        );
        assert_eq!(read_kind_items("<?php"), vec![TokenKind::FileEnd]);
    }

    #[test]
    fn reads_operators_longest_first() {
        assert_eq!(
            read_kind_items("<?php $i++<+=-$j---**/%"),
            vec![
                TokenKind::VariableName("i".into()),
                TokenKind::PunctuationMark(mark!("++")),
                TokenKind::PunctuationMark(mark!("<")),
                TokenKind::PunctuationMark(mark!("+=")),
                TokenKind::PunctuationMark(mark!("-")),
                TokenKind::VariableName("j".into()),
                TokenKind::PunctuationMark(mark!("--")),
                TokenKind::PunctuationMark(mark!("-")),
                TokenKind::PunctuationMark(mark!("**")),
                TokenKind::PunctuationMark(mark!("/")),
                TokenKind::PunctuationMark(mark!("%")),
                TokenKind::FileEnd,
            ]
        );
        assert_eq!(
            read_kind_items("<?php <<<<<=<<>>=>>~&&&|^ |>"),
            vec![
                TokenKind::PunctuationMark(mark!("<<")),
                TokenKind::PunctuationMark(mark!("<<")),
                TokenKind::PunctuationMark(mark!("<=")),
                TokenKind::PunctuationMark(mark!("<<")),
                TokenKind::PunctuationMark(mark!(">>=")),
                TokenKind::PunctuationMark(mark!(">>")),
                TokenKind::PunctuationMark(mark!("~")),
                TokenKind::PunctuationMark(mark!("&&")),
                TokenKind::PunctuationMark(mark!("&")),
                TokenKind::PunctuationMark(mark!("|")),
                TokenKind::PunctuationMark(mark!("^")),
                TokenKind::PunctuationMark(mark!("|>")),
                TokenKind::FileEnd,
            ]
        );
    }

    /// Numbers in hex, binary, octal and with `_` (epic 17, story 2): each value is what
    /// `php -n` 8.5.13 gives for it; what follows a number and isn't part
    /// of it is the next token, as in PHP.
    #[test]
    fn reads_other_number_forms() {
        for (source_text, integer_value) in [
            ("0x1A", 26),
            ("0X1a", 26),
            ("0b101", 5),
            ("0B11", 3),
            ("017", 15),
            ("0o17", 15),
            ("0O17", 15),
            ("0_7", 7),
            ("1_000_000", 1_000_000),
            ("0x7FFF_FFFF", 0x7FFF_FFFF),
            ("0x000000000000000000FF", 255),
            ("0777777777777777777777", i64::MAX),
            ("0x7FFFFFFFFFFFFFFF", i64::MAX),
            ("00", 0),
        ] {
            assert_eq!(
                read_kind_items(&format!("<?php {source_text}")),
                vec![TokenKind::IntegerLiteral(integer_value), TokenKind::FileEnd],
                "{source_text}"
            );
        }
        for (source_text, float_bits) in [
            ("1e3", 1000.0_f64.to_bits()),
            (".5e-3", 0.0005_f64.to_bits()),
            ("1.e3", 1000.0_f64.to_bits()),
            ("1_0.5_0", 10.5_f64.to_bits()),
            ("1e1_0", 1e10_f64.to_bits()),
            ("09.5", 9.5_f64.to_bits()),
            ("07e1", 70.0_f64.to_bits()),
            ("9223372036854775808", (2.0_f64).powi(63).to_bits()),
            // Past PHP_INT_MAX, a digit at a time in floats, as PHP: not
            // the nearest float (1.8446744073709552E+19).
            (
                "0b1111111111111111111111111111111111111111111111111111111111111111",
                0x43EF_FFFF_FFFF_FFFF,
            ),
            ("0xFFFFFFFFFFFFFFFFF", 2.9514790517935283e20_f64.to_bits()),
            ("0x8000000000000000", 9.223372036854776e18_f64.to_bits()),
        ] {
            let source_text = format!("<?php {source_text}");
            let token_items = read_kind_items(&source_text);
            let TokenKind::FloatLiteral(float_value) = token_items[0] else {
                panic!("{source_text}: {token_items:?}");
            };
            assert_eq!(float_value.to_bits(), float_bits, "{source_text}");
        }
        for (source_text, next_kind) in [
            ("1abc", TokenKind::NameWord("abc".into())),
            ("0x", TokenKind::NameWord("x".into())),
            ("0o", TokenKind::NameWord("o".into())),
            ("1_", TokenKind::NameWord("_".into())),
            ("1__0", TokenKind::NameWord("__0".into())),
            ("1e", TokenKind::NameWord("e".into())),
        ] {
            assert_eq!(
                read_kind_items(&format!("<?php {source_text}"))[1],
                next_kind
            );
        }
        for refused_number in ["08", "0_9", "0779"] {
            assert_eq!(
                read_error_text(&format!("<?php {refused_number}")),
                "nphp: syntax error: Invalid numeric literal in t.php on line 1"
            );
        }
    }

    /// Each string's bytes are what `php -n` 8.5.13 prints for it.
    #[test]
    fn reads_strings_like_php() {
        for (source_text, php_bytes) in [
            (r"'it\'s \\ \n \q \x41'", &b"it's \\ \\n \\q \\x41"[..]),
            (r#""a\tb\n\r\\\$\"""#, b"a\tb\n\r\\$\""),
            (r#""\q\xg\u$ {}$1 \'""#, b"\\q\\xg\\u$ {}$1 \\'"),
            ("'two\nlines'", b"two\nlines"),
        ] {
            assert_eq!(
                read_kind_items(&format!("<?php {source_text}")),
                vec![
                    TokenKind::QuotedString(php_bytes.to_vec().into()),
                    TokenKind::FileEnd
                ],
                "{source_text}"
            );
        }
        for (source_text, php_bytes) in [
            (r#""\101\60\0|\1234""#, &b"A0\0|S4"[..]),
            (r#""\x41\x4g\xg\X41""#, b"A\x04g\\xgA"),
            (r#""\e\v\f|\8|\u""#, b"\x1B\x0B\x0C|\\8|\\u"),
            (
                r#""\u{41}\u{1F600}\u{000e9}""#,
                "A\u{1F600}\u{e9}".as_bytes(),
            ),
            (r#""\u{D800}""#, b"\xED\xA0\x80"),
            (r#""$ $1 {} \$a {\$a}""#, b"$ $1 {} $a {$a}"),
            ("<<<A\nA", b""),
            ("<<<A\n  a\\n b \\\"\n\n   c\n  A", b"a\n b \\\"\n\n c"),
            ("<<< \"A\"\r\n a\r\n b\r\n A", b"a\r\nb"),
            ("<<<'A'\n\t$a {$b} \\n\n\tA", b"$a {$b} \\n"),
            ("<<<A\nAb\nA1\nA", b"Ab\nA1"),
        ] {
            assert_eq!(
                read_kind_items(&format!("<?php {source_text}")),
                vec![
                    TokenKind::QuotedString(php_bytes.to_vec().into()),
                    TokenKind::FileEnd
                ],
                "{source_text}"
            );
        }
    }

    /// The parts of strings with variables in them, strings inside
    /// strings included.
    #[test]
    fn reads_template_parts() {
        assert_eq!(
            read_kind_items(r#"<?php "a$b[-1]{$c["{$d}"]}${e}${f[1]}" ."#),
            vec![
                TokenKind::TemplateStart,
                TokenKind::TemplateText(b"a".to_vec()),
                TokenKind::VariableName("b".into()),
                TokenKind::TemplateOffset(TemplateKey::WholeNumber(-1)),
                TokenKind::TemplateCurly,
                TokenKind::VariableName("c".into()),
                TokenKind::PunctuationMark(mark!("[")),
                TokenKind::TemplateStart,
                TokenKind::TemplateCurly,
                TokenKind::VariableName("d".into()),
                TokenKind::PunctuationMark(mark!("}")),
                TokenKind::TemplateEnd,
                TokenKind::PunctuationMark(mark!("]")),
                TokenKind::PunctuationMark(mark!("}")),
                TokenKind::TemplateDollar(Some("e".into())),
                TokenKind::PunctuationMark(mark!("}")),
                TokenKind::TemplateDollar(Some("f".into())),
                TokenKind::PunctuationMark(mark!("[")),
                TokenKind::IntegerLiteral(1),
                TokenKind::PunctuationMark(mark!("]")),
                TokenKind::PunctuationMark(mark!("}")),
                TokenKind::TemplateEnd,
                TokenKind::PunctuationMark(mark!(".")),
                TokenKind::FileEnd,
            ]
        );
        for (key_text, template_key) in [
            ("0", TemplateKey::WholeNumber(0)),
            ("-0", TemplateKey::KeyText(b"-0".to_vec())),
            ("01", TemplateKey::KeyText(b"01".to_vec())),
            ("0x1F", TemplateKey::KeyText(b"0x1F".to_vec())),
            (
                "9223372036854775808",
                TemplateKey::KeyText(b"9223372036854775808".to_vec()),
            ),
            ("x1", TemplateKey::KeyText(b"x1".to_vec())),
            ("$i", TemplateKey::KeyVariable("i".into())),
        ] {
            assert_eq!(
                read_kind_items(&format!("<?php \"$a[{key_text}]\""))[2],
                TokenKind::TemplateOffset(template_key),
                "{key_text}"
            );
        }
    }

    /// Warnings and errors name the line PHP names.
    #[test]
    fn reports_written_strings_like_php() {
        let source_tokens =
            read_source_tokens(b"<?php\n\"a\n\\555\" . \"\\400\"", "t.php").expect("valid");
        let notice_items: Vec<(&str, u32)> = source_tokens
            .notice_items
            .iter()
            .map(|source_notice| {
                (
                    source_notice.error_message.as_str(),
                    source_notice.line_number,
                )
            })
            .collect();
        assert_eq!(
            notice_items,
            vec![
                (
                    "Octal escape sequence overflow \\555 is greater than \\377",
                    3
                ),
                (
                    "Octal escape sequence overflow \\400 is greater than \\377",
                    3
                ),
            ]
        );
        for (source_text, error_text) in [
            (
                "\"a\n\\u{zz}\"",
                "Invalid UTF-8 codepoint escape sequence in t.php on line 3",
            ),
            (
                "\"\\u{110000}\"",
                "Invalid UTF-8 codepoint escape sequence: Codepoint too large in t.php on line 2",
            ),
            (
                "<<<A\n  a\n b\n  A",
                "Invalid body indentation level (expecting an indentation level of at least 2) in t.php on line 4",
            ),
            (
                "<<<A\n  a\n$b\n  A",
                "Invalid body indentation level (expecting an indentation level of at least 2) in t.php on line 4",
            ),
            (
                "<<<A\n$b\n A",
                "Invalid body indentation level (expecting an indentation level of at least 1) in t.php on line 3",
            ),
            (
                "<<<A\n  a\n\tb\n  A",
                "Invalid indentation - tabs and spaces cannot be mixed in t.php on line 4",
            ),
            (
                "<<<A\n\t a\n\t b\n\t A",
                "Invalid indentation - tabs and spaces cannot be mixed in t.php on line 3",
            ),
            (
                "<<<A\n\t a\n\t $b c\n\t d\n\t A",
                "Invalid indentation - tabs and spaces cannot be mixed in t.php on line 3",
            ),
            (
                "<<<'A'\n\t A",
                "Invalid indentation - tabs and spaces cannot be mixed in t.php on line 3",
            ),
            (
                "<<<A\n a",
                "a heredoc that is never closed in t.php on line 3",
            ),
            (
                "<<<'A'\n a",
                "a heredoc that is never closed in t.php on line 3",
            ),
            (
                "1;\n\"a $b\n",
                "a string in quotes that is never closed in t.php on line 3",
            ),
        ] {
            assert_eq!(
                read_error_text(&format!("<?php\n{source_text}")),
                format!("nphp: syntax error: {error_text}"),
                "{source_text}"
            );
        }
        // 100,000 strings, each in the code of the one around it.
        let deep_source = format!("<?php {}", "\"{$a[".repeat(100_000));
        assert!(read_source_tokens(deep_source.as_bytes(), "t.php").is_err());
    }

    #[test]
    fn reads_numbers_like_php() {
        assert_eq!(
            read_kind_items(
                "<?php 12 1.5 .5 1. 1e3 1E-3 2.5e+2 0 0.5 9223372036854775807 9223372036854775808 1e999"
            ),
            vec![
                TokenKind::IntegerLiteral(12),
                TokenKind::FloatLiteral(1.5),
                TokenKind::FloatLiteral(0.5),
                TokenKind::FloatLiteral(1.0),
                TokenKind::FloatLiteral(1000.0),
                TokenKind::FloatLiteral(0.001),
                TokenKind::FloatLiteral(250.0),
                TokenKind::IntegerLiteral(0),
                TokenKind::FloatLiteral(0.5),
                TokenKind::IntegerLiteral(i64::MAX),
                TokenKind::FloatLiteral(9_223_372_036_854_775_808.0),
                TokenKind::FloatLiteral(f64::INFINITY),
                TokenKind::FileEnd,
            ]
        );
        // `1.` then `.5`: two numbers, as PHP reads them.
        assert_eq!(
            read_kind_items("<?php 1..5"),
            vec![
                TokenKind::FloatLiteral(1.0),
                TokenKind::FloatLiteral(0.5),
                TokenKind::FileEnd
            ]
        );
        // A float with 100,000 digits.
        let long_source = format!("<?php 1.{}", "3".repeat(100_000));
        assert_eq!(
            read_kind_items(&long_source),
            vec![TokenKind::FloatLiteral(4.0 / 3.0), TokenKind::FileEnd]
        );
    }

    #[test]
    fn names_what_it_refuses() {
        assert_eq!(
            read_error_text("a\n<?xml"),
            "nphp: not supported: the short open tag \"<?\" in t.php on line 2"
        );
        assert_eq!(
            read_error_text("<?php\n/* x\n"),
            "nphp: syntax error: a comment that is never closed (\"/*\" with no \"*/\") in t.php on line 2"
        );
        assert_eq!(
            read_error_text("<?php\n#[Attribute]"),
            "nphp: not supported: attributes (\"#[\") in t.php on line 2"
        );
        assert_eq!(
            read_error_text("<?php 'abc"),
            "nphp: syntax error: a string in quotes that is never closed in t.php on line 1"
        );
        assert_eq!(
            read_error_text("<?php $ a"),
            "nphp: not supported: a \"$\" that doesn't start a variable's name in t.php on line 1"
        );
        assert_eq!(
            read_error_text("<?php \u{1}"),
            "nphp: syntax error: unexpected byte 0x01 in t.php on line 1"
        );
    }

    /// Random bytes never panic.
    #[test]
    fn never_panics_on_random_input() {
        let mut random_state: u64 = 0x2545_F491_4F6C_DD1D;
        let mut advance_random = move || {
            random_state ^= random_state << 13;
            random_state ^= random_state >> 7;
            random_state ^= random_state << 17;
            random_state
        };
        const INTERESTING_BYTES: &[u8] = b"<?php ?>$a1+<=;(){}'\"\\/#\n\r\t09_.e\xff\x00";
        for _ in 0..20_000 {
            let source_length = (advance_random() % 40) as usize;
            let source_bytes: Vec<u8> = (0..source_length)
                .map(|_| INTERESTING_BYTES[(advance_random() as usize) % INTERESTING_BYTES.len()])
                .collect();
            let _ = read_source_tokens(&source_bytes, "t.php");
        }
    }
}
