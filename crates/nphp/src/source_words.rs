//! The marks and the words of PHP's language as small numbers, which the
//! lexer gives each token and the reader compares, instead of texts: code
//! from `eval` and included files is read while the script runs.
//!
//! [`mark!`] and [`word!`] give the number of a mark or a word written as
//! PHP writes it: `mark!("<=")`, `word!("while")`.

/// Defines [`MarkKind`] from each mark's name and text.
macro_rules! define_marks {
    ($($(#[$mark_comment:meta])* $mark_name:ident $mark_text:literal,)*) => {
        /// An operator or a mark nphp understands.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum MarkKind {
            $($(#[$mark_comment])* $mark_name,)*
        }

        impl MarkKind {
            /// The mark as PHP writes it.
            pub const fn find_text(self) -> &'static str {
                match self {
                    $(MarkKind::$mark_name => $mark_text,)*
                }
            }
        }
    };
}

define_marks! {
    /// What a token that is no mark has.
    NoMark "",
    PowerAssign "**=",
    ShiftLeftAssign "<<=",
    ShiftRightAssign ">>=",
    FallbackAssign "??=",
    TripleEqual "===",
    NotIdentical "!==",
    CompareOrder "<=>",
    DoubleArrow "=>",
    LessGreater "<>",
    DoubleQuestion "??",
    QuestionMark "?",
    ColonMark ":",
    PlusAssign "+=",
    MinusAssign "-=",
    StarAssign "*=",
    SlashAssign "/=",
    DotAssign ".=",
    PercentAssign "%=",
    AndAssign "&=",
    OrAssign "|=",
    CaretAssign "^=",
    DoublePlus "++",
    DoubleMinus "--",
    DoubleEqual "==",
    NotEqual "!=",
    LessEqual "<=",
    GreaterEqual ">=",
    DoubleAnd "&&",
    DoubleOr "||",
    OpenRound "(",
    CloseRound ")",
    OpenBrace "{",
    CloseBrace "}",
    EndMark ";",
    CommaMark ",",
    EqualMark "=",
    PlusMark "+",
    MinusMark "-",
    StarMark "*",
    SlashMark "/",
    PercentMark "%",
    LessMark "<",
    GreaterMark ">",
    DotMark ".",
    NotMark "!",
    SilenceMark "@",
    DoubleStar "**",
    ShiftLeft "<<",
    ShiftRight ">>",
    TildeMark "~",
    AndMark "&",
    OrMark "|",
    PipeMark "|>",
    CaretMark "^",
    OpenSquare "[",
    CloseSquare "]",
    DollarMark "$",
}

/// The [`MarkKind`] of a mark written as PHP writes it, as a value or a
/// pattern.
macro_rules! mark {
    ("**=") => {
        $crate::source_words::MarkKind::PowerAssign
    };
    ("<<=") => {
        $crate::source_words::MarkKind::ShiftLeftAssign
    };
    (">>=") => {
        $crate::source_words::MarkKind::ShiftRightAssign
    };
    ("??=") => {
        $crate::source_words::MarkKind::FallbackAssign
    };
    ("===") => {
        $crate::source_words::MarkKind::TripleEqual
    };
    ("!==") => {
        $crate::source_words::MarkKind::NotIdentical
    };
    ("<=>") => {
        $crate::source_words::MarkKind::CompareOrder
    };
    ("=>") => {
        $crate::source_words::MarkKind::DoubleArrow
    };
    ("<>") => {
        $crate::source_words::MarkKind::LessGreater
    };
    ("??") => {
        $crate::source_words::MarkKind::DoubleQuestion
    };
    ("?") => {
        $crate::source_words::MarkKind::QuestionMark
    };
    (":") => {
        $crate::source_words::MarkKind::ColonMark
    };
    ("+=") => {
        $crate::source_words::MarkKind::PlusAssign
    };
    ("-=") => {
        $crate::source_words::MarkKind::MinusAssign
    };
    ("*=") => {
        $crate::source_words::MarkKind::StarAssign
    };
    ("/=") => {
        $crate::source_words::MarkKind::SlashAssign
    };
    (".=") => {
        $crate::source_words::MarkKind::DotAssign
    };
    ("%=") => {
        $crate::source_words::MarkKind::PercentAssign
    };
    ("&=") => {
        $crate::source_words::MarkKind::AndAssign
    };
    ("|=") => {
        $crate::source_words::MarkKind::OrAssign
    };
    ("^=") => {
        $crate::source_words::MarkKind::CaretAssign
    };
    ("++") => {
        $crate::source_words::MarkKind::DoublePlus
    };
    ("--") => {
        $crate::source_words::MarkKind::DoubleMinus
    };
    ("==") => {
        $crate::source_words::MarkKind::DoubleEqual
    };
    ("!=") => {
        $crate::source_words::MarkKind::NotEqual
    };
    ("<=") => {
        $crate::source_words::MarkKind::LessEqual
    };
    (">=") => {
        $crate::source_words::MarkKind::GreaterEqual
    };
    ("&&") => {
        $crate::source_words::MarkKind::DoubleAnd
    };
    ("||") => {
        $crate::source_words::MarkKind::DoubleOr
    };
    ("(") => {
        $crate::source_words::MarkKind::OpenRound
    };
    (")") => {
        $crate::source_words::MarkKind::CloseRound
    };
    ("{") => {
        $crate::source_words::MarkKind::OpenBrace
    };
    ("}") => {
        $crate::source_words::MarkKind::CloseBrace
    };
    (";") => {
        $crate::source_words::MarkKind::EndMark
    };
    (",") => {
        $crate::source_words::MarkKind::CommaMark
    };
    ("=") => {
        $crate::source_words::MarkKind::EqualMark
    };
    ("+") => {
        $crate::source_words::MarkKind::PlusMark
    };
    ("-") => {
        $crate::source_words::MarkKind::MinusMark
    };
    ("*") => {
        $crate::source_words::MarkKind::StarMark
    };
    ("/") => {
        $crate::source_words::MarkKind::SlashMark
    };
    ("%") => {
        $crate::source_words::MarkKind::PercentMark
    };
    ("<") => {
        $crate::source_words::MarkKind::LessMark
    };
    (">") => {
        $crate::source_words::MarkKind::GreaterMark
    };
    (".") => {
        $crate::source_words::MarkKind::DotMark
    };
    ("!") => {
        $crate::source_words::MarkKind::NotMark
    };
    ("@") => {
        $crate::source_words::MarkKind::SilenceMark
    };
    ("**") => {
        $crate::source_words::MarkKind::DoubleStar
    };
    ("<<") => {
        $crate::source_words::MarkKind::ShiftLeft
    };
    (">>") => {
        $crate::source_words::MarkKind::ShiftRight
    };
    ("~") => {
        $crate::source_words::MarkKind::TildeMark
    };
    ("&") => {
        $crate::source_words::MarkKind::AndMark
    };
    ("|>") => {
        $crate::source_words::MarkKind::PipeMark
    };
    ("|") => {
        $crate::source_words::MarkKind::OrMark
    };
    ("^") => {
        $crate::source_words::MarkKind::CaretMark
    };
    ("[") => {
        $crate::source_words::MarkKind::OpenSquare
    };
    ("]") => {
        $crate::source_words::MarkKind::CloseSquare
    };
    ("$") => {
        $crate::source_words::MarkKind::DollarMark
    };
}
pub(crate) use mark;

impl MarkKind {
    /// Whether the mark after a variable or a literal is part of its
    /// value, or changes it: an offset, a call, a step, `**` (which binds
    /// tighter than the sign before its value) or a value given.
    #[inline]
    pub fn continues_value(self) -> bool {
        matches!(
            self,
            mark!("[")
                | mark!("(")
                | mark!("++")
                | mark!("--")
                | mark!("**")
                | mark!("=")
                | mark!("+=")
                | mark!("-=")
                | mark!("*=")
                | mark!("/=")
                | mark!(".=")
                | mark!("%=")
                | mark!("**=")
                | mark!("&=")
                | mark!("|=")
                | mark!("^=")
                | mark!("<<=")
                | mark!(">>=")
                | mark!("??=")
        )
    }
}

/// A word of PHP's language, or a function nphp's reader knows by its
/// name: its place in [`WORD_ITEMS`], from 1; 0 for every other name, and
/// for what is no name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WordKind(u16);

/// The [`WordKind`] of a word written in lower case, worked out when nphp
/// is built.
macro_rules! word {
    ($word_text:literal) => {
        const { $crate::source_words::WordKind::find_known($word_text) }
    };
}
pub(crate) use word;

/// One of PHP's keywords, which nphp names as keywords when it refuses
/// them.
const IS_KEYWORD: u8 = 1;
/// A word that can't name a function.
const IS_RESERVED: u8 = 2;
/// A word that starts a statement, or goes on with or ends one begun
/// before it: anywhere else it is a mistake.
const STARTS_BLOCK: u8 = 4;
/// One of PHP's magic constants, which are not constants a script can
/// read by their names.
const IS_MAGIC: u8 = 8;
/// One of nphp's own functions about functions, constants and settings,
/// which the reader reads itself.
const IS_OWN_CALL: u8 = 16;

/// The words, in lower case, and what each is.
const WORD_ITEMS: &[(&str, u8)] = &[
    ("abstract", IS_KEYWORD | IS_RESERVED),
    ("and", IS_KEYWORD | IS_RESERVED),
    ("array", IS_KEYWORD | IS_RESERVED),
    ("as", IS_KEYWORD | IS_RESERVED),
    ("break", IS_KEYWORD | IS_RESERVED | STARTS_BLOCK),
    ("callable", IS_KEYWORD | IS_RESERVED),
    ("case", IS_KEYWORD | IS_RESERVED | STARTS_BLOCK),
    ("catch", IS_KEYWORD | IS_RESERVED),
    ("class", IS_KEYWORD | IS_RESERVED),
    ("clone", IS_KEYWORD | IS_RESERVED),
    ("const", IS_KEYWORD | IS_RESERVED | STARTS_BLOCK),
    ("continue", IS_KEYWORD | IS_RESERVED | STARTS_BLOCK),
    ("declare", IS_KEYWORD | IS_RESERVED | STARTS_BLOCK),
    ("default", IS_KEYWORD | IS_RESERVED | STARTS_BLOCK),
    ("die", IS_KEYWORD | IS_RESERVED),
    ("do", IS_KEYWORD | IS_RESERVED | STARTS_BLOCK),
    ("else", IS_KEYWORD | IS_RESERVED | STARTS_BLOCK),
    ("elseif", IS_KEYWORD | IS_RESERVED | STARTS_BLOCK),
    ("empty", IS_KEYWORD | IS_RESERVED),
    ("enddeclare", IS_KEYWORD | IS_RESERVED | STARTS_BLOCK),
    ("endfor", IS_KEYWORD | IS_RESERVED | STARTS_BLOCK),
    ("endforeach", IS_KEYWORD | IS_RESERVED),
    ("endif", IS_KEYWORD | IS_RESERVED | STARTS_BLOCK),
    ("endswitch", IS_KEYWORD | IS_RESERVED | STARTS_BLOCK),
    ("endwhile", IS_KEYWORD | IS_RESERVED | STARTS_BLOCK),
    ("enum", IS_KEYWORD | IS_RESERVED),
    ("eval", IS_KEYWORD | IS_RESERVED),
    ("exit", IS_KEYWORD | IS_RESERVED),
    ("extends", IS_KEYWORD | IS_RESERVED),
    ("false", IS_KEYWORD | IS_RESERVED),
    ("final", IS_KEYWORD | IS_RESERVED),
    ("finally", IS_KEYWORD | IS_RESERVED),
    ("fn", IS_KEYWORD | IS_RESERVED),
    ("foreach", IS_KEYWORD | IS_RESERVED),
    ("function", IS_KEYWORD | IS_RESERVED),
    ("global", IS_KEYWORD | IS_RESERVED),
    ("goto", IS_KEYWORD | IS_RESERVED | STARTS_BLOCK),
    ("if", IS_KEYWORD | IS_RESERVED | STARTS_BLOCK),
    ("implements", IS_KEYWORD | IS_RESERVED),
    ("include_once", IS_KEYWORD | IS_RESERVED),
    ("instanceof", IS_KEYWORD | IS_RESERVED),
    ("insteadof", IS_KEYWORD | IS_RESERVED),
    ("interface", IS_KEYWORD | IS_RESERVED),
    ("isset", IS_KEYWORD | IS_RESERVED),
    ("list", IS_KEYWORD | IS_RESERVED),
    ("match", IS_KEYWORD | IS_RESERVED | STARTS_BLOCK),
    ("namespace", IS_KEYWORD | IS_RESERVED),
    ("new", IS_KEYWORD | IS_RESERVED),
    ("null", IS_KEYWORD | IS_RESERVED),
    ("or", IS_KEYWORD | IS_RESERVED),
    ("parent", IS_KEYWORD | IS_RESERVED),
    ("print", IS_KEYWORD | IS_RESERVED),
    ("private", IS_KEYWORD | IS_RESERVED),
    ("protected", IS_KEYWORD | IS_RESERVED),
    ("public", IS_KEYWORD | IS_RESERVED),
    ("readonly", IS_KEYWORD | IS_RESERVED),
    ("require", IS_KEYWORD | IS_RESERVED),
    ("require_once", IS_KEYWORD | IS_RESERVED),
    ("return", IS_KEYWORD | IS_RESERVED | STARTS_BLOCK),
    ("self", IS_KEYWORD | IS_RESERVED),
    ("static", IS_KEYWORD | IS_RESERVED),
    ("switch", IS_KEYWORD | IS_RESERVED | STARTS_BLOCK),
    ("throw", IS_KEYWORD | IS_RESERVED),
    ("trait", IS_KEYWORD | IS_RESERVED),
    ("true", IS_KEYWORD | IS_RESERVED),
    ("try", IS_KEYWORD | IS_RESERVED),
    ("unset", IS_KEYWORD | IS_RESERVED),
    ("use", IS_KEYWORD | IS_RESERVED),
    ("var", IS_KEYWORD | IS_RESERVED),
    ("while", IS_KEYWORD | IS_RESERVED | STARTS_BLOCK),
    ("xor", IS_KEYWORD | IS_RESERVED),
    ("yield", IS_KEYWORD | IS_RESERVED),
    ("echo", IS_RESERVED | STARTS_BLOCK),
    ("for", IS_RESERVED | STARTS_BLOCK),
    ("include", IS_RESERVED),
    ("__line__", IS_MAGIC),
    ("__file__", IS_MAGIC),
    ("__dir__", IS_MAGIC),
    ("__function__", IS_MAGIC),
    ("__class__", IS_MAGIC),
    ("__trait__", IS_MAGIC),
    ("__method__", IS_MAGIC),
    ("__namespace__", IS_MAGIC),
    ("__property__", IS_MAGIC),
    ("call_user_func", IS_OWN_CALL),
    ("function_exists", IS_OWN_CALL),
    ("is_callable", IS_OWN_CALL),
    ("func_num_args", IS_OWN_CALL),
    ("func_get_arg", IS_OWN_CALL),
    ("func_get_args", IS_OWN_CALL),
    ("call_user_func_array", IS_OWN_CALL),
    ("define", IS_OWN_CALL),
    ("defined", IS_OWN_CALL),
    ("constant", IS_OWN_CALL),
    ("error_reporting", IS_OWN_CALL),
    ("trigger_error", IS_OWN_CALL),
    ("user_error", IS_OWN_CALL),
    ("error_log", IS_OWN_CALL),
    ("set_error_handler", IS_OWN_CALL),
    ("restore_error_handler", IS_OWN_CALL),
    ("get_error_handler", IS_OWN_CALL),
    ("register_shutdown_function", IS_OWN_CALL),
    ("ini_get", IS_OWN_CALL),
    ("ini_set", IS_OWN_CALL),
    ("ini_alter", IS_OWN_CALL),
    ("ini_restore", IS_OWN_CALL),
    ("get_cfg_var", IS_OWN_CALL),
    ("php_ini_loaded_file", IS_OWN_CALL),
    ("php_ini_scanned_files", IS_OWN_CALL),
    ("ini_parse_quantity", IS_OWN_CALL),
    ("memory_get_usage", IS_OWN_CALL),
    ("count", IS_OWN_CALL),
    ("sizeof", IS_OWN_CALL),
    ("current", IS_OWN_CALL),
    ("pos", IS_OWN_CALL),
    ("key", IS_OWN_CALL),
    ("next", IS_OWN_CALL),
    ("prev", IS_OWN_CALL),
    ("reset", IS_OWN_CALL),
    ("end", IS_OWN_CALL),
    ("memory_get_peak_usage", IS_OWN_CALL),
    ("memory_reset_peak_usage", IS_OWN_CALL),
    ("set_time_limit", IS_OWN_CALL),
    ("compact", IS_OWN_CALL),
    ("extract", IS_OWN_CALL),
    ("get_defined_vars", IS_OWN_CALL),
    ("get_included_files", IS_OWN_CALL),
    ("get_required_files", IS_OWN_CALL),
    ("get_defined_functions", IS_OWN_CALL),
    ("get_defined_constants", IS_OWN_CALL),
    ("abs", IS_OWN_CALL),
    ("ceil", IS_OWN_CALL),
    ("floor", IS_OWN_CALL),
    ("round", IS_OWN_CALL),
    ("sqrt", IS_OWN_CALL),
    ("pow", IS_OWN_CALL),
    ("fpow", IS_OWN_CALL),
    ("intdiv", IS_OWN_CALL),
    ("fmod", IS_OWN_CALL),
    ("fdiv", IS_OWN_CALL),
    ("exp", IS_OWN_CALL),
    ("log", IS_OWN_CALL),
    ("log10", IS_OWN_CALL),
    ("pi", IS_OWN_CALL),
    ("hypot", IS_OWN_CALL),
    ("deg2rad", IS_OWN_CALL),
    ("rad2deg", IS_OWN_CALL),
    ("min", IS_OWN_CALL),
    ("max", IS_OWN_CALL),
    ("is_finite", IS_OWN_CALL),
    ("is_infinite", IS_OWN_CALL),
    ("is_nan", IS_OWN_CALL),
    ("bindec", IS_OWN_CALL),
    ("decbin", IS_OWN_CALL),
    ("hexdec", IS_OWN_CALL),
    ("dechex", IS_OWN_CALL),
    ("octdec", IS_OWN_CALL),
    ("decoct", IS_OWN_CALL),
    ("base_convert", IS_OWN_CALL),
    ("mt_rand", IS_OWN_CALL),
    ("mt_srand", IS_OWN_CALL),
    ("srand", IS_OWN_CALL),
    ("random_int", IS_OWN_CALL),
    ("random_bytes", IS_OWN_CALL),
    ("getrandmax", IS_OWN_CALL),
    ("mt_getrandmax", IS_OWN_CALL),
    ("lcg_value", IS_OWN_CALL),
    ("is_array", IS_OWN_CALL),
    ("is_bool", IS_OWN_CALL),
    ("is_double", IS_OWN_CALL),
    ("is_float", IS_OWN_CALL),
    ("is_int", IS_OWN_CALL),
    ("is_integer", IS_OWN_CALL),
    ("is_long", IS_OWN_CALL),
    ("is_null", IS_OWN_CALL),
    ("is_numeric", IS_OWN_CALL),
    ("is_object", IS_OWN_CALL),
    ("is_resource", IS_OWN_CALL),
    ("is_scalar", IS_OWN_CALL),
    ("is_string", IS_OWN_CALL),
    ("is_countable", IS_OWN_CALL),
    ("is_iterable", IS_OWN_CALL),
    ("gettype", IS_OWN_CALL),
    ("get_debug_type", IS_OWN_CALL),
    ("intval", IS_OWN_CALL),
    ("floatval", IS_OWN_CALL),
    ("doubleval", IS_OWN_CALL),
    ("boolval", IS_OWN_CALL),
    ("strval", IS_OWN_CALL),
    ("settype", IS_OWN_CALL),
    ("var_dump", IS_OWN_CALL),
    ("print_r", IS_OWN_CALL),
    ("var_export", IS_OWN_CALL),
    ("printf", IS_OWN_CALL),
    ("sprintf", IS_OWN_CALL),
    ("vprintf", IS_OWN_CALL),
    ("vsprintf", IS_OWN_CALL),
    ("number_format", IS_OWN_CALL),
    ("sscanf", IS_OWN_CALL),
    ("strlen", IS_OWN_CALL),
    ("substr", IS_OWN_CALL),
    ("strpos", IS_OWN_CALL),
    ("str_contains", IS_OWN_CALL),
    ("str_starts_with", IS_OWN_CALL),
    ("strstr", IS_OWN_CALL),
    ("str_ends_with", IS_OWN_CALL),
    ("stripos", IS_OWN_CALL),
    ("strrpos", IS_OWN_CALL),
    ("strripos", IS_OWN_CALL),
    ("strchr", IS_OWN_CALL),
    ("stristr", IS_OWN_CALL),
    ("strrchr", IS_OWN_CALL),
    ("strcmp", IS_OWN_CALL),
    ("strncmp", IS_OWN_CALL),
    ("strcasecmp", IS_OWN_CALL),
    ("strncasecmp", IS_OWN_CALL),
    ("strcoll", IS_OWN_CALL),
    ("strnatcmp", IS_OWN_CALL),
    ("strnatcasecmp", IS_OWN_CALL),
    ("substr_compare", IS_OWN_CALL),
    ("substr_count", IS_OWN_CALL),
    ("substr_replace", IS_OWN_CALL),
    ("strspn", IS_OWN_CALL),
    ("strcspn", IS_OWN_CALL),
    ("strpbrk", IS_OWN_CALL),
    ("strtok", IS_OWN_CALL),
    ("str_word_count", IS_OWN_CALL),
    ("count_chars", IS_OWN_CALL),
    ("ord", IS_OWN_CALL),
    ("chr", IS_OWN_CALL),
    ("version_compare", IS_OWN_CALL),
    ("trim", IS_OWN_CALL),
    ("implode", IS_OWN_CALL),
    ("strtr", IS_OWN_CALL),
    ("str_replace", IS_OWN_CALL),
    ("ltrim", IS_OWN_CALL),
    ("rtrim", IS_OWN_CALL),
    ("chop", IS_OWN_CALL),
    ("str_ireplace", IS_OWN_CALL),
    ("str_pad", IS_OWN_CALL),
    ("str_repeat", IS_OWN_CALL),
    ("strrev", IS_OWN_CALL),
    ("strtolower", IS_OWN_CALL),
    ("strtoupper", IS_OWN_CALL),
    ("ucfirst", IS_OWN_CALL),
    ("lcfirst", IS_OWN_CALL),
    ("ucwords", IS_OWN_CALL),
    ("wordwrap", IS_OWN_CALL),
    ("nl2br", IS_OWN_CALL),
    ("chunk_split", IS_OWN_CALL),
    ("join", IS_OWN_CALL),
    ("explode", IS_OWN_CALL),
    ("str_split", IS_OWN_CALL),
    ("str_shuffle", IS_OWN_CALL),
    ("str_increment", IS_OWN_CALL),
    ("str_decrement", IS_OWN_CALL),
    ("similar_text", IS_OWN_CALL),
    ("levenshtein", IS_OWN_CALL),
    ("soundex", IS_OWN_CALL),
    ("metaphone", IS_OWN_CALL),
    ("str_rot13", IS_OWN_CALL),
    ("hebrev", IS_OWN_CALL),
    ("strip_tags", IS_OWN_CALL),
    ("str_getcsv", IS_OWN_CALL),
    ("in_array", IS_OWN_CALL),
    ("array_search", IS_OWN_CALL),
    ("array_key_exists", IS_OWN_CALL),
    ("key_exists", IS_OWN_CALL),
    ("array_keys", IS_OWN_CALL),
    ("array_values", IS_OWN_CALL),
    ("array_key_first", IS_OWN_CALL),
    ("array_key_last", IS_OWN_CALL),
    ("array_first", IS_OWN_CALL),
    ("array_last", IS_OWN_CALL),
    ("array_is_list", IS_OWN_CALL),
    ("array_count_values", IS_OWN_CALL),
    ("array_sum", IS_OWN_CALL),
    ("array_product", IS_OWN_CALL),
    ("array_column", IS_OWN_CALL),
    ("array_rand", IS_OWN_CALL),
    ("range", IS_OWN_CALL),
    ("array_merge", IS_OWN_CALL),
    ("array_merge_recursive", IS_OWN_CALL),
    ("array_replace", IS_OWN_CALL),
    ("array_replace_recursive", IS_OWN_CALL),
    ("array_combine", IS_OWN_CALL),
    ("array_fill", IS_OWN_CALL),
    ("array_fill_keys", IS_OWN_CALL),
    ("array_pad", IS_OWN_CALL),
    ("array_flip", IS_OWN_CALL),
    ("array_slice", IS_OWN_CALL),
    ("array_chunk", IS_OWN_CALL),
    ("array_reverse", IS_OWN_CALL),
    ("array_unique", IS_OWN_CALL),
    ("array_change_key_case", IS_OWN_CALL),
    ("array_push", IS_OWN_CALL),
    ("array_pop", IS_OWN_CALL),
    ("array_shift", IS_OWN_CALL),
    ("array_unshift", IS_OWN_CALL),
    ("array_splice", IS_OWN_CALL),
    ("rand", 0),
    ("strict_types", 0),
];

/// How many places [`WORD_PLACE_ITEMS`] has: several for each word, so
/// that most other names meet an empty one.
const PLACE_COUNT: usize = 1024;

/// Each word's number, at the place [`find_word_place`] gives for it, or
/// the next empty one.
static WORD_PLACE_ITEMS: [u16; PLACE_COUNT] = find_word_places();

const fn find_word_places() -> [u16; PLACE_COUNT] {
    let mut place_items = [0; PLACE_COUNT];
    let mut word_index = 0;
    while word_index < WORD_ITEMS.len() {
        let mut word_place = find_word_place(WORD_ITEMS[word_index].0.as_bytes());
        while place_items[word_place] != 0 {
            word_place = (word_place + 1) % PLACE_COUNT;
        }
        place_items[word_place] = word_index as u16 + 1;
        word_index += 1;
    }
    place_items
}

/// The bit that makes a letter lower case, in 16 bytes. It makes no two
/// other bytes of names the same.
const CASE_BITS: u128 = u128::from_le_bytes([0x20; 16]);

/// Each word's bytes with [`CASE_BITS`], as one number, by the word's
/// number; 0 for one longer than 16 bytes.
static WORD_NUMBER_ITEMS: [u128; WORD_ITEMS.len() + 1] = find_word_numbers();

const fn find_word_numbers() -> [u128; WORD_ITEMS.len() + 1] {
    let mut number_items = [0; WORD_ITEMS.len() + 1];
    let mut word_index = 0;
    while word_index < WORD_ITEMS.len() {
        let word_bytes = WORD_ITEMS[word_index].0.as_bytes();
        let mut byte_index = 0;
        while byte_index < word_bytes.len() && word_bytes.len() <= 16 {
            number_items[word_index + 1] |=
                ((word_bytes[byte_index] | 0x20) as u128) << (8 * byte_index);
            byte_index += 1;
        }
        word_index += 1;
    }
    number_items
}

/// The place of a name that isn't empty, in any case.
const fn find_word_place(name_bytes: &[u8]) -> usize {
    let name_length = name_bytes.len();
    let first_byte = (name_bytes[0] | 0x20) as usize;
    let middle_byte = (name_bytes[name_length / 2] | 0x20) as usize;
    let last_byte = (name_bytes[name_length - 1] | 0x20) as usize;
    (first_byte * 31 + middle_byte * 97 + last_byte * 7 + name_length * 131) % PLACE_COUNT
}

/// The first 16 bytes of `source_bytes`, with zeros after its end when it
/// is shorter: code from `eval` often ends a few bytes after a name.
#[inline(always)]
pub fn load_first_bytes(source_bytes: &[u8]) -> [u8; 16] {
    match source_bytes.first_chunk::<16>() {
        Some(first_bytes) => *first_bytes,
        None => {
            let mut first_bytes = [0; 16];
            first_bytes[..source_bytes.len()].copy_from_slice(source_bytes);
            first_bytes
        }
    }
}

impl WordKind {
    /// No word the reader knows.
    pub const OTHER_NAME: WordKind = WordKind(0);

    /// The kind of the name `name_text`, in any case.
    #[inline]
    pub fn find_kind(name_text: &str) -> WordKind {
        if name_text.is_empty() {
            return WordKind::OTHER_NAME;
        }
        let mut word_place = find_word_place(name_text.as_bytes());
        loop {
            let word_number = WORD_PLACE_ITEMS[word_place];
            if word_number == 0
                || WORD_ITEMS[word_number as usize - 1]
                    .0
                    .eq_ignore_ascii_case(name_text)
            {
                return WordKind(word_number);
            }
            word_place = (word_place + 1) % PLACE_COUNT;
        }
    }

    /// The kind of the ASCII name that is the first `name_length` bytes of
    /// `source_bytes`: [`Self::find_kind`], with no step for each byte
    /// where there are enough after it.
    #[inline]
    pub fn find_kind_at(source_bytes: &[u8], name_length: usize) -> WordKind {
        if !(1..=16).contains(&name_length) {
            return core::str::from_utf8(&source_bytes[..name_length])
                .map_or(WordKind::OTHER_NAME, WordKind::find_kind);
        }
        let name_number = (u128::from_le_bytes(load_first_bytes(source_bytes)) | CASE_BITS)
            & (u128::MAX >> (128 - 8 * name_length));
        let mut word_place = find_word_place(&source_bytes[..name_length]);
        loop {
            let word_number = WORD_PLACE_ITEMS[word_place];
            if word_number == 0 || WORD_NUMBER_ITEMS[word_number as usize] == name_number {
                return WordKind(word_number);
            }
            word_place = (word_place + 1) % PLACE_COUNT;
        }
    }

    /// The kind of one of [`WORD_ITEMS`]; nphp isn't built when it is
    /// none ([`word!`]).
    pub const fn find_known(word_text: &str) -> WordKind {
        let mut word_index = 0;
        while word_index < WORD_ITEMS.len() {
            let known_bytes = WORD_ITEMS[word_index].0.as_bytes();
            let mut same_count = 0;
            while same_count < known_bytes.len()
                && same_count < word_text.len()
                && known_bytes[same_count] == word_text.as_bytes()[same_count]
            {
                same_count += 1;
            }
            if same_count == known_bytes.len() && same_count == word_text.len() {
                return WordKind(word_index as u16 + 1);
            }
            word_index += 1;
        }
        panic!("no word of WORD_ITEMS")
    }

    /// The word in lower case; empty for a name that is none.
    pub fn find_text(self) -> &'static str {
        match self.0 {
            0 => "",
            word_number => WORD_ITEMS[word_number as usize - 1].0,
        }
    }

    pub fn is_keyword(self) -> bool {
        self.has_flag(IS_KEYWORD)
    }

    pub fn is_reserved(self) -> bool {
        self.has_flag(IS_RESERVED)
    }

    /// Whether the word can name a label or a constant: any but PHP's
    /// keywords. `enum`, `self` and `parent` can, and, for a label,
    /// `true`, `false` and `null`.
    pub fn is_free(self) -> bool {
        !self.is_reserved()
            || [
                word!("enum"),
                word!("self"),
                word!("parent"),
                word!("true"),
                word!("false"),
                word!("null"),
            ]
            .contains(&self)
    }

    pub fn starts_block(self) -> bool {
        self.has_flag(STARTS_BLOCK)
    }

    pub fn is_magic(self) -> bool {
        self.has_flag(IS_MAGIC)
    }

    pub fn is_own_call(self) -> bool {
        self.has_flag(IS_OWN_CALL)
    }

    #[inline]
    fn has_flag(self, word_flag: u8) -> bool {
        self.0 != 0 && WORD_ITEMS[self.0 as usize - 1].1 & word_flag != 0
    }
}

#[cfg(test)]
mod source_words_tests {
    use super::{WORD_ITEMS, WordKind};

    /// Every word is found in any case, and no other name is.
    #[test]
    fn finds_words_in_any_case() {
        for &(word_text, _) in WORD_ITEMS {
            let word_kind = WordKind::find_known(word_text);
            assert_eq!(WordKind::find_kind(word_text), word_kind);
            assert_eq!(WordKind::find_kind(&word_text.to_uppercase()), word_kind);
            for other_name in [format!("{word_text}s"), format!("_{word_text}")] {
                // `func_get_arg` and an `s` is one of them too.
                if WORD_ITEMS
                    .iter()
                    .any(|&(known_text, _)| known_text == other_name)
                {
                    continue;
                }
                assert_eq!(WordKind::find_kind(&other_name), WordKind::OTHER_NAME);
            }
        }
        for &(word_text, _) in WORD_ITEMS {
            for name_text in [
                word_text.to_string(),
                word_text.to_uppercase(),
                word_text[1..].to_string(),
                format!("{word_text}s"),
                format!("_{word_text}"),
            ] {
                for end_text in ["", "(1, 2, 3) + 4 + 5"] {
                    let source_text = format!("{name_text}{end_text}");
                    assert_eq!(
                        WordKind::find_kind_at(source_text.as_bytes(), name_text.len()),
                        WordKind::find_kind(&name_text)
                    );
                }
            }
        }
        assert_eq!(WordKind::find_kind(""), WordKind::OTHER_NAME);
        assert_eq!(WordKind::find_kind("\u{e9}"), WordKind::OTHER_NAME);
        assert!(word!("self").is_free() && word!("self").is_reserved());
        assert!(!word!("while").is_free() && word!("ini_set").is_free());
    }
}
