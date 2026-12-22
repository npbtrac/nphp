//! The tokens of code that arrives while the script runs, for
//! [`crate::direct_reader`]: small ones of one size, with each variable's
//! slot and each bracket's other end in them, so that the reader needs no
//! second look at the source. It knows only what most code is made of:
//! anything else (a heredoc, an object, a mistake) gives `None`, and
//! [`crate::source_lexer`] reads the code from its start, which also says
//! what is wrong with it.

use crate::scope_names::ScopeNames;
use crate::source_lexer::{
    CAST_NAME_ITEMS, NAME_BYTE_ITEMS, measure_blank_bytes, measure_name_bytes,
};
use crate::source_words::{MarkKind, WordKind, load_first_bytes, mark, word};
use alloc::vec::Vec;
use core::mem::MaybeUninit;

/// What a token is; what its number says depends on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectKind {
    /// A mark. An opening bracket's number is [`create_bracket_number`]'s.
    PunctuationMark,
    /// A name: where it is in the source ([`DirectToken::find_range`]).
    NameWord,
    /// A variable: its slot.
    VariableSlot,
    /// A whole number: its bits.
    IntegerLiteral,
    /// A float: its bits.
    FloatLiteral,
    /// A string, or a part of one, that is its bytes in the source: where.
    SourceText,
    /// The same, with its escapes read: its index in
    /// [`DirectTokens::owned_text_items`].
    OwnedText,
    /// Text outside the tags: where.
    InlineText,
    TemplateStart,
    TemplateEnd,
    /// `(int)` and the other casts: its name is the word's number.
    CastMark,
    FileEnd,
}

#[derive(Debug, Clone, Copy)]
pub struct DirectToken {
    pub token_kind: DirectKind,
    /// The mark it is; [`MarkKind::NoMark`] for another token.
    mark_kind: MarkKind,
    /// The word it is, when PHP gives it a meaning.
    pub word_kind: WordKind,
    pub line_number: u32,
    pub token_number: u64,
}

const _: () = assert!(size_of::<DirectToken>() == 16);

impl DirectToken {
    #[inline(always)]
    pub fn is_mark(&self, mark_kind: MarkKind) -> bool {
        self.mark_kind == mark_kind
    }

    /// The mark it is, if it is one.
    #[inline(always)]
    pub fn find_mark(&self) -> Option<MarkKind> {
        (self.mark_kind != MarkKind::NoMark).then_some(self.mark_kind)
    }

    /// Whether it only comes after a whole value.
    #[inline(always)]
    pub fn ends_value(&self) -> bool {
        matches!(
            self.mark_kind,
            mark!(";") | mark!(")") | mark!(",") | mark!("]") | mark!("}")
        )
    }

    /// Where its text is in the source.
    #[inline]
    pub fn find_range(&self) -> core::ops::Range<usize> {
        let text_start = (self.token_number & 0xFFFF_FFFF) as usize;
        text_start..text_start + (self.token_number >> 32) as usize
    }

    /// For an opening bracket: the index of the token that closes it.
    #[inline]
    pub fn find_close_index(&self) -> usize {
        (self.token_number & 0xFFFF_FFFF) as usize
    }

    /// For an opening bracket: how many `,` are in it, but not in a
    /// bracket inside it.
    #[inline]
    pub fn count_commas(&self) -> u32 {
        (self.token_number >> 32) as u32
    }
}

/// The tokens of a file or of code from `eval`.
pub struct DirectTokens {
    pub token_items: Vec<DirectToken>,
    pub owned_text_items: Vec<Vec<u8>>,
    /// Whether the code has `include`, whose file can reach and unset any
    /// variable.
    pub has_include: bool,
    /// Whether it finds a variable by its name.
    pub finds_by_name: bool,
    /// The tokens that are `unset`, by index.
    pub unset_token_items: Vec<u32>,
}

/// What the lexer is in: a string, or brackets to close.
#[derive(Clone, Copy)]
struct OpenBracket {
    token_index: u32,
    comma_count: u32,
    close_mark: MarkKind,
    /// `{$...}` in a string: what follows it is the string.
    is_template: bool,
}

/// How many names are found without a look in the scope's names.
const CACHED_NAME_COUNT: usize = 64;

