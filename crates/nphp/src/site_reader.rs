//! Reads one PHP file for `nphp check` ([`crate::site_check`]): which of
//! PHP's names it uses, where, and which of them only behind a check that
//! they are there. Nothing of the file is run.
//!
//! It follows PHP 8.5's grammar (`Zend/zend_language_parser.y`), statement
//! by statement, and stops at what PHP's parser refuses. A name is looked
//! up as PHP looks it up: through `use`, the file's namespace, and for a
//! function or a constant the global one after it.
//!
//! **The rule for a check.** While it reads, it knows which names are
//! there for certain ([`KnownFact`]): inside `if (function_exists('x'))`,
//! after `if (!function_exists('x')) { return; }`, on the right of
//! `function_exists('x') &&`, and so on. Each condition gives what holds
//! when it is true and what holds when it is false ([`ConditionFacts`]),
//! and `!`, `&&`, `||`, `? :` and comparisons with `true` and `false` put
//! them together, so no pattern is looked for in the text. What can't be
//! decided counts as used with no check. `dev-docs/09-site-check.md` has
//! the rule in words, and what it doesn't see.

use std::collections::HashMap;

use crate::php_name_catalogue::{NameCatalogue, PhpNameKind, PhpNameNumber};
use crate::site_lexer::{SiteScanner, SiteToken, TokenKind};

/// How deep statements and expressions may nest: far deeper than code
/// someone wrote, and what the stack holds.
pub const MAX_SITE_NESTING: u32 = 5_000;

/// What compiler mode fixes or looks for when the program runs, which
/// the owner of a site wants to know of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModeUse {
    /// `eval(...)`.
    EvalCode = 0,
    /// `include` and the others with a path that is not fixed text.
    WorkedOutPath = 1,
    /// `$$name`.
    VariableByName = 2,
}

pub const MODE_USE_COUNT: usize = 3;

/// One of PHP's names that a file uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NameUse {
    pub name_number: PhpNameNumber,
    /// For a function or a constant written with no namespace inside one:
    /// the place in [`FileFindings::scoped_names`] of the name PHP looks
    /// for first, which the site may declare.
    pub scoped_number: Option<u32>,
    pub first_line: u32,
    /// The first use with no check before it.
    pub first_open_line: Option<u32>,
}

/// What a file holds.
#[derive(Debug, Default)]
pub struct FileFindings {
    pub name_uses: Vec<NameUse>,
    /// In lower case for functions.
    pub scoped_names: Vec<(PhpNameKind, Vec<u8>)>,
    /// The names of PHP's the file declares itself.
    pub declared_numbers: Vec<PhpNameNumber>,
    /// The functions and constants it declares in a namespace that have
    /// the last part of one of PHP's names, written as in
    /// [`FileFindings::scoped_names`].
    pub declared_scoped_names: Vec<(PhpNameKind, Vec<u8>)>,
    /// The first line of each [`ModeUse`].
    pub mode_lines: [Option<u32>; MODE_USE_COUNT],
    /// Why PHP can't read the file, with the line: what comes before is
    /// in the findings.
    pub file_fault: Option<(u32, String)>,
}

/// Reads the code of one file.
pub fn read_site_file(code_bytes: &[u8], name_catalogue: &NameCatalogue) -> FileFindings {
    let mut site_reader = SiteReader {
        code_bytes,
        name_catalogue,
        site_scanner: SiteScanner::create_scanner(code_bytes),
        ahead_tokens: [None; AHEAD_COUNT],
        ahead_count: 0,
        token_fault: None,
        is_halted: false,
        last_end: 0,
        nesting_depth: 0,
        line_place: (0, 1),
        namespace_name: Vec::new(),
        class_alias_map: HashMap::new(),
        function_alias_map: HashMap::new(),
        constant_alias_map: HashMap::new(),
        known_facts: Vec::new(),
        fact_floor: 0,
        use_index_map: HashMap::new(),
        scoped_index_map: HashMap::new(),
        file_findings: FileFindings::default(),
    };
    site_reader.site_scanner.skip_shebang_line();
    if let Err(site_fault) = site_reader.parse_whole_file() {
        let fault_line = site_reader.find_line(site_fault.fault_offset);
        site_reader.file_findings.file_fault = Some((fault_line, site_fault.fault_text));
    }
    site_reader.file_findings
}

/// Something that holds where the code being read runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KnownFact {
    /// The name is there.
    NameThere(PhpNameNumber),
    /// The extension is there, with all of its names.
    ExtensionThere(u16),
    /// PHP 8.5.13 never gets here (`if (PHP_VERSION_ID < 80000)`, or
    /// after a `return`).
    NeverRuns,
    /// A fact that no longer holds: a `goto` may have come here.
    NothingKnown,
}

/// More than any condition someone wrote has: past it, facts are dropped,
/// and what they are about counts as used with no check.
const MAX_CONDITION_FACTS: usize = 64;
const MAX_KNOWN_FACTS: usize = 256;

/// What holds after a condition is true, and after it is false.
#[derive(Debug, Clone, Default)]
struct ConditionFacts {
    true_facts: Vec<KnownFact>,
    false_facts: Vec<KnownFact>,
}

impl ConditionFacts {
    /// A condition PHP 8.5.13 always answers the same.
    fn create_fixed(is_true: bool) -> ConditionFacts {
        let mut condition_facts = ConditionFacts::default();
        if is_true {
            condition_facts.false_facts.push(KnownFact::NeverRuns);
        } else {
            condition_facts.true_facts.push(KnownFact::NeverRuns);
        }
        condition_facts
    }

    fn swap_sides(self) -> ConditionFacts {
        ConditionFacts {
            true_facts: self.false_facts,
            false_facts: self.true_facts,
        }
    }
}

/// What holds when both lists hold.
fn join_facts(left_facts: &[KnownFact], right_facts: &[KnownFact]) -> Vec<KnownFact> {
    let mut joined_facts = left_facts.to_vec();
    for right_fact in right_facts {
        if joined_facts.len() >= MAX_CONDITION_FACTS {
            break;
        }
        if !joined_facts.contains(right_fact) {
            joined_facts.push(*right_fact);
        }
    }
    joined_facts
}

/// What holds when one of the lists does, and nobody knows which. One of
/// a place never reached doesn't count.
fn merge_facts(left_facts: &[KnownFact], right_facts: &[KnownFact]) -> Vec<KnownFact> {
    if left_facts.contains(&KnownFact::NeverRuns) {
        return right_facts.to_vec();
    }
    if right_facts.contains(&KnownFact::NeverRuns) {
        return left_facts.to_vec();
    }
    left_facts
        .iter()
        .filter(|left_fact| right_facts.contains(left_fact))
        .copied()
        .collect()
}

/// A value the reader knows without running anything.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum FixedValue {
    #[default]
    NotFixed,
    /// A string written with no variable, by where it is.
    FixedText(usize, usize),
    /// `Name::class`, looked up.
    ClassText(Vec<u8>),
    BooleanValue(bool),
    NumberValue(i64),
    /// `PHP_VERSION_ID` and the parts of the version.
    VersionNumber(i64),
    /// `PHP_VERSION`.
    VersionText,
}

/// What an expression can be followed by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum OperandKind {
    /// Only by an operator.
    #[default]
    PlainValue,
    /// Something that can be given a value.
    VariablePlace,
    /// `(...)`, an array, a string, `new X()`: by `[`, `->`, `::` and `(`.
    OpenValue,
    /// `X::Y`: not by `(`, which makes it a call.
    ClassConstant,
    /// `NAME`: by `[` and `->`.
    NamedConstant,
}

/// What an expression is, as far as the reader cares.
#[derive(Debug, Default)]
struct ExpressionView {
    operand_kind: OperandKind,
    fixed_value: FixedValue,
    /// Whether it is a path nphp knows before the script runs: fixed
    /// text, `__DIR__` and `__FILE__`, and those joined.
    is_fixed_path: bool,
    condition_facts: Option<Box<ConditionFacts>>,
}

impl ExpressionView {
    fn create_view(operand_kind: OperandKind) -> ExpressionView {
        ExpressionView {
            operand_kind,
            ..ExpressionView::default()
        }
    }

    fn create_condition(condition_facts: ConditionFacts) -> ExpressionView {
        let has_facts =
            !condition_facts.true_facts.is_empty() || !condition_facts.false_facts.is_empty();
        ExpressionView {
            condition_facts: has_facts.then(|| Box::new(condition_facts)),
            ..ExpressionView::default()
        }
    }

    fn take_facts(&mut self) -> ConditionFacts {
        self.condition_facts
            .take()
            .map(|condition_facts| *condition_facts)
            .unwrap_or_default()
    }
}

/// What holds after a statement, for the rest of its block:
/// [`KnownFact::NeverRuns`] when the statement leaves the block.
type StatementFacts = Vec<KnownFact>;

/// Where a statement is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatementPlace {
    /// In no block: a function there is declared before the file runs.
    OutsideBlocks,
    /// In a plain `{ }` in no other block: the same for a function, but
    /// not a place for `use`, `const` and `namespace`.
    PlainBlock,
    InsideBlock,
}

/// The facts known before a part of the file.
#[derive(Clone, Copy)]
struct FactMark {
    fact_count: usize,
    fact_floor: usize,
}

/// Where PHP's parser refuses the file, and why.
struct SiteFault {
    fault_offset: usize,
    fault_text: String,
}

type SiteResult<Value> = Result<Value, SiteFault>;

/// How many tokens the reader looks ahead, at most.
const AHEAD_COUNT: usize = 5;

/// How tight PHP's operators bind, from the loosest
/// (`zend_language_parser.y`).
mod binding_level {
    pub const ANY_OPERATOR: u8 = 0;
    pub const LOGICAL_OR: u8 = 4;
    pub const LOGICAL_XOR: u8 = 5;
    pub const LOGICAL_AND: u8 = 6;
    pub const AFTER_PRINT: u8 = 8;
    pub const AFTER_YIELD: u8 = 9;
    pub const AFTER_YIELD_FROM: u8 = 11;
    pub const TERNARY_MARK: u8 = 12;
    pub const COALESCE_MARK: u8 = 13;
    pub const BOOLEAN_OR: u8 = 14;
    pub const BOOLEAN_AND: u8 = 15;
    pub const BIT_OR: u8 = 16;
    pub const BIT_XOR: u8 = 17;
    pub const BIT_AND: u8 = 18;
    pub const EQUAL_MARK: u8 = 19;
    pub const COMPARE_MARK: u8 = 20;
    pub const PIPE_MARK: u8 = 21;
    pub const JOIN_MARK: u8 = 22;
    pub const SHIFT_MARK: u8 = 23;
    pub const PLUS_MARK: u8 = 24;
    pub const TIMES_MARK: u8 = 25;
    pub const INSTANCEOF_WORD: u8 = 27;
    pub const POWER_MARK: u8 = 29;
    pub const NO_OPERATOR: u8 = 30;
}

/// PHP 8.5.13, which nphp runs a site as.
const PHP_VERSION_NUMBERS: [i64; 3] = [8, 5, 13];

struct SiteReader<'code, 'names> {
    code_bytes: &'code [u8],
    name_catalogue: &'names NameCatalogue,
    site_scanner: SiteScanner<'code>,
    ahead_tokens: [Option<SiteToken>; AHEAD_COUNT],
    ahead_count: usize,
    /// What is wrong in a token ahead, which is a `BadCharacter` then.
    token_fault: Option<&'static str>,
    /// Whether `__halt_compiler();` ended the code.
    is_halted: bool,
    /// Where the last token taken ends.
    last_end: usize,
    nesting_depth: u32,
    /// A place in the file, and its line: the next line is counted from
    /// here.
    line_place: (usize, u32),
    /// The namespace the code is in, as written; empty for none.
    namespace_name: Vec<u8>,
    /// What `use` brings: the name in the file (in lower case but for
    /// constants), and the full one.
    class_alias_map: HashMap<Vec<u8>, Vec<u8>>,
    function_alias_map: HashMap<Vec<u8>, Vec<u8>>,
    constant_alias_map: HashMap<Vec<u8>, Vec<u8>>,
    /// What holds here, those from `fact_floor` on.
    known_facts: Vec<KnownFact>,
    fact_floor: usize,
    use_index_map: HashMap<(PhpNameNumber, Option<u32>), usize>,
    scoped_index_map: HashMap<(PhpNameKind, Vec<u8>), u32>,
    file_findings: FileFindings,
}

const fn own(own_character: u8) -> TokenKind {
    TokenKind::OwnCharacter(own_character)
}

/// Tokens.
impl<'code> SiteReader<'code, '_> {
    /// The kind of the token `distance` after the next one, at most
    /// [`AHEAD_COUNT`] - 1; the end of the file as a character 0.
    fn peek_kind_at(&mut self, distance: usize) -> TokenKind {
        while self.ahead_count <= distance {
            self.ahead_tokens[self.ahead_count] = self.scan_code_token();
            self.ahead_count += 1;
        }
        self.ahead_tokens[distance].map_or(own(0), |site_token| site_token.token_kind)
    }

    fn peek_kind(&mut self) -> TokenKind {
        self.peek_kind_at(0)
    }

    fn is_next(&mut self, token_kind: TokenKind) -> bool {
        self.peek_kind() == token_kind
    }

    /// The next token PHP's parser gets: no white space, no comment, a
    /// closing tag as `;`.
    fn scan_code_token(&mut self) -> Option<SiteToken> {
        loop {
            if self.is_halted {
                return None;
            }
            let mut site_token = self.site_scanner.scan_token()?;
            if let Some(fault_text) = self.site_scanner.take_token_fault() {
                self.token_fault.get_or_insert(fault_text);
                site_token.token_kind = TokenKind::BadCharacter;
            }
            site_token.token_kind = match site_token.token_kind {
                TokenKind::WhiteSpace
                | TokenKind::OpenTag
                | TokenKind::CommentText
                | TokenKind::DocComment => continue,
                TokenKind::CloseTag => own(b';'),
                TokenKind::OpenTagWithEcho => TokenKind::EchoWord,
                token_kind => token_kind,
            };
            return Some(site_token);
        }
    }

    fn take_token(&mut self) -> SiteToken {
        self.peek_kind();
        let site_token = self.ahead_tokens[0].unwrap_or(SiteToken {
            token_kind: own(0),
            start_offset: self.code_bytes.len(),
            end_offset: self.code_bytes.len(),
        });
        self.ahead_tokens.rotate_left(1);
        self.ahead_count -= 1;
        self.last_end = site_token.end_offset;
        site_token
    }

    fn take_if(&mut self, token_kind: TokenKind) -> bool {
        let is_there = self.is_next(token_kind);
        if is_there {
            self.take_token();
        }
        is_there
    }

    fn expect_kind(&mut self, token_kind: TokenKind) -> SiteResult<SiteToken> {
        if self.is_next(token_kind) {
            Ok(self.take_token())
        } else {
            Err(self.create_unexpected_fault())
        }
    }

    fn expect_character(&mut self, own_character: u8) -> SiteResult<SiteToken> {
        self.expect_kind(own(own_character))
    }

    fn read_token_text(&self, site_token: SiteToken) -> &'code [u8] {
        &self.code_bytes[site_token.start_offset..site_token.end_offset]
    }

    /// The next token is not one PHP's grammar has here.
    fn create_unexpected_fault(&mut self) -> SiteFault {
        const LONGEST_TOKEN_TEXT: usize = 40;
        let site_token = self.take_token();
        if site_token.start_offset >= self.code_bytes.len() {
            return SiteFault {
                fault_offset: self.code_bytes.len(),
                fault_text: "the file ends too early".to_string(),
            };
        }
        if site_token.token_kind == TokenKind::BadCharacter
            && let Some(fault_text) = self.token_fault.take()
        {
            return SiteFault {
                fault_offset: site_token.start_offset,
                fault_text: fault_text.to_string(),
            };
        }
        let token_text = self.read_token_text(site_token);
        let shown_text =
            String::from_utf8_lossy(&token_text[..token_text.len().min(LONGEST_TOKEN_TEXT)]);
        SiteFault {
            fault_offset: site_token.start_offset,
            fault_text: format!("PHP doesn't expect {:?} here", shown_text.trim_end()),
        }
    }

    /// The line of a place in the file, counted from the last one asked
    /// about.
    fn find_line(&mut self, byte_offset: usize) -> u32 {
        let (known_offset, known_line) = self.line_place;
        let (first_offset, last_offset) = (
            known_offset.min(byte_offset),
            known_offset.max(byte_offset).min(self.code_bytes.len()),
        );
        let line_count = (first_offset..last_offset)
            .filter(|&newline_offset| {
                // `\r\n` counts at its `\n`.
                match self.code_bytes[newline_offset] {
                    b'\n' => true,
                    b'\r' => self.code_bytes.get(newline_offset + 1) != Some(&b'\n'),
                    _ => false,
                }
            })
            .count() as u32;
        let line_number = if byte_offset >= known_offset {
            known_line + line_count
        } else {
            known_line - line_count
        };
        self.line_place = (byte_offset, line_number);
        line_number
    }

    /// One level deeper; [`SiteReader::leave_nesting`] goes back.
    fn enter_nesting(&mut self) -> SiteResult<()> {
        self.nesting_depth += 1;
        if self.nesting_depth > MAX_SITE_NESTING {
            return Err(SiteFault {
                fault_offset: self.last_end,
                fault_text: format!("it nests deeper than {MAX_SITE_NESTING} levels"),
            });
        }
        Ok(())
    }

    fn leave_nesting(&mut self) {
        self.nesting_depth -= 1;
    }
}

/// Facts.
impl SiteReader<'_, '_> {
    fn mark_facts(&self) -> FactMark {
        FactMark {
            fact_count: self.known_facts.len(),
            fact_floor: self.fact_floor,
        }
    }

    /// Adds what holds from here on, until [`SiteReader::restore_facts`].
    fn add_facts(&mut self, new_facts: &[KnownFact]) {
        for new_fact in new_facts {
            if self.known_facts.len() < MAX_KNOWN_FACTS
                && !self.known_facts[self.fact_floor..].contains(new_fact)
            {
                self.known_facts.push(*new_fact);
            }
        }
    }

    fn restore_facts(&mut self, fact_mark: FactMark) {
        self.known_facts.truncate(fact_mark.fact_count);
        self.fact_floor = fact_mark.fact_floor;
    }

    /// Nothing that held holds here.
    fn forget_facts(&mut self) {
        self.fact_floor = self.known_facts.len();
    }

    /// Every fact stops holding, also after the blocks this is in.
    fn cancel_facts(&mut self) {
        self.known_facts.fill(KnownFact::NothingKnown);
    }

    /// The facts added since the mark.
    fn list_new_facts(&self, fact_mark: FactMark) -> Vec<KnownFact> {
        self.known_facts[fact_mark.fact_count..]
            .iter()
            .filter(|&&known_fact| known_fact != KnownFact::NothingKnown)
            .copied()
            .collect()
    }

    fn is_never_run(&self) -> bool {
        self.known_facts[self.fact_floor..].contains(&KnownFact::NeverRuns)
    }

    /// Whether a check says the name is there, or that the code never
    /// runs.
    fn is_name_checked(&self, name_number: PhpNameNumber) -> bool {
        let extension_number = self.name_catalogue.get_name(name_number).extension_number;
        self.known_facts[self.fact_floor..]
            .iter()
            .any(|known_fact| match *known_fact {
                KnownFact::NameThere(known_number) => known_number == name_number,
                KnownFact::ExtensionThere(known_number) => known_number == extension_number,
                KnownFact::NeverRuns => true,
                KnownFact::NothingKnown => false,
            })
    }
}

/// Names.
impl SiteReader<'_, '_> {
    fn note_mode_use(&mut self, mode_use: ModeUse, byte_offset: usize) {
        if self.file_findings.mode_lines[mode_use as usize].is_none() {
            let line_number = self.find_line(byte_offset);
            self.file_findings.mode_lines[mode_use as usize] = Some(line_number);
        }
    }

    fn note_name_use(
        &mut self,
        name_number: PhpNameNumber,
        scoped_name: Option<(PhpNameKind, Vec<u8>)>,
        byte_offset: usize,
    ) {
        let scoped_number = scoped_name.map(|scoped_name| {
            if let Some(&scoped_number) = self.scoped_index_map.get(&scoped_name) {
                return scoped_number;
            }
            let scoped_number = self.file_findings.scoped_names.len() as u32;
            self.file_findings.scoped_names.push(scoped_name.clone());
            self.scoped_index_map.insert(scoped_name, scoped_number);
            scoped_number
        });
        let is_open_use = !self.is_name_checked(name_number);
        let use_key = (name_number, scoped_number);
        match self.use_index_map.get(&use_key) {
            Some(&use_index) => {
                if is_open_use
                    && self.file_findings.name_uses[use_index]
                        .first_open_line
                        .is_none()
                {
                    let line_number = self.find_line(byte_offset);
                    self.file_findings.name_uses[use_index].first_open_line = Some(line_number);
                }
            }
            None => {
                let line_number = self.find_line(byte_offset);
                self.use_index_map
                    .insert(use_key, self.file_findings.name_uses.len());
                self.file_findings.name_uses.push(NameUse {
                    name_number,
                    scoped_number,
                    first_line: line_number,
                    first_open_line: is_open_use.then_some(line_number),
                });
            }
        }
    }

    /// A name of the namespace the code is in.
    fn add_namespace(&self, name_text: &[u8]) -> Vec<u8> {
        if self.namespace_name.is_empty() {
            return name_text.to_vec();
        }
        [&self.namespace_name, &b"\\"[..], name_text].concat()
    }

    /// The full name of a class.
    fn find_class_name(&self, name_token: SiteToken) -> Vec<u8> {
        let name_text = self.read_token_text(name_token);
        match name_token.token_kind {
            TokenKind::FullName => name_text[1..].to_vec(),
            TokenKind::RelativeName => self.add_namespace(&name_text[b"namespace\\".len()..]),
            _ => {
                let first_length = name_text
                    .iter()
                    .position(|&name_byte| name_byte == b'\\')
                    .unwrap_or(name_text.len());
                if !self.class_alias_map.is_empty()
                    && let Some(full_name) = self
                        .class_alias_map
                        .get(&name_text[..first_length].to_ascii_lowercase())
                {
                    return [full_name, &name_text[first_length..]].concat();
                }
                self.add_namespace(name_text)
            }
        }
    }

    /// The use of a class by its name; gives its full name, or `None` for
    /// `self`, `parent` and `static`.
    fn note_class_use(&mut self, name_token: SiteToken) -> Option<Vec<u8>> {
        let name_text = self.read_token_text(name_token);
        if name_token.token_kind == TokenKind::StaticWord
            || [&b"self"[..], b"parent"]
                .iter()
                .any(|own_word| name_text.eq_ignore_ascii_case(own_word))
        {
            return None;
        }
        let class_name = self.find_class_name(name_token);
        if let Some(name_number) = self
            .name_catalogue
            .find_name(PhpNameKind::ClassName, &class_name)
        {
            self.note_name_use(name_number, None, name_token.start_offset);
        }
        Some(class_name)
    }

    /// The use of a function or a constant by its name; gives the global
    /// name PHP may find.
    fn note_plain_use(&mut self, name_kind: PhpNameKind, name_token: SiteToken) -> Vec<u8> {
        let name_text = self.read_token_text(name_token);
        let is_function = name_kind == PhpNameKind::FunctionName;
        if name_token.token_kind != TokenKind::PlainName {
            // Its first part can be what `use` brings of a namespace.
            let full_name = self.find_class_name(name_token);
            if let Some(name_number) = self.name_catalogue.find_name(name_kind, &full_name) {
                self.note_name_use(name_number, None, name_token.start_offset);
            }
            return full_name;
        }
        let alias_map = if is_function {
            &self.function_alias_map
        } else {
            &self.constant_alias_map
        };
        if !alias_map.is_empty() {
            let alias_key = if is_function {
                name_text.to_ascii_lowercase()
            } else {
                name_text.to_vec()
            };
            if let Some(full_name) = alias_map.get(&alias_key).cloned() {
                if let Some(name_number) = self.name_catalogue.find_name(name_kind, &full_name) {
                    self.note_name_use(name_number, None, name_token.start_offset);
                }
                return full_name;
            }
        }
        if let Some(name_number) = self.name_catalogue.find_name(name_kind, name_text) {
            let scoped_name = (!self.namespace_name.is_empty())
                .then(|| (name_kind, self.create_scoped_name(name_kind, name_text)));
            self.note_name_use(name_number, scoped_name, name_token.start_offset);
        }
        name_text.to_vec()
    }

    /// How a name in the namespace is kept: what PHP doesn't look at the
    /// case of, in lower case.
    fn create_scoped_name(&self, name_kind: PhpNameKind, name_text: &[u8]) -> Vec<u8> {
        let mut scoped_name = self.add_namespace(name_text);
        let lower_length = if name_kind == PhpNameKind::ConstantName {
            scoped_name.len() - name_text.len()
        } else {
            scoped_name.len()
        };
        scoped_name[..lower_length].make_ascii_lowercase();
        scoped_name
    }