struct DirectLexer<'code> {
    source_bytes: &'code [u8],
    byte_offset: usize,
    line_number: u32,
    direct_tokens: DirectTokens,
    open_items: Vec<OpenBracket>,
    variable_names: &'code mut ScopeNames,
    /// Which shared variables the code names, by slot.
    named_shared_items: &'code mut [bool],
    /// Variables found lately: a name ([`find_short_number`]) and its slot.
    /// Only the entries whose bit `filled_name_mask` has are written: so
    /// a short piece of code doesn't pay for clearing all of them.
    cached_name_items: [MaybeUninit<(u128, u32)>; CACHED_NAME_COUNT],
    /// Which entries of `cached_name_items` are written.
    filled_name_mask: u64,
}

/// The tokens of `source_bytes`, whose variables get their slots in
/// `variable_names`; `None` when the code has anything this lexer doesn't
/// know (`variable_names` may have more names then). Code from `eval`
/// starts inside the tags (`starts_in_code`).
pub fn read_direct_tokens(
    source_bytes: &[u8],
    starts_in_code: bool,
    variable_names: &mut ScopeNames,
    named_shared_items: &mut [bool],
) -> Option<DirectTokens> {
    if u32::try_from(source_bytes.len()).is_err() {
        return None;
    }
    let mut direct_lexer = DirectLexer {
        source_bytes,
        byte_offset: 0,
        line_number: 1,
        direct_tokens: DirectTokens {
            token_items: Vec::with_capacity(source_bytes.len() / 3 + 8),
            owned_text_items: Vec::new(),
            has_include: false,
            finds_by_name: false,
            unset_token_items: Vec::new(),
        },
        open_items: Vec::new(),
        variable_names,
        named_shared_items,
        cached_name_items: [const { MaybeUninit::uninit() }; CACHED_NAME_COUNT],
        filled_name_mask: 0,
    };
    if !starts_in_code {
        direct_lexer.read_inline_text()?;
    }
    direct_lexer.read_code_tokens()?;
    Some(direct_lexer.direct_tokens)
}

/// A name of up to 16 bytes, the first of `source_bytes`, as a number no
/// other has; 0 for a longer one.
#[inline(always)]
fn find_short_number(source_bytes: &[u8], name_length: usize) -> u128 {
    if !(1..=16).contains(&name_length) {
        return 0;
    }
    u128::from_le_bytes(load_first_bytes(source_bytes)) & (u128::MAX >> (128 - 8 * name_length))
}

/// Where a name is in [`DirectLexer::cached_name_items`], if it is there.
#[inline(always)]
fn find_cache_index(name_number: u128) -> usize {
    let half_number = name_number as u64 ^ (name_number >> 64) as u64;
    (half_number.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 58) as usize
}

const _: () = assert!(CACHED_NAME_COUNT == 1 << (64 - 58));

/// What a byte starts.
#[derive(Clone, Copy)]
enum ByteClass {
    BlankByte,
    NameByte,
    DollarSign,
    DigitByte,
    SingleQuote,
    DoubleQuote,
    /// A mark that is this byte alone, and is no bracket or `,`.
    SingleMark(MarkKind),
    CommaMark,
    OpenBracket(MarkKind, MarkKind),
    CloseBracket(MarkKind),
    /// A mark of one to three bytes.
    OperatorByte,
    OtherByte,
}

static BYTE_CLASS_ITEMS: [ByteClass; 256] = find_byte_classes();

const fn find_byte_classes() -> [ByteClass; 256] {
    let mut class_items = [ByteClass::OtherByte; 256];
    let mut first_byte = 0;
    while first_byte < 128 {
        class_items[first_byte] = match first_byte as u8 {
            b' ' | b'\t' | b'\n' | b'\r' => ByteClass::BlankByte,
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => ByteClass::NameByte,
            b'$' => ByteClass::DollarSign,
            b'0'..=b'9' => ByteClass::DigitByte,
            b'\'' => ByteClass::SingleQuote,
            b'"' => ByteClass::DoubleQuote,
            b';' => ByteClass::SingleMark(mark!(";")),
            b'@' => ByteClass::SingleMark(mark!("@")),
            b'~' => ByteClass::SingleMark(mark!("~")),
            b',' => ByteClass::CommaMark,
            b'(' => ByteClass::OpenBracket(mark!("("), mark!(")")),
            b'[' => ByteClass::OpenBracket(mark!("["), mark!("]")),
            b'{' => ByteClass::OpenBracket(mark!("{"), mark!("}")),
            b')' => ByteClass::CloseBracket(mark!(")")),
            b']' => ByteClass::CloseBracket(mark!("]")),
            b'}' => ByteClass::CloseBracket(mark!("}")),
            b'!' | b'%' | b'&' | b'*' | b'+' | b'-' | b'.' | b'/' | b':' | b'<' | b'=' | b'>'
            | b'?' | b'^' | b'|' => ByteClass::OperatorByte,
            _ => ByteClass::OtherByte,
        };
        first_byte += 1;
    }
    class_items
}