    /// The file declares a function, a class or a constant: `full_name`,
    /// with its namespace.
    fn note_declared_name(&mut self, name_kind: PhpNameKind, full_name: &[u8]) {
        if self.is_never_run() {
            return;
        }
        if let Some(name_number) = self.name_catalogue.find_name(name_kind, full_name) {
            self.file_findings.declared_numbers.push(name_number);
            return;
        }
        if name_kind == PhpNameKind::ClassName {
            return;
        }
        if let Some(last_mark) = full_name.iter().rposition(|&name_byte| name_byte == b'\\')
            && self
                .name_catalogue
                .find_name(name_kind, &full_name[last_mark + 1..])
                .is_some()
        {
            let mut scoped_name = full_name.to_vec();
            let lower_length = if name_kind == PhpNameKind::ConstantName {
                last_mark
            } else {
                scoped_name.len()
            };
            scoped_name[..lower_length].make_ascii_lowercase();
            self.file_findings
                .declared_scoped_names
                .push((name_kind, scoped_name));
        }
    }

    /// The text of a string written with no variable, without its quotes
    /// and with `\\` as `\`: names have no other escape.
    fn read_fixed_text(&self, fixed_value: &FixedValue) -> Option<Vec<u8>> {
        match fixed_value {
            FixedValue::FixedText(start_offset, end_offset) => {
                let mut string_text = &self.code_bytes[*start_offset..*end_offset];
                if matches!(string_text.first(), Some(b'b' | b'B')) {
                    string_text = &string_text[1..];
                }
                let inner_text = string_text.get(1..string_text.len() - 1)?;
                let mut fixed_text = Vec::with_capacity(inner_text.len());
                let mut was_escape = false;
                for &text_byte in inner_text {
                    was_escape = text_byte == b'\\' && !was_escape;
                    if text_byte != b'\\' || was_escape {
                        fixed_text.push(text_byte);
                    }
                }
                Some(fixed_text)
            }
            FixedValue::ClassText(class_name) => Some(class_name.clone()),
            _ => None,
        }
    }

    /// The name a check asks about: one `\` before it doesn't count.
    fn find_checked_name(
        &self,
        name_kind: PhpNameKind,
        fixed_value: &FixedValue,
    ) -> Option<PhpNameNumber> {
        let checked_text = self.read_fixed_text(fixed_value)?;
        let bare_text = checked_text.strip_prefix(b"\\").unwrap_or(&checked_text);
        self.name_catalogue.find_name(name_kind, bare_text)
    }
}

/// Whether a word can be a member's name, or an argument's
/// (`identifier`): a name, or any of PHP's words.
fn is_identifier(token_kind: TokenKind) -> bool {
    use TokenKind::*;
    is_member_modifier(token_kind) && !matches!(token_kind, PublicSet | ProtectedSet | PrivateSet)
        || matches!(
            token_kind,
            PlainName
                | IncludeWord
                | IncludeOnceWord
                | EvalWord
                | RequireWord
                | RequireOnceWord
                | LogicalOr
                | LogicalXor
                | LogicalAnd
                | InstanceofWord
                | NewWord
                | CloneWord
                | ExitWord
                | IfWord
                | ElseifWord
                | ElseWord
                | EndifWord
                | EchoWord
                | DoWord
                | WhileWord
                | EndwhileWord
                | ForWord
                | EndforWord
                | ForeachWord
                | EndforeachWord
                | DeclareWord
                | EnddeclareWord
                | AsWord
                | TryWord
                | CatchWord
                | FinallyWord
                | ThrowWord
                | UseWord
                | InsteadofWord
                | GlobalWord
                | VarWord
                | UnsetWord
                | IssetWord
                | EmptyWord
                | ContinueWord
                | GotoWord
                | FunctionWord
                | ConstWord
                | ReturnWord
                | PrintWord
                | YieldWord
                | ListWord
                | SwitchWord
                | EndswitchWord
                | CaseWord
                | DefaultWord
                | BreakWord
                | ArrayWord
                | CallableWord
                | ExtendsWord
                | ImplementsWord
                | NamespaceWord
                | TraitWord
                | InterfaceWord
                | ClassWord
                | ClassConstant
                | TraitConstant
                | FunctionConstant
                | MethodConstant
                | LineConstant
                | FileConstant
                | DirectoryConstant
                | NamespaceConstant
                | FnWord
                | MatchWord
                | EnumWord
                | PropertyConstant
        )
}

fn is_member_modifier(token_kind: TokenKind) -> bool {
    use TokenKind::*;
    matches!(
        token_kind,
        PublicWord
            | ProtectedWord
            | PrivateWord
            | PublicSet
            | ProtectedSet
            | PrivateSet
            | StaticWord
            | AbstractWord
            | FinalWord
            | ReadonlyWord
    )
}

fn is_class_modifier(token_kind: TokenKind) -> bool {
    matches!(
        token_kind,
        TokenKind::AbstractWord | TokenKind::FinalWord | TokenKind::ReadonlyWord
    )
}

/// A name of a class, a function or a constant.
fn is_name_kind(token_kind: TokenKind) -> bool {
    matches!(
        token_kind,
        TokenKind::PlainName
            | TokenKind::QualifiedName
            | TokenKind::FullName
            | TokenKind::RelativeName
    )
}

fn is_ampersand(token_kind: TokenKind) -> bool {
    matches!(
        token_kind,
        TokenKind::AmpersandAlone | TokenKind::AmpersandBeforeVariable
    )
}

/// What ends the statements of a block, whichever it is.
fn is_block_end(token_kind: TokenKind) -> bool {
    use TokenKind::*;
    matches!(
        token_kind,
        OwnCharacter(0 | b'}')
            | ElseWord
            | ElseifWord
            | EndifWord
            | EndwhileWord
            | EndforWord
            | EndforeachWord
            | EndswitchWord
            | EnddeclareWord
            | CaseWord
            | DefaultWord
    )
}

/// `=` with an operator before it.
fn is_operator_equal(token_kind: TokenKind) -> bool {
    use TokenKind::*;
    matches!(
        token_kind,
        PlusEqual
            | MinusEqual
            | MultiplyEqual
            | PowerEqual
            | DivideEqual
            | ConcatEqual
            | ModuloEqual
            | AndEqual
            | OrEqual
            | XorEqual
            | ShiftLeftEqual
            | ShiftRightEqual
            | CoalesceEqual
    )
}

/// Whether nothing of an expression can start here, after `yield`.
fn is_expression_end(token_kind: TokenKind) -> bool {
    matches!(
        token_kind,
        TokenKind::OwnCharacter(0 | b';' | b')' | b']' | b'}' | b',' | b':')
            | TokenKind::DoubleArrow
            | TokenKind::AsWord
    ) || (find_binary_level(token_kind).is_some()
        && !matches!(token_kind, TokenKind::OwnCharacter(b'+' | b'-')))
}

/// How tight an operator between two values binds, and the least its
/// right side must.
fn find_binary_level(token_kind: TokenKind) -> Option<(u8, u8)> {
    use TokenKind::*;
    use binding_level::*;
    let left_level = match token_kind {
        LogicalOr => LOGICAL_OR,
        LogicalXor => LOGICAL_XOR,
        LogicalAnd => LOGICAL_AND,
        OwnCharacter(b'?') => TERNARY_MARK,
        CoalesceMark => return Some((COALESCE_MARK, COALESCE_MARK)),
        BooleanOr => BOOLEAN_OR,
        BooleanAnd => BOOLEAN_AND,
        OwnCharacter(b'|') => BIT_OR,
        OwnCharacter(b'^') => BIT_XOR,
        AmpersandAlone | AmpersandBeforeVariable => BIT_AND,
        EqualMark | NotEqual | IdenticalMark | NotIdentical | SpaceshipMark => EQUAL_MARK,
        OwnCharacter(b'<' | b'>') | SmallerOrEqual | GreaterOrEqual => COMPARE_MARK,
        PipeMark => PIPE_MARK,
        OwnCharacter(b'.') => JOIN_MARK,
        ShiftLeft | ShiftRight => SHIFT_MARK,
        OwnCharacter(b'+' | b'-') => PLUS_MARK,
        OwnCharacter(b'*' | b'/' | b'%') => TIMES_MARK,
        InstanceofWord => INSTANCEOF_WORD,
        PowerMark => return Some((POWER_MARK, POWER_MARK)),
        _ => return None,
    };
    Some((left_level, left_level + 1))
}