/// The mark of one to three bytes that `mark_bytes` starts with, and how
/// many they are; `None` for one this lexer leaves to the other.
#[inline]
fn find_operator_mark(mark_bytes: &[u8]) -> Option<(MarkKind, usize)> {
    let second_byte = mark_bytes.get(1).copied().unwrap_or(0);
    let third_byte = mark_bytes.get(2).copied().unwrap_or(0);
    Some(match (mark_bytes[0], second_byte, third_byte) {
        (b'=', b'=', b'=') => (mark!("==="), 3),
        (b'=', b'=', _) => (mark!("=="), 2),
        (b'=', b'>', _) => (mark!("=>"), 2),
        (b'=', ..) => (mark!("="), 1),
        (b'!', b'=', b'=') => (mark!("!=="), 3),
        (b'!', b'=', _) => (mark!("!="), 2),
        (b'!', ..) => (mark!("!"), 1),
        (b'+', b'+', _) => (mark!("++"), 2),
        (b'+', b'=', _) => (mark!("+="), 2),
        (b'+', ..) => (mark!("+"), 1),
        (b'-', b'-', _) => (mark!("--"), 2),
        (b'-', b'=', _) => (mark!("-="), 2),
        (b'-', b'>', _) => return None,
        (b'-', ..) => (mark!("-"), 1),
        (b'*', b'*', b'=') => (mark!("**="), 3),
        (b'*', b'*', _) => (mark!("**"), 2),
        (b'*', b'=', _) => (mark!("*="), 2),
        (b'*', ..) => (mark!("*"), 1),
        (b'/', b'=', _) => (mark!("/="), 2),
        (b'/', ..) => (mark!("/"), 1),
        (b'%', b'=', _) => (mark!("%="), 2),
        (b'%', ..) => (mark!("%"), 1),
        (b'.', b'=', _) => (mark!(".="), 2),
        // `...`, or a float that starts with its point.
        (b'.', b'.' | b'0'..=b'9', _) => return None,
        (b'.', ..) => (mark!("."), 1),
        (b'<', b'<', b'<') => return None,
        (b'<', b'<', b'=') => (mark!("<<="), 3),
        (b'<', b'<', _) => (mark!("<<"), 2),
        (b'<', b'=', b'>') => (mark!("<=>"), 3),
        (b'<', b'=', _) => (mark!("<="), 2),
        (b'<', b'>', _) => (mark!("<>"), 2),
        (b'<', ..) => (mark!("<"), 1),
        (b'>', b'>', b'=') => (mark!(">>="), 3),
        (b'>', b'>', _) => (mark!(">>"), 2),
        (b'>', b'=', _) => (mark!(">="), 2),
        (b'>', ..) => (mark!(">"), 1),
        (b'&', b'&', _) => (mark!("&&"), 2),
        (b'&', b'=', _) => (mark!("&="), 2),
        (b'&', ..) => (mark!("&"), 1),
        (b'|', b'|', _) => (mark!("||"), 2),
        (b'|', b'=', _) => (mark!("|="), 2),
        (b'|', b'>', _) => return None,
        (b'|', ..) => (mark!("|"), 1),
        (b'^', b'=', _) => (mark!("^="), 2),
        (b'^', ..) => (mark!("^"), 1),
        (b':', b':', _) => return None,
        (b':', ..) => (mark!(":"), 1),
        (b'?', b'?', b'=') => (mark!("??="), 3),
        (b'?', b'?', _) => (mark!("??"), 2),
        (b'?', b'-', b'>') => return None,
        (b'?', ..) => (mark!("?"), 1),
        _ => return None,
    })
}

impl DirectLexer<'_> {
    #[inline(always)]
    fn push_token(
        &mut self,
        token_kind: DirectKind,
        (mark_kind, word_kind): (MarkKind, WordKind),
        token_number: u64,
    ) {
        self.direct_tokens.token_items.push(DirectToken {
            token_kind,
            mark_kind,
            word_kind,
            line_number: self.line_number,
            token_number,
        });
    }

    #[inline(always)]
    fn push_mark(&mut self, mark_kind: MarkKind) {
        self.push_token(
            DirectKind::PunctuationMark,
            (mark_kind, WordKind::OTHER_NAME),
            0,
        );
    }

    #[inline(always)]
    fn push_value(&mut self, token_kind: DirectKind, token_number: u64) {
        self.push_token(
            token_kind,
            (MarkKind::NoMark, WordKind::OTHER_NAME),
            token_number,
        );
    }

    fn open_bracket(&mut self, open_mark: MarkKind, close_mark: MarkKind, is_template: bool) {
        self.open_items.push(OpenBracket {
            token_index: self.direct_tokens.token_items.len() as u32,
            comma_count: 0,
            close_mark,
            is_template,
        });
        self.push_mark(open_mark);
    }

    /// Closes the innermost bracket: gives whether a string goes on.
    fn close_bracket(&mut self, close_mark: MarkKind) -> Option<bool> {
        let open_bracket = self.open_items.pop()?;
        if open_bracket.close_mark != close_mark {
            return None;
        }
        let close_index = self.direct_tokens.token_items.len() as u64;
        self.direct_tokens.token_items[open_bracket.token_index as usize].token_number =
            close_index | u64::from(open_bracket.comma_count) << 32;
        self.push_mark(close_mark);
        Some(open_bracket.is_template)
    }

    /// All the code's tokens, then [`DirectKind::FileEnd`].
    fn read_code_tokens(&mut self) -> Option<()> {
        let source_bytes = self.source_bytes;
        loop {
            // Most blanks are one space between two words: passed with no
            // step the processor would have to guess.
            let is_space = source_bytes.get(self.byte_offset) == Some(&b' ');
            self.byte_offset += usize::from(is_space);
            let Some(&first_byte) = source_bytes.get(self.byte_offset) else {
                break;
            };
            match BYTE_CLASS_ITEMS[first_byte as usize] {
                ByteClass::BlankByte => {
                    let (blank_count, newline_count) =
                        measure_blank_bytes(&source_bytes[self.byte_offset..]);
                    self.line_number = self.line_number.saturating_add(newline_count);
                    self.byte_offset += blank_count;
                }
                ByteClass::NameByte => self.read_name_word()?,
                ByteClass::DollarSign => self.read_variable_name()?,
                ByteClass::DigitByte => self.read_whole_number()?,
                ByteClass::SingleQuote => self.read_single_quoted()?,
                ByteClass::DoubleQuote => {
                    self.byte_offset += 1;
                    self.read_double_quoted()?;
                }
                ByteClass::SingleMark(mark_kind) => {
                    self.byte_offset += 1;
                    self.push_mark(mark_kind);
                }
                ByteClass::CommaMark => {
                    self.byte_offset += 1;
                    if let Some(open_bracket) = self.open_items.last_mut() {
                        open_bracket.comma_count += 1;
                    }
                    self.push_mark(mark!(","));
                }
                ByteClass::OpenBracket(open_mark, close_mark) => {
                    if first_byte == b'(' && self.read_cast_mark()? {
                        continue;
                    }
                    self.byte_offset += 1;
                    self.open_bracket(open_mark, close_mark, false);
                }
                ByteClass::CloseBracket(close_mark) => {
                    self.byte_offset += 1;
                    if self.close_bracket(close_mark)? {
                        self.read_template_parts()?;
                    }
                }
                ByteClass::OperatorByte => {
                    if first_byte == b'/'
                        && let Some(b'/' | b'*') = source_bytes.get(self.byte_offset + 1)
                    {
                        self.skip_comment()?;
                        continue;
                    }
                    if first_byte == b'?' && source_bytes.get(self.byte_offset + 1) == Some(&b'>') {
                        self.read_close_tag()?;
                        continue;
                    }
                    let (mark_kind, byte_count) =
                        find_operator_mark(&source_bytes[self.byte_offset..])?;
                    self.byte_offset += byte_count;
                    self.push_mark(mark_kind);
                }
                ByteClass::OtherByte => {
                    if first_byte != b'#' || source_bytes.get(self.byte_offset + 1) == Some(&b'[') {
                        return None;
                    }
                    self.skip_comment()?;
                }
            }
        }
        if !self.open_items.is_empty() {
            return None;
        }
        self.push_value(DirectKind::FileEnd, 0);
        Some(())
    }

    /// `?>`, which is a `;`, with the end of its line and the text after
    /// it. Inside `(` or `[` it is left to the other lexer.
    fn read_close_tag(&mut self) -> Option<()> {
        if self
            .open_items
            .last()
            .is_some_and(|open_bracket| open_bracket.close_mark != mark!("}"))
        {
            return None;
        }
        self.push_mark(mark!(";"));
        self.byte_offset += 2;
        match &self.source_bytes[self.byte_offset..] {
            [b'\n', ..] => self.byte_offset += 1,
            [b'\r', b'\n', ..] => self.byte_offset += 2,
            _ => return self.read_inline_text(),
        }
        self.line_number = self.line_number.saturating_add(1);
        self.read_inline_text()
    }

    /// Text outside the tags up to the next one, and that tag.
    fn read_inline_text(&mut self) -> Option<()> {
        let text_start = self.byte_offset;
        let remaining_bytes = &self.source_bytes[text_start..];
        let tag_distance = remaining_bytes
            .windows(2)
            .position(|byte_pair| byte_pair == b"<?");
        let text_length = tag_distance.unwrap_or(remaining_bytes.len());
        if text_length > 0 {
            self.push_value(
                DirectKind::InlineText,
                text_start as u64 | (text_length as u64) << 32,
            );
            self.count_text_lines(text_start, text_start + text_length);
            self.byte_offset += text_length;
        }
        if tag_distance.is_none() {
            return Some(());
        }
        let tag_length = match &remaining_bytes[text_length + 2..] {
            [b'=', ..] => {
                self.push_token(DirectKind::NameWord, (MarkKind::NoMark, word!("echo")), 0);
                3
            }
            [b'p', b'h', b'p', b'\r', b'\n', ..] => 7,
            [b'p', b'h', b'p', b' ' | b'\t' | b'\n' | b'\r', ..] => 6,
            _ => return None,
        };
        self.byte_offset += tag_length;
        let ends_line = self.source_bytes[self.byte_offset - 1] == b'\n';
        self.line_number = self.line_number.saturating_add(u32::from(ends_line));
        Some(())
    }

    /// `// ...`, `# ...` or `/* ... */`. A `?>` ends the first two.
    fn skip_comment(&mut self) -> Option<()> {
        let comment_bytes = &self.source_bytes[self.byte_offset..];
        if comment_bytes.starts_with(b"/*") {
            let end_offset = comment_bytes[2..]
                .windows(2)
                .position(|end_bytes| end_bytes == b"*/")?;
            let newline_count = comment_bytes[..end_offset + 2]
                .iter()
                .filter(|&&comment_byte| comment_byte == b'\n')
                .count();
            self.line_number = self.line_number.saturating_add(newline_count as u32);
            self.byte_offset += end_offset + 4;
            return Some(());
        }
        for (byte_distance, &comment_byte) in comment_bytes.iter().enumerate() {
            match comment_byte {
                // The end of the line is read as any other blank.
                b'\n' => {
                    self.byte_offset += byte_distance;
                    return Some(());
                }
                // Read as any other tag.
                b'?' if comment_bytes.get(byte_distance + 1) == Some(&b'>') => {
                    self.byte_offset += byte_distance;
                    return Some(());
                }
                _ => {}
            }
        }
        self.byte_offset = self.source_bytes.len();
        Some(())
    }

    fn read_name_word(&mut self) -> Option<()> {
        let name_start = self.byte_offset;
        let name_bytes = &self.source_bytes[name_start..];
        let (name_length, is_ascii) = measure_name_bytes(name_bytes);
        // `b'...'` is a string.
        if !is_ascii || name_length == 1 && matches!(name_bytes.get(1), Some(b'\'' | b'"' | b'<')) {
            return None;
        }
        let word_kind = WordKind::find_kind_at(name_bytes, name_length);
        if word_kind != WordKind::OTHER_NAME {
            if word_kind == word!("include")
                || word_kind == word!("include_once")
                || word_kind == word!("require")
                || word_kind == word!("require_once")
            {
                self.direct_tokens.has_include = true;
            } else if word_kind == word!("unset") {
                let token_index = self.direct_tokens.token_items.len() as u32;
                self.direct_tokens.unset_token_items.push(token_index);
            } else if word_kind == word!("function") || word_kind == word!("eval") {
                // The other reader's: no need to read on.
                return None;
            }
        }
        self.byte_offset += name_length;
        self.push_token(
            DirectKind::NameWord,
            (MarkKind::NoMark, word_kind),
            name_start as u64 | (name_length as u64) << 32,
        );
        Some(())
    }

    /// `$name`, or the `$` of `$$name`.
    fn read_variable_name(&mut self) -> Option<()> {
        let source_bytes = self.source_bytes;
        let name_start = self.byte_offset + 1;
        let first_byte = *source_bytes.get(name_start)?;
        if first_byte == b'$' {
            self.byte_offset += 1;
            self.direct_tokens.finds_by_name = true;
            self.push_mark(mark!("$"));
            return Some(());
        }
        if !NAME_BYTE_ITEMS[first_byte as usize] || first_byte.is_ascii_digit() {
            return None;
        }
        let (name_length, is_ascii) = measure_name_bytes(&source_bytes[name_start..]);
        if !is_ascii {
            return None;
        }
        self.byte_offset = name_start + name_length;
        let variable_name = &source_bytes[name_start..self.byte_offset];
        let name_number = find_short_number(&source_bytes[name_start..], name_length);
        let cache_index = find_cache_index(name_number);
        let cache_bit = 1 << cache_index;
        // Safety: an entry whose bit is set was written.
        let (cached_number, cached_slot) = match self.filled_name_mask & cache_bit {
            0 => (0, 0),
            _ => unsafe { self.cached_name_items[cache_index].assume_init() },
        };
        if cached_number == name_number && name_number != 0 {
            self.push_value(DirectKind::VariableSlot, u64::from(cached_slot));
            return Some(());
        }
        // `$this`, and the variables PHP gives every scope.
        if matches!(first_byte, b'_' | b'G') || variable_name == b"this" {
            return None;
        }
        // Safety: ASCII bytes are UTF-8.
        let name_text = unsafe { core::str::from_utf8_unchecked(variable_name) };
        let variable_slot = match self.variable_names.find_slot(name_text) {
            Some(variable_slot) => {
                if let Some(named_shared) = self.named_shared_items.get_mut(variable_slot) {
                    *named_shared = true;
                }
                variable_slot
            }
            None => self.variable_names.add_name(name_text),
        } as u32;
        self.cached_name_items[cache_index] = MaybeUninit::new((name_number, variable_slot));
        self.filled_name_mask |= cache_bit;
        self.push_value(DirectKind::VariableSlot, u64::from(variable_slot));
        Some(())
    }

    /// `12`, or `0xFF`; a float and the other forms are the other lexer's.
    fn read_whole_number(&mut self) -> Option<()> {
        let number_bytes = &self.source_bytes[self.byte_offset..];
        let (radix_number, digits_start, most_digits) = match number_bytes {
            [b'0', b'x' | b'X', ..] => (16, 2, 15),
            _ => (10, 0, 18),
        };
        let mut digits_value = 0;
        let mut digit_count = 0;
        while let Some(digit_value) = number_bytes
            .get(digits_start + digit_count)
            .and_then(|&digit_byte| char::from(digit_byte).to_digit(radix_number))
        {
            // Before the digit is taken: one more may be past 64 bits.
            if digit_count == most_digits {
                return None;
            }
            digits_value = digits_value * i64::from(radix_number) + i64::from(digit_value);
            digit_count += 1;
        }
        let byte_count = digits_start + digit_count;
        if digit_count == 0
            || radix_number == 10 && digit_count > 1 && number_bytes[0] == b'0'
            || number_bytes
                .get(byte_count)
                .is_some_and(|&next_byte| NAME_BYTE_ITEMS[next_byte as usize] || next_byte == b'.')
        {
            return self.read_simple_float();
        }
        self.byte_offset += byte_count;
        self.push_value(DirectKind::IntegerLiteral, digits_value as u64);
        Some(())
    }

    /// `1.5`: digits on both sides of the point and nothing else.
    fn read_simple_float(&mut self) -> Option<()> {
        let number_bytes = &self.source_bytes[self.byte_offset..];
        let count_digits = |from_offset: usize| {
            number_bytes[from_offset..]
                .iter()
                .take_while(|digit_byte| digit_byte.is_ascii_digit())
                .count()
        };
        let whole_count = count_digits(0);
        if whole_count == 0 || number_bytes.get(whole_count) != Some(&b'.') {
            return None;
        }
        let fraction_count = count_digits(whole_count + 1);
        let byte_count = whole_count + 1 + fraction_count;
        if fraction_count == 0
            || number_bytes
                .get(byte_count)
                .is_some_and(|&next_byte| NAME_BYTE_ITEMS[next_byte as usize] || next_byte == b'.')
        {
            return None;
        }
        let float_value: f64 = core::str::from_utf8(&number_bytes[..byte_count])
            .ok()?
            .parse()
            .ok()?;
        self.byte_offset += byte_count;
        self.push_value(DirectKind::FloatLiteral, float_value.to_bits());
        Some(())
    }

    /// A string's bytes in the source, which may have ends of lines.
    fn push_source_text(&mut self, text_start: usize, text_end: usize) {
        self.push_value(
            DirectKind::SourceText,
            text_start as u64 | ((text_end - text_start) as u64) << 32,
        );
        self.count_text_lines(text_start, text_end);
    }

    fn count_text_lines(&mut self, text_start: usize, text_end: usize) {
        let newline_count = self.source_bytes[text_start..text_end]
            .iter()
            .filter(|&&text_byte| text_byte == b'\n')
            .count();
        self.line_number = self.line_number.saturating_add(newline_count as u32);
    }

    fn push_owned_text(&mut self, text_bytes: Vec<u8>) {
        let text_index = self.direct_tokens.owned_text_items.len() as u64;
        self.direct_tokens.owned_text_items.push(text_bytes);
        self.push_value(DirectKind::OwnedText, text_index);
    }

    fn read_single_quoted(&mut self) -> Option<()> {
        let body_start = self.byte_offset + 1;
        let body_bytes = &self.source_bytes[body_start..];
        let mut has_escape = false;
        let mut body_length = 0;
        loop {
            match *body_bytes.get(body_length)? {
                b'\'' => break,
                b'\\' => {
                    has_escape = true;
                    body_length += 2;
                }
                _ => body_length += 1,
            }
        }
        let body_end = body_start + body_length;
        self.byte_offset = body_end + 1;
        if !has_escape {
            self.push_source_text(body_start, body_end);
            return Some(());
        }
        let mut text_bytes = Vec::with_capacity(body_length);
        let mut body_iterator = body_bytes[..body_length].iter().copied().peekable();
        while let Some(body_byte) = body_iterator.next() {
            text_bytes.push(match body_byte {
                b'\\' => body_iterator
                    .next_if(|next_byte| matches!(next_byte, b'\'' | b'\\'))
                    .unwrap_or(b'\\'),
                _ => body_byte,
            });
        }
        self.push_owned_text(text_bytes);
        self.count_text_lines(body_start, body_end);
        Some(())
    }

    /// After a `"`: a string, or one with variables in it.
    fn read_double_quoted(&mut self) -> Option<()> {
        let body_start = self.byte_offset;
        let body_bytes = &self.source_bytes[body_start..];
        let body_length = body_bytes
            .iter()
            .position(|body_byte| matches!(body_byte, b'"' | b'\\' | b'$' | b'{'))?;
        if body_bytes[body_length] == b'"' {
            self.byte_offset += body_length + 1;
            self.push_source_text(body_start, body_start + body_length);
            return Some(());
        }
        let start_index = self.direct_tokens.token_items.len();
        self.push_value(DirectKind::TemplateStart, 0);
        self.read_template_parts()?;
        // With escapes and no variable in it, it is one text.
        let token_items = &mut self.direct_tokens.token_items;
        if let [start_token, text_token, end_token] = &token_items[start_index..]
            && end_token.token_kind == DirectKind::TemplateEnd
            && matches!(
                text_token.token_kind,
                DirectKind::SourceText | DirectKind::OwnedText
            )
        {
            let mut whole_token = *text_token;
            whole_token.line_number = start_token.line_number;
            token_items.truncate(start_index);
            token_items.push(whole_token);
        }
        Some(())
    }

    /// The parts of a string with variables in it, to its end or to a
    /// `{$`, whose code comes next.
    fn read_template_parts(&mut self) -> Option<()> {
        let source_bytes = self.source_bytes;
        loop {
            let text_start = self.byte_offset;
            let mut text_end = text_start;
            let mut has_escape = false;
            let end_byte = loop {
                let text_byte = *source_bytes.get(text_end)?;
                let next_byte = source_bytes.get(text_end + 1).copied().unwrap_or(0);
                match text_byte {
                    b'"' => break text_byte,
                    b'\\' => {
                        has_escape = true;
                        text_end += 2;
                        continue;
                    }
                    b'$' if next_byte == b'{' => return None,
                    b'$' if NAME_BYTE_ITEMS[next_byte as usize] && !next_byte.is_ascii_digit() => {
                        break text_byte;
                    }
                    b'{' if next_byte == b'$' => break text_byte,
                    _ => {}
                }
                text_end += 1;
            };
            if text_end > text_start {
                if has_escape {
                    let text_bytes = decode_simple_escapes(&source_bytes[text_start..text_end])?;
                    self.push_owned_text(text_bytes);
                    self.count_text_lines(text_start, text_end);
                } else {
                    self.push_source_text(text_start, text_end);
                }
            }
            self.byte_offset = text_end;
            match end_byte {
                b'"' => {
                    self.byte_offset += 1;
                    self.push_value(DirectKind::TemplateEnd, 0);
                    return Some(());
                }
                b'{' => {
                    self.byte_offset += 1;
                    self.open_bracket(mark!("{"), mark!("}"), true);
                    return Some(());
                }
                _ => {
                    self.read_variable_name()?;
                    // `$name[key]` and `$name->property`.
                    if matches!(source_bytes.get(self.byte_offset), Some(b'[' | b'-' | b'?')) {
                        return None;
                    }
                }
            }
        }
    }

    /// `(int)`, `(float)` or `(string)`; gives whether there was one.
    /// Every other way to write a cast is the other lexer's.
    #[inline]
    fn read_cast_mark(&mut self) -> Option<bool> {
        let cast_bytes = &self.source_bytes[self.byte_offset + 1..];
        let cast_number = match cast_bytes {
            [b'i', b'n', b't', b')', ..] => Some((0, 3)),
            [b'f', b'l', b'o', b'a', b't', b')', ..] => Some((1, 5)),
            [b's', b't', b'r', b'i', b'n', b'g', b')', ..] => Some((2, 6)),
            [b' ' | b'\t' | b'a'..=b'z' | b'A'..=b'Z', ..] => None,
            _ => return Some(false),
        };
        if let Some((cast_number, name_length)) = cast_number {
            self.byte_offset += name_length + 2;
            self.push_value(DirectKind::CastMark, cast_number);
            return Some(true);
        }
        let inner_bytes = cast_bytes.trim_ascii_start();
        let (name_length, _) = measure_name_bytes(inner_bytes);
        let after_bytes = inner_bytes[name_length..].trim_ascii_start();
        if after_bytes.first() == Some(&b')')
            && CAST_NAME_ITEMS.iter().any(|(cast_word, _)| {
                cast_word
                    .as_bytes()
                    .eq_ignore_ascii_case(&inner_bytes[..name_length])
            })
        {
            return None;
        }
        Some(false)
    }
}

/// A string's bytes with its escapes read; `None` for one that takes
/// digits.
fn decode_simple_escapes(text_bytes: &[u8]) -> Option<Vec<u8>> {
    let mut decoded_bytes = Vec::with_capacity(text_bytes.len());
    let mut byte_offset = 0;
    while let Some(&text_byte) = text_bytes.get(byte_offset) {
        byte_offset += 1;
        if text_byte != b'\\' {
            decoded_bytes.push(text_byte);
            continue;
        }
        let escaped_byte = *text_bytes.get(byte_offset)?;
        byte_offset += 1;
        let decoded_byte = match escaped_byte {
            b'n' => b'\n',
            b't' => b'\t',
            b'r' => b'\r',
            b'v' => 0x0B,
            b'e' => 0x1B,
            b'f' => 0x0C,
            b'\\' | b'$' | b'"' => escaped_byte,
            b'x' | b'X' | b'u' | b'0'..=b'7' => return None,
            _ => {
                decoded_bytes.push(b'\\');
                escaped_byte
            }
        };
        decoded_bytes.push(decoded_byte);
    }
    Some(decoded_bytes)
}