/// Statements.
impl<'code> SiteReader<'code, '_> {
    fn parse_whole_file(&mut self) -> SiteResult<()> {
        self.parse_statement_list(StatementPlace::OutsideBlocks)?;
        self.expect_character(0)?;
        Ok(())
    }

    /// The statements up to the end of their block, which stays.
    fn parse_statement_list(&mut self, place: StatementPlace) -> SiteResult<StatementFacts> {
        let fact_mark = self.mark_facts();
        loop {
            let token_kind = self.peek_kind();
            if is_block_end(token_kind) {
                break;
            }
            if token_kind == TokenKind::PlainName && self.peek_kind_at(1) == own(b':') {
                // A label: a `goto` anywhere in the function may come here.
                self.take_token();
                self.take_token();
                self.cancel_facts();
                continue;
            }
            let statement_facts = self.parse_statement(place)?;
            self.add_facts(&statement_facts);
        }
        let block_facts = self.list_new_facts(fact_mark);
        self.restore_facts(fact_mark);
        Ok(block_facts)
    }

    /// `{ statements }`.
    fn parse_block(&mut self, place: StatementPlace) -> SiteResult<StatementFacts> {
        self.expect_character(b'{')?;
        let block_facts = self.parse_statement_list(place)?;
        self.expect_character(b'}')?;
        Ok(block_facts)
    }

    /// A statement that runs only where the facts hold.
    fn parse_guarded_statement(&mut self, guard_facts: &[KnownFact]) -> SiteResult<StatementFacts> {
        let fact_mark = self.mark_facts();
        self.add_facts(guard_facts);
        let statement_facts = self.parse_statement(StatementPlace::InsideBlock)?;
        self.restore_facts(fact_mark);
        Ok(statement_facts)
    }

    /// The statements of `:` ... `endwhile` and the others.
    fn parse_guarded_list(&mut self, guard_facts: &[KnownFact]) -> SiteResult<StatementFacts> {
        let fact_mark = self.mark_facts();
        self.add_facts(guard_facts);
        let list_facts = self.parse_statement_list(StatementPlace::InsideBlock)?;
        self.restore_facts(fact_mark);
        Ok(list_facts)
    }

    fn parse_statement(&mut self, place: StatementPlace) -> SiteResult<StatementFacts> {
        self.enter_nesting()?;
        let statement_facts = self.parse_open_statement(place)?;
        self.leave_nesting();
        Ok(statement_facts)
    }

    fn parse_open_statement(&mut self, place: StatementPlace) -> SiteResult<StatementFacts> {
        use TokenKind::*;
        let token_kind = self.peek_kind();
        match token_kind {
            OwnCharacter(b'{') => {
                let block_place = if place == StatementPlace::InsideBlock {
                    place
                } else {
                    StatementPlace::PlainBlock
                };
                return self.parse_block(block_place);
            }
            OwnCharacter(b';') | InlineHtml => {
                self.take_token();
            }
            IfWord => return self.parse_if_statement(),
            WhileWord => {
                self.take_token();
                let condition_facts = self.parse_condition()?;
                self.parse_loop_body(&condition_facts.true_facts, EndwhileWord)?;
            }
            DoWord => {
                self.take_token();
                self.parse_statement(StatementPlace::InsideBlock)?;
                self.expect_kind(WhileWord)?;
                self.parse_condition()?;
                self.expect_character(b';')?;
            }
            ForWord => {
                self.take_token();
                self.expect_character(b'(')?;
                self.parse_for_expressions(b';')?;
                let condition_facts = self.parse_for_expressions(b';')?;
                self.parse_for_expressions(b')')?;
                self.parse_loop_body(&condition_facts.true_facts, EndforWord)?;
            }
            ForeachWord => self.parse_foreach_statement()?,
            SwitchWord => self.parse_switch_statement()?,
            BreakWord | ContinueWord | ReturnWord => {
                self.take_token();
                if !self.is_next(own(b';')) {
                    self.parse_whole_expression()?;
                }
                self.expect_character(b';')?;
                return Ok(vec![KnownFact::NeverRuns]);
            }
            GotoWord => {
                self.take_token();
                self.expect_kind(PlainName)?;
                self.expect_character(b';')?;
            }
            GlobalWord => {
                self.take_token();
                loop {
                    self.parse_simple_variable(0)?;
                    if !self.take_if(own(b',')) {
                        break;
                    }
                }
                self.expect_character(b';')?;
            }
            StaticWord if self.peek_kind_at(1) == VariableName => {
                self.take_token();
                loop {
                    self.expect_kind(VariableName)?;
                    self.parse_default_value()?;
                    if !self.take_if(own(b',')) {
                        break;
                    }
                }
                self.expect_character(b';')?;
            }
            EchoWord => {
                self.take_token();
                loop {
                    self.parse_whole_expression()?;
                    if !self.take_if(own(b',')) {
                        break;
                    }
                }
                self.expect_character(b';')?;
            }
            UnsetWord => {
                self.take_token();
                self.expect_character(b'(')?;
                self.parse_variable_place()?;
                while self.take_if(own(b',')) {
                    if self.is_next(own(b')')) {
                        break;
                    }
                    self.parse_variable_place()?;
                }
                self.expect_character(b')')?;
                self.expect_character(b';')?;
            }
            DeclareWord => {
                self.take_token();
                self.expect_character(b'(')?;
                self.parse_constant_list(false)?;
                self.expect_character(b')')?;
                self.parse_loop_body(&[], EnddeclareWord)?;
            }
            TryWord => return self.parse_try_statement(),
            VoidCast => {
                self.take_token();
                self.parse_whole_expression()?;
                self.expect_character(b';')?;
            }
            HaltCompiler if place == StatementPlace::OutsideBlocks => {
                self.take_token();
                self.expect_character(b'(')?;
                self.expect_character(b')')?;
                self.expect_character(b';')?;
                self.is_halted = true;
            }
            NamespaceWord if place == StatementPlace::OutsideBlocks => {
                self.parse_namespace_statement()?;
            }
            UseWord if place == StatementPlace::OutsideBlocks => self.parse_use_statement()?,
            ConstWord if place == StatementPlace::OutsideBlocks => {
                self.take_token();
                self.parse_constant_list(true)?;
                self.expect_character(b';')?;
            }
            AttributeOpen => {
                self.parse_attributes()?;
                let is_declaration = self.is_declaration_next()
                    || (place == StatementPlace::OutsideBlocks && self.is_next(ConstWord));
                if !is_declaration && !self.is_closure_next() {
                    return Err(self.create_unexpected_fault());
                }
                return self.parse_open_statement(place);
            }
            _ if self.is_declaration_next() => self.parse_declaration(place)?,
            _ => {
                let mut expression_view = self.parse_whole_expression()?;
                self.expect_character(b';')?;
                let condition_facts = expression_view.take_facts();
                return Ok(merge_facts(
                    &condition_facts.true_facts,
                    &condition_facts.false_facts,
                ));
            }
        }
        Ok(Vec::new())
    }

    /// `(condition)`.
    fn parse_condition(&mut self) -> SiteResult<ConditionFacts> {
        self.expect_character(b'(')?;
        let mut condition_view = self.parse_whole_expression()?;
        self.expect_character(b')')?;
        Ok(condition_view.take_facts())
    }

    /// The statement of a loop, or `:` and statements up to its end word.
    fn parse_loop_body(
        &mut self,
        guard_facts: &[KnownFact],
        end_word: TokenKind,
    ) -> SiteResult<()> {
        if self.take_if(own(b':')) {
            self.parse_guarded_list(guard_facts)?;
            self.expect_kind(end_word)?;
            self.expect_character(b';')?;
        } else {
            self.parse_guarded_statement(guard_facts)?;
        }
        Ok(())
    }

    /// `if`, its `elseif`s and its `else`, in both of PHP's ways to write
    /// them.
    fn parse_if_statement(&mut self) -> SiteResult<StatementFacts> {
        // What holds once no condition so far was true, and what holds
        // after the whole statement.
        let mut otherwise_facts = Vec::new();
        let mut after_facts = vec![KnownFact::NeverRuns];
        let mut has_end_word = None;
        let mut has_else = false;
        let fact_mark = self.mark_facts();
        self.take_token();
        loop {
            self.add_facts(&otherwise_facts);
            let mut branch_facts = otherwise_facts.clone();
            if !has_else {
                let condition_facts = self.parse_condition()?;
                branch_facts = join_facts(&branch_facts, &condition_facts.true_facts);
                otherwise_facts = join_facts(&otherwise_facts, &condition_facts.false_facts);
            }
            // As `else if` goes on to a statement, only the first `:` tells.
            let is_list = self.is_next(own(b':'));
            if *has_end_word.get_or_insert(is_list) != is_list {
                return Err(self.create_unexpected_fault());
            }
            let body_facts = if is_list {
                self.take_token();
                self.parse_guarded_list(&branch_facts)?
            } else {
                self.parse_guarded_statement(&branch_facts)?
            };
            after_facts = merge_facts(&after_facts, &join_facts(&branch_facts, &body_facts));
            self.restore_facts(fact_mark);
            if has_else {
                break;
            }
            if self.take_if(TokenKind::ElseifWord) {
                continue;
            }
            if !self.take_if(TokenKind::ElseWord) {
                after_facts = merge_facts(&after_facts, &otherwise_facts);
                break;
            }
            has_else = true;
        }
        if has_end_word == Some(true) {
            self.expect_kind(TokenKind::EndifWord)?;
            self.expect_character(b';')?;
        }
        Ok(after_facts)
    }

    fn parse_for_expressions(&mut self, end_character: u8) -> SiteResult<ConditionFacts> {
        let mut last_facts = ConditionFacts::default();
        if !self.is_next(own(end_character)) {
            loop {
                self.take_if(TokenKind::VoidCast);
                last_facts = self.parse_whole_expression()?.take_facts();
                if !self.take_if(own(b',')) {
                    break;
                }
            }
        }
        self.expect_character(end_character)?;
        Ok(last_facts)
    }

    fn parse_foreach_statement(&mut self) -> SiteResult<()> {
        self.take_token();
        self.expect_character(b'(')?;
        self.parse_whole_expression()?;
        self.expect_kind(TokenKind::AsWord)?;
        self.parse_foreach_variable()?;
        if self.take_if(TokenKind::DoubleArrow) {
            self.parse_foreach_variable()?;
        }
        self.expect_character(b')')?;
        self.parse_loop_body(&[], TokenKind::EndforeachWord)
    }

    fn parse_foreach_variable(&mut self) -> SiteResult<()> {
        match self.peek_kind() {
            TokenKind::ListWord => {
                self.take_token();
                self.expect_character(b'(')?;
                self.parse_array_items(b')')
            }
            TokenKind::OwnCharacter(b'[') => {
                // `[$a][0]` is a place too, but nobody writes it.
                self.take_token();
                self.parse_array_items(b']')
            }
            token_kind => {
                if is_ampersand(token_kind) {
                    self.take_token();
                }
                self.parse_variable_place()
            }
        }
    }

    fn parse_switch_statement(&mut self) -> SiteResult<()> {
        self.take_token();
        self.parse_condition()?;
        let has_end_word = self.take_if(own(b':'));
        if !has_end_word {
            self.expect_character(b'{')?;
        }
        self.take_if(own(b';'));
        loop {
            if self.take_if(TokenKind::CaseWord) {
                self.parse_whole_expression()?;
            } else if !self.take_if(TokenKind::DefaultWord) {
                break;
            }
            if !self.take_if(own(b':')) {
                self.expect_character(b';')?;
            }
            self.parse_statement_list(StatementPlace::InsideBlock)?;
        }
        if has_end_word {
            self.expect_kind(TokenKind::EndswitchWord)?;
            self.expect_character(b';')?;
        } else {
            self.expect_character(b'}')?;
        }
        Ok(())
    }

    fn parse_try_statement(&mut self) -> SiteResult<StatementFacts> {
        self.take_token();
        let mut after_facts = self.parse_block(StatementPlace::InsideBlock)?;
        while self.take_if(TokenKind::CatchWord) {
            self.expect_character(b'(')?;
            loop {
                self.parse_class_word()?;
                if !self.take_if(own(b'|')) {
                    break;
                }
            }
            self.take_if(TokenKind::VariableName);
            self.expect_character(b')')?;
            let catch_facts = self.parse_block(StatementPlace::InsideBlock)?;
            after_facts = merge_facts(&after_facts, &catch_facts);
        }
        if self.take_if(TokenKind::FinallyWord) {
            let finally_facts = self.parse_block(StatementPlace::InsideBlock)?;
            after_facts = join_facts(&after_facts, &finally_facts);
        }
        Ok(after_facts)
    }

    /// The constants of `const` (declared) or of `declare` (its settings).
    fn parse_constant_list(&mut self, is_declared: bool) -> SiteResult<()> {
        loop {
            let name_token = self.expect_kind(TokenKind::PlainName)?;
            if is_declared {
                let full_name = self.add_namespace(self.read_token_text(name_token));
                self.note_declared_name(PhpNameKind::ConstantName, &full_name);
            }
            self.expect_character(b'=')?;
            self.parse_whole_expression()?;
            if !self.take_if(own(b',')) {
                return Ok(());
            }
        }
    }

    fn parse_namespace_statement(&mut self) -> SiteResult<()> {
        self.take_token();
        self.namespace_name.clear();
        self.class_alias_map.clear();
        self.function_alias_map.clear();
        self.constant_alias_map.clear();
        let mut has_name = false;
        let name_kind = self.peek_kind();
        if name_kind == TokenKind::QualifiedName || is_identifier(name_kind) {
            let name_token = self.take_token();
            self.namespace_name = self.read_token_text(name_token).to_vec();
            has_name = true;
        }
        if has_name && self.take_if(own(b';')) {
            return Ok(());
        }
        self.parse_block(StatementPlace::OutsideBlocks)?;
        self.namespace_name.clear();
        self.class_alias_map.clear();
        self.function_alias_map.clear();
        self.constant_alias_map.clear();
        Ok(())
    }

    fn parse_use_statement(&mut self) -> SiteResult<()> {
        self.take_token();
        let name_kind = self.take_use_kind();
        loop {
            let name_token = self.take_import_name(true)?;
            let name_text = self.read_token_text(name_token);
            let full_name = name_text.strip_prefix(b"\\").unwrap_or(name_text);
            if self.take_if(TokenKind::NamespaceSeparator) {
                self.expect_character(b'{')?;
                self.parse_use_group(full_name, name_kind)?;
                break;
            }
            self.note_import(
                name_kind.unwrap_or(PhpNameKind::ClassName),
                full_name.to_vec(),
            )?;
            if !self.take_if(own(b',')) {
                break;
            }
        }
        self.expect_character(b';')?;
        Ok(())
    }

    /// `use A\{B, C as D, function e};`, from after its `{`.
    fn parse_use_group(
        &mut self,
        group_name: &[u8],
        group_kind: Option<PhpNameKind>,
    ) -> SiteResult<()> {
        loop {
            let name_kind = match group_kind {
                Some(name_kind) => name_kind,
                None => self.take_use_kind().unwrap_or(PhpNameKind::ClassName),
            };
            let name_token = self.take_import_name(false)?;
            let full_name = [group_name, b"\\", self.read_token_text(name_token)].concat();
            self.note_import(name_kind, full_name)?;
            if !self.take_if(own(b',')) || self.is_next(own(b'}')) {
                break;
            }
        }
        self.expect_character(b'}')?;
        Ok(())
    }

    /// `function` or `const` after `use`.
    fn take_use_kind(&mut self) -> Option<PhpNameKind> {
        if self.take_if(TokenKind::FunctionWord) {
            Some(PhpNameKind::FunctionName)
        } else if self.take_if(TokenKind::ConstWord) {
            Some(PhpNameKind::ConstantName)
        } else {
            None
        }
    }

    fn take_import_name(&mut self, takes_full_name: bool) -> SiteResult<SiteToken> {
        match self.peek_kind() {
            TokenKind::PlainName | TokenKind::QualifiedName => Ok(self.take_token()),
            TokenKind::FullName if takes_full_name => Ok(self.take_token()),
            _ => Err(self.create_unexpected_fault()),
        }
    }

    /// What `use` brings, with the `as` after it.
    fn note_import(&mut self, name_kind: PhpNameKind, full_name: Vec<u8>) -> SiteResult<()> {
        let alias_name = if self.take_if(TokenKind::AsWord) {
            let alias_token = self.expect_kind(TokenKind::PlainName)?;
            self.read_token_text(alias_token).to_vec()
        } else {
            let last_start = full_name
                .iter()
                .rposition(|&name_byte| name_byte == b'\\')
                .map_or(0, |last_mark| last_mark + 1);
            full_name[last_start..].to_vec()
        };
        match name_kind {
            PhpNameKind::FunctionName => self
                .function_alias_map
                .insert(alias_name.to_ascii_lowercase(), full_name),
            PhpNameKind::ConstantName => self.constant_alias_map.insert(alias_name, full_name),
            _ => self
                .class_alias_map
                .insert(alias_name.to_ascii_lowercase(), full_name),
        };
        Ok(())
    }
}

/// Functions and classes.
impl SiteReader<'_, '_> {
    /// Whether a function or a class is declared here.
    fn is_declaration_next(&mut self) -> bool {
        use TokenKind::*;
        match self.peek_kind() {
            ClassWord | TraitWord | InterfaceWord | EnumWord | AbstractWord | FinalWord => true,
            ReadonlyWord => self.peek_kind_at(1) != own(b'('),
            FunctionWord => {
                let name_distance = if is_ampersand(self.peek_kind_at(1)) {
                    2
                } else {
                    1
                };
                matches!(self.peek_kind_at(name_distance), PlainName | ReadonlyWord)
            }
            _ => false,
        }
    }

    fn is_closure_next(&mut self) -> bool {
        let is_static = self.is_next(TokenKind::StaticWord);
        matches!(
            self.peek_kind_at(usize::from(is_static)),
            TokenKind::FunctionWord | TokenKind::FnWord
        )
    }

    fn parse_declaration(&mut self, place: StatementPlace) -> SiteResult<()> {
        let fact_mark = self.mark_facts();
        // Outside every block, a function is there before the first line
        // of the file runs: no check before it says anything of it.
        let is_hoisted = place != StatementPlace::InsideBlock;
        if self.is_next(TokenKind::FunctionWord) {
            if is_hoisted {
                self.forget_facts();
            }
            self.take_token();
            if is_ampersand(self.peek_kind()) {
                self.take_token();
            }
            let name_token = self.take_token();
            let full_name = self.add_namespace(self.read_token_text(name_token));
            self.note_declared_name(PhpNameKind::FunctionName, &full_name);
            self.parse_parameters()?;
            self.parse_return_type()?;
            self.parse_block(StatementPlace::InsideBlock)?;
        } else {
            self.parse_class_declaration(is_hoisted)?;
        }
        self.restore_facts(fact_mark);
        Ok(())
    }

    /// A class, an interface, a trait or an enum.
    fn parse_class_declaration(&mut self, is_hoisted: bool) -> SiteResult<()> {
        let mut has_modifier = false;
        while is_class_modifier(self.peek_kind()) {
            self.take_token();
            has_modifier = true;
        }
        let class_kind = self.peek_kind();
        let is_class_kind = match class_kind {
            TokenKind::ClassWord => true,
            TokenKind::TraitWord | TokenKind::InterfaceWord | TokenKind::EnumWord => !has_modifier,
            _ => false,
        };
        if !is_class_kind {
            return Err(self.create_unexpected_fault());
        }
        self.take_token();
        let name_token = self.expect_kind(TokenKind::PlainName)?;
        let full_name = self.add_namespace(self.read_token_text(name_token));
        if class_kind == TokenKind::EnumWord && self.take_if(own(b':')) {
            self.parse_type()?;
        }
        let has_checked_parent = self.parse_class_parents(class_kind)?;
        // PHP declares a class outside every block before the file runs
        // too, when what it extends is there. When a check is about that,
        // the check decides; else the class is there without it.
        if is_hoisted && !has_checked_parent {
            self.forget_facts();
        }
        self.note_declared_name(PhpNameKind::ClassName, &full_name);
        self.parse_class_body()
    }

    /// `extends` and `implements`; gives whether one of the names is
    /// behind a check.
    fn parse_class_parents(&mut self, class_kind: TokenKind) -> SiteResult<bool> {
        let mut has_checked_parent = false;
        for (parent_word, takes_list) in [
            (
                TokenKind::ExtendsWord,
                class_kind == TokenKind::InterfaceWord,
            ),
            (TokenKind::ImplementsWord, true),
        ] {
            let is_allowed = match class_kind {
                TokenKind::ClassWord => true,
                TokenKind::InterfaceWord => parent_word == TokenKind::ExtendsWord,
                TokenKind::EnumWord => parent_word == TokenKind::ImplementsWord,
                _ => false,
            };
            if !is_allowed || !self.take_if(parent_word) {
                continue;
            }
            loop {
                if let Some(class_name) = self.parse_class_word()?
                    && let Some(name_number) = self
                        .name_catalogue
                        .find_name(PhpNameKind::ClassName, &class_name)
                {
                    has_checked_parent |= self.is_name_checked(name_number);
                }
                if !takes_list || !self.take_if(own(b',')) {
                    break;
                }
            }
        }
        Ok(has_checked_parent)
    }

    /// The name of a class, which this uses.
    fn parse_class_word(&mut self) -> SiteResult<Option<Vec<u8>>> {
        let token_kind = self.peek_kind();
        if !is_name_kind(token_kind) && token_kind != TokenKind::StaticWord {
            return Err(self.create_unexpected_fault());
        }
        let name_token = self.take_token();
        Ok(self.note_class_use(name_token))
    }

    fn parse_class_words(&mut self) -> SiteResult<()> {
        loop {
            self.parse_class_word()?;
            if !self.take_if(own(b',')) {
                return Ok(());
            }
        }
    }

    fn parse_class_body(&mut self) -> SiteResult<()> {
        self.expect_character(b'{')?;
        while !self.take_if(own(b'}')) {
            if self.take_if(TokenKind::UseWord) {
                self.parse_class_words()?;
                self.parse_trait_rules()?;
                continue;
            }
            self.parse_attributes()?;
            self.parse_class_member()?;
        }
        Ok(())
    }

    fn parse_class_member(&mut self) -> SiteResult<()> {
        use TokenKind::*;
        if self.take_if(CaseWord) {
            self.expect_identifier()?;
            self.parse_default_value()?;
            self.expect_character(b';')?;
            return Ok(());
        }
        let has_var_word = self.take_if(VarWord);
        let mut has_modifier = has_var_word;
        while !has_var_word && is_member_modifier(self.peek_kind()) {
            self.take_token();
            has_modifier = true;
        }
        match self.peek_kind() {
            ConstWord if !has_var_word => {
                self.take_token();
                if !(is_identifier(self.peek_kind()) && self.peek_kind_at(1) == own(b'=')) {
                    self.parse_type()?;
                }
                loop {
                    self.expect_identifier()?;
                    self.expect_character(b'=')?;
                    self.parse_whole_expression()?;
                    if !self.take_if(own(b',')) {
                        break;
                    }
                }
                self.expect_character(b';')?;
            }
            FunctionWord if !has_var_word => {
                self.take_token();
                if is_ampersand(self.peek_kind()) {
                    self.take_token();
                }
                self.expect_identifier()?;
                self.parse_parameters()?;
                self.parse_return_type()?;
                if !self.take_if(own(b';')) {
                    self.parse_block(StatementPlace::InsideBlock)?;
                }
            }
            _ if has_modifier => {
                if !self.is_next(VariableName) {
                    self.parse_type()?;
                }
                self.expect_kind(VariableName)?;
                self.parse_default_value()?;
                if self.is_next(own(b'{')) {
                    return self.parse_property_hooks();
                }
                while self.take_if(own(b',')) {
                    self.expect_kind(VariableName)?;
                    self.parse_default_value()?;
                }
                self.expect_character(b';')?;
            }
            _ => return Err(self.create_unexpected_fault()),
        }
        Ok(())
    }

    /// `{ get => ...; set { ... } }` after a property.
    fn parse_property_hooks(&mut self) -> SiteResult<()> {
        self.expect_character(b'{')?;
        while !self.take_if(own(b'}')) {
            self.parse_attributes()?;
            while is_member_modifier(self.peek_kind()) {
                self.take_token();
            }
            if is_ampersand(self.peek_kind()) {
                self.take_token();
            }
            self.expect_kind(TokenKind::PlainName)?;
            if self.is_next(own(b'(')) {
                self.parse_parameters()?;
            }
            if self.take_if(TokenKind::DoubleArrow) {
                self.parse_whole_expression()?;
                self.expect_character(b';')?;
            } else if !self.take_if(own(b';')) {
                self.parse_block(StatementPlace::InsideBlock)?;
            }
        }
        Ok(())
    }

    /// `;`, or `{ A::b insteadof C; d as protected e; }`, after the traits
    /// of a class.
    fn parse_trait_rules(&mut self) -> SiteResult<()> {
        if self.take_if(own(b';')) {
            return Ok(());
        }
        self.expect_character(b'{')?;
        while !self.take_if(own(b'}')) {
            let has_class_name = self.peek_kind_at(1) == TokenKind::DoubleColon;
            if has_class_name {
                self.parse_class_word()?;
                self.take_token();
            }
            self.expect_identifier()?;
            if has_class_name && self.take_if(TokenKind::InsteadofWord) {
                self.parse_class_words()?;
            } else {
                self.expect_kind(TokenKind::AsWord)?;
                let has_modifier = is_member_modifier(self.peek_kind());
                if has_modifier {
                    self.take_token();
                }
                if !(has_modifier && self.is_next(own(b';'))) {
                    self.expect_identifier()?;
                }
            }
            self.expect_character(b';')?;
        }
        Ok(())
    }

    fn expect_identifier(&mut self) -> SiteResult<SiteToken> {
        if is_identifier(self.peek_kind()) {
            Ok(self.take_token())
        } else {
            Err(self.create_unexpected_fault())
        }
    }

    /// `= value`, if there is one.
    fn parse_default_value(&mut self) -> SiteResult<()> {
        if self.take_if(own(b'=')) {
            self.parse_whole_expression()?;
        }
        Ok(())
    }

    /// `#[Name(arguments), ...]`, as many as there are.
    fn parse_attributes(&mut self) -> SiteResult<()> {
        while self.take_if(TokenKind::AttributeOpen) {
            loop {
                self.parse_class_word()?;
                if self.is_next(own(b'(')) {
                    self.parse_arguments()?;
                }
                if !self.take_if(own(b',')) || self.is_next(own(b']')) {
                    break;
                }
            }
            self.expect_character(b']')?;
        }
        Ok(())
    }

    fn parse_parameters(&mut self) -> SiteResult<()> {
        self.expect_character(b'(')?;
        while !self.take_if(own(b')')) {
            self.parse_attributes()?;
            while is_member_modifier(self.peek_kind()) {
                self.take_token();
            }
            let is_named = matches!(
                self.peek_kind(),
                TokenKind::VariableName
                    | TokenKind::AmpersandBeforeVariable
                    | TokenKind::EllipsisMark
            );
            if !is_named {
                self.parse_type()?;
            }
            self.take_if(TokenKind::AmpersandBeforeVariable);
            self.take_if(TokenKind::EllipsisMark);
            self.expect_kind(TokenKind::VariableName)?;
            self.parse_default_value()?;
            if self.is_next(own(b'{')) {
                self.parse_property_hooks()?;
            }
            if !self.take_if(own(b',')) {
                self.expect_character(b')')?;
                break;
            }
        }
        Ok(())
    }

    fn parse_return_type(&mut self) -> SiteResult<()> {
        if self.take_if(own(b':')) {
            self.parse_type()?;
        }
        Ok(())
    }

    /// `A`, `?A`, `A|B`, `A&B`, `(A&B)|null`.
    fn parse_type(&mut self) -> SiteResult<()> {
        if self.take_if(own(b'?')) {
            return self.parse_single_type();
        }
        let has_brackets = self.is_next(own(b'('));
        self.parse_type_element()?;
        if !has_brackets && self.is_next(TokenKind::AmpersandAlone) {
            while self.take_if(TokenKind::AmpersandAlone) {
                self.parse_single_type()?;
            }
            return Ok(());
        }
        if has_brackets && !self.is_next(own(b'|')) {
            return Err(self.create_unexpected_fault());
        }
        while self.take_if(own(b'|')) {
            self.parse_type_element()?;
        }
        Ok(())
    }

    fn parse_type_element(&mut self) -> SiteResult<()> {
        if !self.take_if(own(b'(')) {
            return self.parse_single_type();
        }
        self.parse_single_type()?;
        self.expect_kind(TokenKind::AmpersandAlone)?;
        self.parse_single_type()?;
        while self.take_if(TokenKind::AmpersandAlone) {
            self.parse_single_type()?;
        }
        self.expect_character(b')')?;
        Ok(())
    }

    fn parse_single_type(&mut self) -> SiteResult<()> {
        if matches!(
            self.peek_kind(),
            TokenKind::ArrayWord | TokenKind::CallableWord
        ) {
            self.take_token();
            return Ok(());
        }
        // `int`, `mixed` and the others are no names of the catalogue.
        self.parse_class_word()?;
        Ok(())
    }

    /// `function (...) use (...) { ... }` or `fn (...) => ...`.
    fn parse_closure(&mut self) -> SiteResult<ExpressionView> {
        self.take_if(TokenKind::StaticWord);
        let is_short = self.take_token().token_kind == TokenKind::FnWord;
        if is_ampersand(self.peek_kind()) {
            self.take_token();
        }
        self.parse_parameters()?;
        if is_short {
            self.parse_return_type()?;
            self.expect_kind(TokenKind::DoubleArrow)?;
            self.parse_whole_expression()?;
            return Ok(ExpressionView::default());
        }
        if self.take_if(TokenKind::UseWord) {
            self.expect_character(b'(')?;
            loop {
                if is_ampersand(self.peek_kind()) {
                    self.take_token();
                }
                self.expect_kind(TokenKind::VariableName)?;
                if !self.take_if(own(b',')) || self.is_next(own(b')')) {
                    break;
                }
            }
            self.expect_character(b')')?;
        }
        self.parse_return_type()?;
        self.parse_block(StatementPlace::InsideBlock)?;
        Ok(ExpressionView::default())
    }
}

/// What a call is given, as far as a check needs it.
#[derive(Debug, Default)]
struct ArgumentViews {
    /// The first three.
    fixed_values: [FixedValue; 3],
    first_offset: usize,
}

/// Expressions.
impl SiteReader<'_, '_> {
    fn parse_whole_expression(&mut self) -> SiteResult<ExpressionView> {
        self.parse_expression(binding_level::ANY_OPERATOR)
    }

    /// An expression with the operators that bind as tight as
    /// `least_level`, or tighter.
    fn parse_expression(&mut self, least_level: u8) -> SiteResult<ExpressionView> {
        self.enter_nesting()?;
        let mut expression_view = self.parse_operand()?;
        while let Some((left_level, right_level)) = find_binary_level(self.peek_kind()) {
            if left_level < least_level {
                break;
            }
            expression_view = self.parse_operator(expression_view, right_level)?;
            // `$a == $b == $c` is an error in PHP, as `$a < $b < $c`.
            if matches!(
                left_level,
                binding_level::EQUAL_MARK | binding_level::COMPARE_MARK
            ) && find_binary_level(self.peek_kind())
                .is_some_and(|(next_level, _)| next_level == left_level)
            {
                return Err(self.create_unexpected_fault());
            }
        }
        self.leave_nesting();
        Ok(expression_view)
    }

    /// An expression that runs only where the facts hold.
    fn parse_guarded_expression(
        &mut self,
        guard_facts: &[KnownFact],
        least_level: u8,
    ) -> SiteResult<ExpressionView> {
        let fact_mark = self.mark_facts();
        self.add_facts(guard_facts);
        let expression_view = self.parse_expression(least_level)?;
        self.restore_facts(fact_mark);
        Ok(expression_view)
    }

    /// The operator that comes next, and its right side.
    fn parse_operator(
        &mut self,
        mut left_view: ExpressionView,
        right_level: u8,
    ) -> SiteResult<ExpressionView> {
        use TokenKind::*;
        let operator_kind = self.take_token().token_kind;
        match operator_kind {
            BooleanAnd | LogicalAnd => {
                let left_facts = left_view.take_facts();
                let right_facts = self
                    .parse_guarded_expression(&left_facts.true_facts, right_level)?
                    .take_facts();
                Ok(ExpressionView::create_condition(ConditionFacts {
                    true_facts: join_facts(&left_facts.true_facts, &right_facts.true_facts),
                    false_facts: merge_facts(
                        &left_facts.false_facts,
                        &join_facts(&left_facts.true_facts, &right_facts.false_facts),
                    ),
                }))
            }
            BooleanOr | LogicalOr => {
                let left_facts = left_view.take_facts();
                let right_facts = self
                    .parse_guarded_expression(&left_facts.false_facts, right_level)?
                    .take_facts();
                Ok(ExpressionView::create_condition(ConditionFacts {
                    true_facts: merge_facts(
                        &left_facts.true_facts,
                        &join_facts(&left_facts.false_facts, &right_facts.true_facts),
                    ),
                    false_facts: join_facts(&left_facts.false_facts, &right_facts.false_facts),
                }))
            }
            OwnCharacter(b'?') => self.parse_ternary_rest(left_view.take_facts(), right_level),
            InstanceofWord => {
                self.parse_class_reference()?;
                Ok(ExpressionView::default())
            }
            EqualMark | IdenticalMark | NotEqual | NotIdentical => {
                let right_view = self.parse_expression(right_level)?;
                let is_equal = matches!(operator_kind, EqualMark | IdenticalMark);
                let condition_facts = compare_views(left_view, right_view, operator_kind);
                Ok(ExpressionView::create_condition(if is_equal {
                    condition_facts
                } else {
                    condition_facts.swap_sides()
                }))
            }
            OwnCharacter(b'<' | b'>') | SmallerOrEqual | GreaterOrEqual => {
                let right_view = self.parse_expression(right_level)?;
                Ok(ExpressionView::create_condition(compare_views(
                    left_view,
                    right_view,
                    operator_kind,
                )))
            }
            OwnCharacter(b'.') => {
                let right_view = self.parse_expression(right_level)?;
                Ok(ExpressionView {
                    is_fixed_path: left_view.is_fixed_path && right_view.is_fixed_path,
                    ..ExpressionView::default()
                })
            }
            _ => {
                self.parse_expression(right_level)?;
                Ok(ExpressionView::default())
            }
        }
    }

    /// `condition ? value : value` and `value ?: value`, from after the
    /// `?`.
    fn parse_ternary_rest(
        &mut self,
        condition_facts: ConditionFacts,
        right_level: u8,
    ) -> SiteResult<ExpressionView> {
        let middle_facts = if self.is_next(own(b':')) {
            // The condition's own value: it is true.
            ConditionFacts::create_fixed(true)
        } else {
            self.parse_guarded_expression(&condition_facts.true_facts, binding_level::ANY_OPERATOR)?
                .take_facts()
        };
        self.expect_character(b':')?;
        let last_facts = self
            .parse_guarded_expression(&condition_facts.false_facts, right_level)?
            .take_facts();
        let merge_sides = |middle_side: &[KnownFact], last_side: &[KnownFact]| {
            merge_facts(
                &join_facts(&condition_facts.true_facts, middle_side),
                &join_facts(&condition_facts.false_facts, last_side),
            )
        };
        Ok(ExpressionView::create_condition(ConditionFacts {
            true_facts: merge_sides(&middle_facts.true_facts, &last_facts.true_facts),
            false_facts: merge_sides(&middle_facts.false_facts, &last_facts.false_facts),
        }))
    }

    /// A value, with the operators before it and what follows it: calls,
    /// members, `= value`.
    fn parse_operand(&mut self) -> SiteResult<ExpressionView> {
        use TokenKind::*;
        let token_kind = self.peek_kind();
        let operand_level = match token_kind {
            OwnCharacter(b'!') => {
                self.take_token();
                let condition_facts = self
                    .parse_expression(binding_level::INSTANCEOF_WORD)?
                    .take_facts();
                return Ok(ExpressionView::create_condition(
                    condition_facts.swap_sides(),
                ));
            }
            OwnCharacter(b'@') | BoolCast => {
                self.take_token();
                let condition_facts = self
                    .parse_expression(binding_level::POWER_MARK)?
                    .take_facts();
                return Ok(ExpressionView::create_condition(condition_facts));
            }
            OwnCharacter(b'+' | b'-' | b'~')
            | IntCast
            | DoubleCast
            | StringCast
            | ArrayCast
            | ObjectCast
            | UnsetCast => binding_level::POWER_MARK,
            PrintWord => binding_level::AFTER_PRINT + 1,
            YieldFrom => binding_level::AFTER_YIELD_FROM + 1,
            IncludeWord | IncludeOnceWord | RequireWord | RequireOnceWord => {
                let include_token = self.take_token();
                let path_view = self.parse_expression(binding_level::LOGICAL_OR)?;
                if !path_view.is_fixed_path {
                    self.note_mode_use(ModeUse::WorkedOutPath, include_token.start_offset);
                }
                return Ok(ExpressionView::default());
            }
            ThrowWord => {
                self.take_token();
                self.parse_whole_expression()?;
                return Ok(create_leaving_view());
            }
            YieldWord => {
                self.take_token();
                if !is_expression_end(self.peek_kind()) {
                    self.parse_expression(binding_level::AFTER_YIELD + 1)?;
                    if self.take_if(DoubleArrow) {
                        self.parse_expression(binding_level::AFTER_YIELD + 1)?;
                    }
                }
                return Ok(ExpressionView::default());
            }
            IncreaseMark | DecreaseMark => {
                self.take_token();
                self.parse_variable_place()?;
                return Ok(ExpressionView::default());
            }
            CloneWord => return self.parse_clone_operand(),
            _ => {
                let primary_view = self.parse_primary()?;
                return self.parse_operand_rest(primary_view);
            }
        };
        self.take_token();
        self.parse_expression(operand_level)?;
        Ok(ExpressionView::default())
    }

    /// `clone $a`, or `clone($a, [...])`.
    fn parse_clone_operand(&mut self) -> SiteResult<ExpressionView> {
        self.take_token();
        if !self.is_next(own(b'(')) {
            self.parse_expression(binding_level::NO_OPERATOR)?;
            return Ok(ExpressionView::default());
        }
        self.take_token();
        let is_argument_list = matches!(
            self.peek_kind(),
            TokenKind::OwnCharacter(b')') | TokenKind::EllipsisMark
        ) || self.is_named_argument_next();
        if !is_argument_list {
            self.parse_whole_expression()?;
            if !self.take_if(own(b',')) {
                self.expect_character(b')')?;
                self.parse_operand_rest(ExpressionView::create_view(OperandKind::OpenValue))?;
                return Ok(ExpressionView::default());
            }
        }
        self.parse_argument_rest()?;
        Ok(ExpressionView::default())
    }

    /// What follows a value: its members and calls, then `= value`, `++`.
    fn parse_operand_rest(&mut self, first_view: ExpressionView) -> SiteResult<ExpressionView> {
        let expression_view = self.parse_members(first_view)?;
        if expression_view.operand_kind != OperandKind::VariablePlace {
            return Ok(expression_view);
        }
        let token_kind = self.peek_kind();
        if token_kind == own(b'=') {
            self.take_token();
            if is_ampersand(self.peek_kind()) {
                self.take_token();
                self.parse_variable_place()?;
                return Ok(ExpressionView::default());
            }
            let condition_facts = self
                .parse_expression(binding_level::TERNARY_MARK)?
                .take_facts();
            return Ok(ExpressionView::create_condition(condition_facts));
        }
        if is_operator_equal(token_kind) {
            self.take_token();
            self.parse_expression(binding_level::TERNARY_MARK)?;
            return Ok(ExpressionView::default());
        }
        if matches!(
            token_kind,
            TokenKind::IncreaseMark | TokenKind::DecreaseMark
        ) {
            self.take_token();
            return Ok(ExpressionView::default());
        }
        Ok(expression_view)
    }

    /// Something that can be given a value (`variable`).
    fn parse_variable_place(&mut self) -> SiteResult<()> {
        let primary_view = self.parse_primary()?;
        let expression_view = self.parse_members(primary_view)?;
        if expression_view.operand_kind == OperandKind::VariablePlace {
            Ok(())
        } else {
            Err(self.create_unexpected_fault())
        }
    }

    /// `[...]`, `->name`, `::name` and `(...)` after a value.
    fn parse_members(&mut self, mut expression_view: ExpressionView) -> SiteResult<ExpressionView> {
        use TokenKind::*;
        loop {
            let operand_kind = expression_view.operand_kind;
            if operand_kind == OperandKind::PlainValue {
                return Ok(expression_view);
            }
            let is_named_constant = operand_kind == OperandKind::NamedConstant;
            let next_kind = match self.peek_kind() {
                OwnCharacter(b'[') => {
                    self.take_token();
                    if !self.is_next(own(b']')) {
                        self.parse_whole_expression()?;
                    }
                    self.expect_character(b']')?;
                    OperandKind::VariablePlace
                }
                ObjectArrow | NullsafeArrow => {
                    self.take_token();
                    self.parse_property_name()?;
                    OperandKind::VariablePlace
                }
                DoubleColon if !is_named_constant => {
                    self.take_token();
                    self.parse_class_member_name()?
                }
                OwnCharacter(b'(') if !is_named_constant => {
                    self.parse_arguments()?;
                    OperandKind::VariablePlace
                }
                _ => return Ok(expression_view),
            };
            expression_view = ExpressionView::create_view(next_kind);
        }
    }

    /// The name after `->`.
    fn parse_property_name(&mut self) -> SiteResult<()> {
        if self.take_if(TokenKind::PlainName) {
            return Ok(());
        }
        if self.is_next(own(b'{')) {
            return self.parse_braced_expression();
        }
        self.parse_simple_variable(0)
    }

    /// What comes after `X::`.
    fn parse_class_member_name(&mut self) -> SiteResult<OperandKind> {
        let token_kind = self.peek_kind();
        if is_identifier(token_kind) {
            self.take_token();
            return Ok(OperandKind::ClassConstant);
        }
        if token_kind == own(b'{') {
            self.parse_braced_expression()?;
            return Ok(OperandKind::ClassConstant);
        }
        // `X::$name` is a property of that name: only `X::$$name` with one
        // more `$` looks for a variable by its name.
        self.parse_simple_variable(1)?;
        Ok(OperandKind::VariablePlace)
    }

    /// `{expression}`.
    fn parse_braced_expression(&mut self) -> SiteResult<()> {
        self.expect_character(b'{')?;
        self.parse_whole_expression()?;
        self.expect_character(b'}')?;
        Ok(())
    }

    /// `$name`, `$$name` or `${expression}`; `allowed_marks` is how many
    /// `$` before the name look for no variable by its name.
    fn parse_simple_variable(&mut self, allowed_marks: usize) -> SiteResult<()> {
        let mut mark_count = 0;
        while self.is_next(own(b'$')) {
            let mark_token = self.take_token();
            mark_count += 1;
            if mark_count > allowed_marks {
                self.note_mode_use(ModeUse::VariableByName, mark_token.start_offset);
            }
            if self.is_next(own(b'{')) {
                return self.parse_braced_expression();
            }
        }
        self.expect_kind(TokenKind::VariableName)?;
        Ok(())
    }

    /// A value alone, before what follows it.
    fn parse_primary(&mut self) -> SiteResult<ExpressionView> {
        use TokenKind::*;
        let token_kind = self.peek_kind();
        match token_kind {
            VariableName => {
                self.take_token();
                Ok(ExpressionView::create_view(OperandKind::VariablePlace))
            }
            OwnCharacter(b'$') => {
                self.parse_simple_variable(0)?;
                Ok(ExpressionView::create_view(OperandKind::VariablePlace))
            }
            PlainName | QualifiedName | FullName | RelativeName => self.parse_named_operand(),
            ConstantString => {
                let string_token = self.take_token();
                Ok(ExpressionView {
                    operand_kind: OperandKind::OpenValue,
                    fixed_value: FixedValue::FixedText(
                        string_token.start_offset,
                        string_token.end_offset,
                    ),
                    is_fixed_path: true,
                    condition_facts: None,
                })
            }
            WholeNumber => {
                let number_token = self.take_token();
                Ok(ExpressionView {
                    fixed_value: read_whole_number(self.read_token_text(number_token)),
                    ..ExpressionView::default()
                })
            }
            FloatNumber => {
                self.take_token();
                Ok(ExpressionView::default())
            }
            OwnCharacter(b'(') => {
                self.take_token();
                let inner_view = self.parse_whole_expression()?;
                self.expect_character(b')')?;
                Ok(ExpressionView {
                    operand_kind: OperandKind::OpenValue,
                    ..inner_view
                })
            }
            OwnCharacter(b'[') => {
                self.take_token();
                self.parse_array_items(b']')?;
                if self.take_if(own(b'=')) {
                    self.parse_expression(binding_level::TERNARY_MARK)?;
                    return Ok(ExpressionView::default());
                }
                Ok(ExpressionView::create_view(OperandKind::OpenValue))
            }
            ArrayWord => {
                self.take_token();
                self.expect_character(b'(')?;
                self.parse_array_items(b')')?;
                Ok(ExpressionView::create_view(OperandKind::OpenValue))
            }
            ListWord => {
                self.take_token();
                self.expect_character(b'(')?;
                self.parse_array_items(b')')?;
                // Alone, it is a part of another list.
                if !matches!(self.peek_kind(), OwnCharacter(b',' | b')' | b']')) {
                    self.expect_character(b'=')?;
                    self.parse_expression(binding_level::TERNARY_MARK)?;
                }
                Ok(ExpressionView::default())
            }
            OwnCharacter(b'"') => {
                self.take_token();
                self.parse_string_parts()?;
                self.expect_character(b'"')?;
                Ok(ExpressionView::create_view(OperandKind::OpenValue))
            }
            OwnCharacter(b'`') => {
                // It calls `shell_exec`.
                let quote_token = self.take_token();
                if let Some(name_number) = self
                    .name_catalogue
                    .find_name(PhpNameKind::FunctionName, b"shell_exec")
                {
                    self.note_name_use(name_number, None, quote_token.start_offset);
                }
                self.parse_string_parts()?;
                self.expect_character(b'`')?;
                Ok(ExpressionView::default())
            }
            HeredocStart => {
                self.take_token();
                self.parse_string_parts()?;
                self.expect_kind(HeredocEnd)?;
                Ok(ExpressionView::default())
            }
            DirectoryConstant | FileConstant => {
                self.take_token();
                Ok(ExpressionView {
                    operand_kind: OperandKind::NamedConstant,
                    is_fixed_path: true,
                    ..ExpressionView::default()
                })
            }
            LineConstant | TraitConstant | MethodConstant | FunctionConstant | PropertyConstant
            | NamespaceConstant | ClassConstant => {
                self.take_token();
                Ok(ExpressionView::create_view(OperandKind::NamedConstant))
            }
            NewWord => self.parse_new_operand(),
            MatchWord => self.parse_match_operand(),
            IssetWord => {
                self.take_token();
                self.expect_character(b'(')?;
                loop {
                    self.parse_whole_expression()?;
                    if !self.take_if(own(b',')) || self.is_next(own(b')')) {
                        break;
                    }
                }
                self.expect_character(b')')?;
                Ok(ExpressionView::default())
            }
            EmptyWord | EvalWord => {
                let word_token = self.take_token();
                if token_kind == EvalWord {
                    self.note_mode_use(ModeUse::EvalCode, word_token.start_offset);
                }
                self.parse_condition()?;
                Ok(ExpressionView::default())
            }
            ExitWord => {
                self.take_token();
                if self.is_next(own(b'(')) {
                    self.parse_arguments()?;
                }
                Ok(create_leaving_view())
            }
            AttributeOpen => {
                self.parse_attributes()?;
                if !self.is_closure_next() {
                    return Err(self.create_unexpected_fault());
                }
                self.parse_closure()
            }
            FunctionWord | FnWord => self.parse_closure(),
            StaticWord => {
                if self.is_closure_next() {
                    return self.parse_closure();
                }
                self.take_token();
                self.expect_kind(DoubleColon)?;
                let operand_kind = self.parse_class_member_name()?;
                Ok(ExpressionView::create_view(operand_kind))
            }
            ReadonlyWord => {
                // A function may have this name.
                self.take_token();
                self.parse_arguments()?;
                Ok(ExpressionView::create_view(OperandKind::VariablePlace))
            }
            _ => Err(self.create_unexpected_fault()),
        }
    }

    /// `name(...)`, `Name::...` or `NAME`.
    fn parse_named_operand(&mut self) -> SiteResult<ExpressionView> {
        let name_token = self.take_token();
        match self.peek_kind() {
            TokenKind::OwnCharacter(b'(') => {
                let function_name = self.note_plain_use(PhpNameKind::FunctionName, name_token);
                self.parse_function_call(&function_name.to_ascii_lowercase())
            }
            TokenKind::DoubleColon => {
                let class_name = self.note_class_use(name_token);
                self.take_token();
                let is_class_word = self.is_next(TokenKind::ClassWord);
                let operand_kind = self.parse_class_member_name()?;
                Ok(ExpressionView {
                    fixed_value: match class_name {
                        Some(class_name) if is_class_word => FixedValue::ClassText(class_name),
                        _ => FixedValue::NotFixed,
                    },
                    ..ExpressionView::create_view(operand_kind)
                })
            }
            _ => Ok(self.read_named_constant(name_token)),
        }
    }

    fn read_named_constant(&mut self, name_token: SiteToken) -> ExpressionView {
        let name_text = self.read_token_text(name_token);
        let bare_text = name_text.strip_prefix(b"\\").unwrap_or(name_text);
        let is_word = |own_word: &[u8]| bare_text.eq_ignore_ascii_case(own_word);
        if is_word(b"null") {
            return ExpressionView::create_view(OperandKind::NamedConstant);
        }
        if is_word(b"true") || is_word(b"false") {
            let is_true = is_word(b"true");
            return ExpressionView {
                operand_kind: OperandKind::NamedConstant,
                fixed_value: FixedValue::BooleanValue(is_true),
                ..ExpressionView::create_condition(ConditionFacts::create_fixed(is_true))
            };
        }
        let constant_name = self.note_plain_use(PhpNameKind::ConstantName, name_token);
        let [major_number, minor_number, release_number] = PHP_VERSION_NUMBERS;
        let fixed_value = match constant_name.as_slice() {
            b"PHP_VERSION_ID" => FixedValue::VersionNumber(
                major_number * 10_000 + minor_number * 100 + release_number,
            ),
            b"PHP_MAJOR_VERSION" => FixedValue::VersionNumber(major_number),
            b"PHP_MINOR_VERSION" => FixedValue::VersionNumber(minor_number),
            b"PHP_RELEASE_VERSION" => FixedValue::VersionNumber(release_number),
            b"PHP_VERSION" => FixedValue::VersionText,
            _ => FixedValue::NotFixed,
        };
        ExpressionView {
            operand_kind: OperandKind::NamedConstant,
            fixed_value,
            ..ExpressionView::default()
        }
    }

    /// The arguments of a function, and what a check, a declaration or a
    /// setting's name among them says.
    fn parse_function_call(&mut self, function_name: &[u8]) -> SiteResult<ExpressionView> {
        let checked_kind = match function_name {
            b"function_exists" => Some(PhpNameKind::FunctionName),
            b"class_exists" | b"interface_exists" | b"trait_exists" | b"enum_exists" => {
                Some(PhpNameKind::ClassName)
            }
            b"defined" => Some(PhpNameKind::ConstantName),
            _ => None,
        };
        let argument_views = if checked_kind == Some(PhpNameKind::ClassName) {
            self.parse_class_check_arguments()?
        } else {
            self.parse_arguments()?
        };
        let [first_value, second_value, third_value] = &argument_views.fixed_values;
        let known_fact = match function_name {
            b"extension_loaded" => self
                .read_fixed_text(first_value)
                .and_then(|extension_name| self.name_catalogue.find_extension(&extension_name))
                .map(KnownFact::ExtensionThere),
            _ => checked_kind
                .and_then(|name_kind| self.find_checked_name(name_kind, first_value))
                .map(KnownFact::NameThere),
        };
        let mut call_view = ExpressionView::create_view(OperandKind::VariablePlace);
        if let Some(known_fact) = known_fact {
            call_view.condition_facts = Some(Box::new(ConditionFacts {
                true_facts: vec![known_fact],
                false_facts: Vec::new(),
            }));
            return Ok(call_view);
        }
        match function_name {
            b"define" => {
                if let Some(constant_name) = self.read_fixed_text(first_value) {
                    self.note_declared_name(PhpNameKind::ConstantName, &constant_name);
                }
            }
            b"class_alias" => {
                if let Some(class_name) = self.read_fixed_text(second_value) {
                    let bare_name = class_name.strip_prefix(b"\\").unwrap_or(&class_name);
                    self.note_declared_name(PhpNameKind::ClassName, bare_name);
                }
            }
            b"ini_get" | b"get_cfg_var" | b"ini_restore" | b"ini_set" | b"ini_alter" => {
                let is_only_read = !matches!(function_name, b"ini_set" | b"ini_alter");
                if let Some(setting_name) = self.read_fixed_text(first_value)
                    && let Some(name_number) = self
                        .name_catalogue
                        .find_name(PhpNameKind::IniSetting, &setting_name)
                    && !(is_only_read && self.name_catalogue.is_setting_readable(name_number))
                {
                    self.note_name_use(name_number, None, argument_views.first_offset);
                }
            }
            b"version_compare" if *first_value == FixedValue::VersionText => {
                let compared_text = self.read_fixed_text(second_value);
                let operator_text = self.read_fixed_text(third_value);
                if let (Some(compared_text), Some(operator_text)) = (compared_text, operator_text)
                    && let Some(is_true) = compare_php_version(&compared_text, &operator_text)
                {
                    call_view.condition_facts =
                        Some(Box::new(ConditionFacts::create_fixed(is_true)));
                }
            }
            _ => {}
        }
        Ok(call_view)
    }

    /// The arguments of `class_exists`: `Name::class` first is the name it
    /// asks about, and no use of the class.
    fn parse_class_check_arguments(&mut self) -> SiteResult<ArgumentViews> {
        let is_class_text = is_name_kind(self.peek_kind_at(1))
            && self.peek_kind_at(2) == TokenKind::DoubleColon
            && self.peek_kind_at(3) == TokenKind::ClassWord
            && matches!(self.peek_kind_at(4), TokenKind::OwnCharacter(b',' | b')'));
        if !is_class_text {
            return self.parse_arguments();
        }
        self.take_token();
        let name_token = self.take_token();
        let class_name = self.find_class_name(name_token);
        self.take_token();
        self.take_token();
        if self.take_if(own(b',')) {
            self.parse_argument_rest()?;
        } else {
            self.expect_character(b')')?;
        }
        Ok(ArgumentViews {
            fixed_values: [
                FixedValue::ClassText(class_name),
                FixedValue::NotFixed,
                FixedValue::NotFixed,
            ],
            first_offset: name_token.start_offset,
        })
    }

    /// `(...)` after what is called.
    fn parse_arguments(&mut self) -> SiteResult<ArgumentViews> {
        self.expect_character(b'(')?;
        self.parse_argument_rest()
    }

    fn is_named_argument_next(&mut self) -> bool {
        is_identifier(self.peek_kind()) && self.peek_kind_at(1) == own(b':')
    }

    /// The arguments up to the `)`, from before one of them.
    fn parse_argument_rest(&mut self) -> SiteResult<ArgumentViews> {
        self.peek_kind();
        let mut argument_views = ArgumentViews {
            first_offset: self.ahead_tokens[0].map_or(0, |site_token| site_token.start_offset),
            ..ArgumentViews::default()
        };
        // `strlen(...)`: the function itself.
        if self.is_next(TokenKind::EllipsisMark) && self.peek_kind_at(1) == own(b')') {
            self.take_token();
        }
        let mut argument_index = 0;
        while !self.take_if(own(b')')) {
            let mut is_plain = true;
            if self.is_named_argument_next() {
                self.take_token();
                self.take_token();
                is_plain = false;
            } else if self.take_if(TokenKind::EllipsisMark) {
                is_plain = false;
            }
            let argument_view = self.parse_whole_expression()?;
            if is_plain && argument_index < argument_views.fixed_values.len() {
                argument_views.fixed_values[argument_index] = argument_view.fixed_value;
            }
            argument_index += 1;
            if !self.take_if(own(b',')) {
                self.expect_character(b')')?;
                break;
            }
        }
        Ok(argument_views)
    }

    /// The items of an array or of a list, up to its end.
    fn parse_array_items(&mut self, end_character: u8) -> SiteResult<()> {
        loop {
            while self.take_if(own(b',')) {}
            if self.take_if(own(end_character)) {
                return Ok(());
            }
            if is_ampersand(self.peek_kind()) {
                self.take_token();
                self.parse_variable_place()?;
            } else if self.take_if(TokenKind::EllipsisMark) {
                self.parse_whole_expression()?;
            } else {
                self.parse_whole_expression()?;
                if self.take_if(TokenKind::DoubleArrow) {
                    if is_ampersand(self.peek_kind()) {
                        self.take_token();
                        self.parse_variable_place()?;
                    } else {
                        self.parse_whole_expression()?;
                    }
                }
            }
            if !self.is_next(own(b',')) {
                self.expect_character(end_character)?;
                return Ok(());
            }
        }
    }

    /// The text and the variables of a string.
    fn parse_string_parts(&mut self) -> SiteResult<()> {
        use TokenKind::*;
        loop {
            match self.peek_kind() {
                StringPart => {
                    self.take_token();
                }
                VariableName => {
                    self.take_token();
                    if self.take_if(own(b'[')) {
                        if self.take_if(own(b'-')) {
                            self.expect_kind(OffsetNumber)?;
                        } else if !(self.take_if(PlainName)
                            || self.take_if(OffsetNumber)
                            || self.take_if(VariableName))
                        {
                            return Err(self.create_unexpected_fault());
                        }
                        self.expect_character(b']')?;
                    } else if matches!(self.peek_kind(), ObjectArrow | NullsafeArrow) {
                        self.take_token();
                        self.expect_kind(PlainName)?;
                    }
                }
                CurlyOpen => {
                    self.take_token();
                    self.parse_variable_place()?;
                    self.expect_character(b'}')?;
                }
                DollarCurlyOpen => {
                    let open_token = self.take_token();
                    if self.take_if(VariableNameInString) {
                        if self.take_if(own(b'[')) {
                            self.parse_whole_expression()?;
                            self.expect_character(b']')?;
                        }
                    } else {
                        self.note_mode_use(ModeUse::VariableByName, open_token.start_offset);
                        self.parse_whole_expression()?;
                    }
                    self.expect_character(b'}')?;
                }
                _ => return Ok(()),
            }
        }
    }

    /// `new Name(...)`, `new class { ... }`, `new $name`.
    fn parse_new_operand(&mut self) -> SiteResult<ExpressionView> {
        self.take_token();
        let has_attributes = self.is_next(TokenKind::AttributeOpen);
        self.parse_attributes()?;
        let has_modifier = is_class_modifier(self.peek_kind());
        while is_class_modifier(self.peek_kind()) {
            self.take_token();
        }
        if self.take_if(TokenKind::ClassWord) {
            if self.is_next(own(b'(')) {
                self.parse_arguments()?;
            }
            self.parse_class_parents(TokenKind::ClassWord)?;
            self.parse_class_body()?;
            return Ok(ExpressionView::create_view(OperandKind::OpenValue));
        }
        if has_attributes || has_modifier {
            return Err(self.create_unexpected_fault());
        }
        self.parse_class_reference()?;
        if self.is_next(own(b'(')) {
            self.parse_arguments()?;
            return Ok(ExpressionView::create_view(OperandKind::OpenValue));
        }
        Ok(ExpressionView::default())
    }

    /// The class after `new` and `instanceof`: a name, a variable with
    /// its members, or `(expression)`.
    fn parse_class_reference(&mut self) -> SiteResult<()> {
        use TokenKind::*;
        let token_kind = self.peek_kind();
        if self.take_if(own(b'(')) {
            self.parse_whole_expression()?;
            self.expect_character(b')')?;
            return Ok(());
        }
        if is_name_kind(token_kind) || token_kind == StaticWord {
            self.parse_class_word()?;
            if !self.take_if(DoubleColon) {
                return Ok(());
            }
            self.parse_simple_variable(1)?;
        } else {
            self.parse_simple_variable(0)?;
        }
        loop {
            if self.take_if(own(b'[')) {
                if !self.is_next(own(b']')) {
                    self.parse_whole_expression()?;
                }
                self.expect_character(b']')?;
            } else if self.take_if(ObjectArrow) || self.take_if(NullsafeArrow) {
                self.parse_property_name()?;
            } else if self.take_if(DoubleColon) {
                self.parse_simple_variable(1)?;
            } else {
                return Ok(());
            }
        }
    }

    /// `match (value) { ... }`; `match (true)` checks its conditions one
    /// after another, as `if` and `elseif` do.
    fn parse_match_operand(&mut self) -> SiteResult<ExpressionView> {
        self.take_token();
        self.expect_character(b'(')?;
        let subject_view = self.parse_whole_expression()?;
        self.expect_character(b')')?;
        let is_true_match = subject_view.fixed_value == FixedValue::BooleanValue(true);
        self.expect_character(b'{')?;
        let fact_mark = self.mark_facts();
        while !self.take_if(own(b'}')) {
            let mut arm_facts = Vec::new();
            if self.take_if(TokenKind::DefaultWord) {
                self.take_if(own(b','));
            } else {
                arm_facts.push(KnownFact::NeverRuns);
                while !self.is_next(TokenKind::DoubleArrow) {
                    let condition_facts = self.parse_whole_expression()?.take_facts();
                    if is_true_match {
                        arm_facts = merge_facts(&arm_facts, &condition_facts.true_facts);
                        self.add_facts(&condition_facts.false_facts);
                    } else {
                        arm_facts.clear();
                    }
                    if !self.take_if(own(b',')) {
                        break;
                    }
                }
            }
            self.expect_kind(TokenKind::DoubleArrow)?;
            self.parse_guarded_expression(&arm_facts, binding_level::ANY_OPERATOR)?;
            if !self.take_if(own(b',')) {
                self.expect_character(b'}')?;
                break;
            }
        }
        self.restore_facts(fact_mark);
        Ok(ExpressionView::default())
    }
}

/// `exit` and `throw`: nothing runs after them.
fn create_leaving_view() -> ExpressionView {
    ExpressionView::create_condition(ConditionFacts {
        true_facts: vec![KnownFact::NeverRuns],
        false_facts: vec![KnownFact::NeverRuns],
    })
}

/// A whole number in decimal digits; the others say nothing of a version.
fn read_whole_number(number_text: &[u8]) -> FixedValue {
    let digit_text: String = number_text
        .iter()
        .filter(|&&number_byte| number_byte != b'_')
        .map(|&number_byte| char::from(number_byte))
        .collect();
    if digit_text.len() > 1 && digit_text.starts_with('0') {
        return FixedValue::NotFixed;
    }
    digit_text
        .parse()
        .map_or(FixedValue::NotFixed, FixedValue::NumberValue)
}

/// What a comparison says when it holds (`!=` and `!==` as `==`).
fn compare_views(
    mut left_view: ExpressionView,
    mut right_view: ExpressionView,
    operator_kind: TokenKind,
) -> ConditionFacts {
    let is_equality = !matches!(
        operator_kind,
        TokenKind::OwnCharacter(_) | TokenKind::SmallerOrEqual | TokenKind::GreaterOrEqual
    );
    let compared_numbers = match (&left_view.fixed_value, &right_view.fixed_value) {
        (FixedValue::VersionNumber(version_number), FixedValue::NumberValue(other_number)) => {
            Some((*version_number, *other_number))
        }
        (FixedValue::NumberValue(other_number), FixedValue::VersionNumber(version_number)) => {
            Some((*other_number, *version_number))
        }
        (_, FixedValue::BooleanValue(is_true)) if is_equality => {
            let condition_facts = left_view.take_facts();
            return if *is_true {
                condition_facts
            } else {
                condition_facts.swap_sides()
            };
        }
        (FixedValue::BooleanValue(is_true), _) if is_equality => {
            let condition_facts = right_view.take_facts();
            return if *is_true {
                condition_facts
            } else {
                condition_facts.swap_sides()
            };
        }
        _ => None,
    };
    let Some((left_number, right_number)) = compared_numbers else {
        return ConditionFacts::default();
    };
    ConditionFacts::create_fixed(match operator_kind {
        TokenKind::OwnCharacter(b'<') => left_number < right_number,
        TokenKind::OwnCharacter(_) => left_number > right_number,
        TokenKind::SmallerOrEqual => left_number <= right_number,
        TokenKind::GreaterOrEqual => left_number >= right_number,
        _ => left_number == right_number,
    })
}

/// `version_compare(PHP_VERSION, '8.1', '>=')`, for a version written in
/// numbers (`8`, `8.1.0`); `None` for the others.
fn compare_php_version(compared_text: &[u8], operator_text: &[u8]) -> Option<bool> {
    let mut compared_numbers = Vec::new();
    for number_text in std::str::from_utf8(compared_text).ok()?.split('.') {
        if number_text.is_empty()
            || !number_text
                .bytes()
                .all(|code_byte| code_byte.is_ascii_digit())
        {
            return None;
        }
        compared_numbers.push(number_text.parse::<i64>().ok()?);
    }
    // The longer one is the later one: PHP takes `8.5` as before `8.5.0`.
    let version_order = PHP_VERSION_NUMBERS.as_slice().cmp(&compared_numbers);
    Some(match operator_text {
        b"<" | b"lt" => version_order.is_lt(),
        b"<=" | b"le" => version_order.is_le(),
        b">" | b"gt" => version_order.is_gt(),
        b">=" | b"ge" => version_order.is_ge(),
        b"==" | b"eq" => version_order.is_eq(),
        b"!=" | b"<>" | b"ne" => version_order.is_ne(),
        _ => return None,
    })
}
