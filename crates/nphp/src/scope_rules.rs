//! What `compact`, `extract` and the functions that list what a script
//! has do (epic 18, story 6, #128): the same rules in both modes, on the
//! variables each has its own way ([`ScopeVariables`]).

use crate::array_blocks::{ArrayFailure, ArrayKey, ArrayValue, ArrayView, WalkStack, WalkedPair};
use crate::array_items::{ItemValue, KeyText, create_text_key, find_number_hints};
use crate::name_lists;
use crate::php_messages::{NoticeList, ValueNotice, find_level_constant};
use crate::value_rules::{
    ArgumentSpot, FunctionFailure, GLOBALS_NAME, NameFailure, NumberValue, OperationFailure,
    SUPERGLOBAL_NAMES, ValueBuffer, ValueView, check_special_name, convert_to_boolean,
    convert_to_integer_argument, convert_to_text_argument, find_given_name, find_number_constant,
    format_integer, is_same_name,
};
use core::fmt::Write;
use core::sync::atomic::{AtomicU16, Ordering};

/// What a scope has of a variable's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariableState {
    /// The scope's code doesn't name it, and nothing made it.
    MissingName,
    /// Its code names it, and it has no value now.
    NoValue,
    HasValue,
}

/// Why a variable can't be read or written by `compact` or `extract`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ScopeFailure {
    NameFailed(NameFailure<'static>),
    /// A memory limit.
    MemoryShortage,
}

impl ScopeFailure {
    /// The failure of the function's call.
    pub fn create_call_failure(self) -> FunctionFailure<'static> {
        match self {
            ScopeFailure::NameFailed(name_failure) => FunctionFailure::NameFailed(name_failure),
            ScopeFailure::MemoryShortage => {
                FunctionFailure::OperationFailed(ArrayFailure::MemoryShortage.into())
            }
        }
    }
}

/// [`check_special_name`], for a function that works on a scope.
pub fn check_scope_name(name_bytes: &[u8], is_written: bool) -> Result<(), ScopeFailure> {
    check_special_name(name_bytes, is_written).map_err(|name_failure| {
        ScopeFailure::NameFailed(match name_failure {
            NameFailure::SpecialName(special_name) => NameFailure::SpecialName(
                SUPERGLOBAL_NAMES
                    .into_iter()
                    .find(|superglobal_name| *superglobal_name == special_name)
                    .unwrap_or_default(),
            ),
            _ => NameFailure::ThisAssigned,
        })
    })
}

/// The variables of the scope a function works on.
pub trait ScopeVariables {
    /// A name put together of others.
    type JoinedName: AsRef<[u8]>;

    fn find_state(&mut self, name_bytes: &[u8]) -> Result<VariableState, ScopeFailure>;
    /// A copy of the variable's value; `None` when it has none.
    fn copy_value(&mut self, name_bytes: &[u8]) -> Result<Option<ItemValue>, ScopeFailure>;
    /// Gives the variable a copy of the value; makes it when there is none.
    fn write_value(
        &mut self,
        name_bytes: &[u8],
        item_value: &ItemValue,
    ) -> Result<(), ScopeFailure>;
    fn join_name(name_parts: [&[u8]; 3]) -> Result<Self::JoinedName, ScopeFailure>;
    /// The place of the variable the scope's code names `name_bytes`,
    /// when the name is a plain one ([`is_plain_name`]): nothing more is
    /// to check of it. `None` for any other name, and for a variable
    /// made by name.
    fn find_named_place(&mut self, name_bytes: &[u8]) -> Option<usize>;
    /// A number for the scope's names, the same while they are: with a
    /// key's place, what the hint of [`find_hinted_place`] is kept by.
    fn find_scope_mark(&self) -> usize;
    /// Whether the variable at `variable_place` is one the scope's code
    /// names, by the plain name `name_parts` make together. Any place
    /// may be asked for.
    fn check_place_name(&self, variable_place: usize, name_parts: [&[u8]; 3]) -> bool;
    /// Whether the variable at a place [`Self::find_named_place`] gave
    /// has a value.
    fn has_place_value(&self, variable_place: usize) -> bool;
    /// Gives the variable at such a place a copy of the value.
    fn write_place(
        &mut self,
        variable_place: usize,
        item_value: &ItemValue,
    ) -> Result<(), ScopeFailure>;
}

/// Whether `variable_name` is `name_parts` put together.
#[inline(always)]
pub fn is_joined_name(variable_name: &[u8], name_parts: [&[u8]; 3]) -> bool {
    let [first_part, middle_part, last_part] = name_parts;
    let start_length = first_part.len() + middle_part.len();
    if variable_name.len() != start_length + last_part.len() {
        return false;
    }
    let (name_start, name_end) = variable_name.split_at(start_length);
    if !is_same_name(name_end, last_part) {
        return false;
    }
    if start_length == 0 {
        return true;
    }
    let (name_first, name_middle) = name_start.split_at(first_part.len());
    is_same_name(name_first, first_part) && is_same_name(name_middle, middle_part)
}

/// The place of the variable the scope's code names by the plain name
/// `name_parts` make together ([`ScopeVariables::find_named_place`]):
/// `extract`'s element with the key `name_parts[2]`, after a prefix and
/// `_` or after nothing. The place found for a key is kept among the
/// places of the arrays' own hints (`find_number_hints`), by where the
/// key's bytes and the prefix's are in memory, the scope and the prefix's
/// length: the key of an array written in the script is at the same place
/// at each call, and so is a prefix written there.
/// A kept place is only tried: the variable's name is compared with the
/// parts, so a hint saves the search, and the join of the parts, when it
/// is right, and changes nothing when it is not.
#[inline(always)]
fn find_hinted_place<Scope: ScopeVariables>(
    scope_variables: &mut Scope,
    name_parts: [&[u8]; 3],
) -> Option<usize> {
    let place_hints = find_number_hints();
    let hint_mark = scope_variables
        .find_scope_mark()
        .wrapping_add(name_parts[0].len() * 2 + name_parts[1].len())
        .wrapping_add(name_parts[0].as_ptr() as usize);
    let mixed_word = ((name_parts[2].as_ptr() as u64 >> 3) ^ (hint_mark as u64).rotate_left(29))
        .wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let place_hint =
        &place_hints[(mixed_word >> (64 - place_hints.len().trailing_zeros())) as usize];
    let hinted_place = usize::from(place_hint.load(Ordering::Relaxed));
    if scope_variables.check_place_name(hinted_place, name_parts) {
        return Some(hinted_place);
    }
    find_searched_place(scope_variables, name_parts, place_hint)
}

/// [`find_hinted_place`] when the kept place is not the name's: the
/// search, whose place is kept for the next time.
#[cold]
#[inline(never)]
fn find_searched_place<Scope: ScopeVariables>(
    scope_variables: &mut Scope,
    name_parts: [&[u8]; 3],
    place_hint: &AtomicU16,
) -> Option<usize> {
    let variable_place = if name_parts[1].is_empty() {
        scope_variables.find_named_place(name_parts[2])?
    } else {
        let mut short_name = [0; SHORT_NAME_SIZE];
        let start_length = name_parts[0].len() + name_parts[1].len();
        let name_length = start_length + name_parts[2].len();
        if name_length > SHORT_NAME_SIZE {
            return None;
        }
        short_name[..name_parts[0].len()].copy_from_slice(name_parts[0]);
        short_name[name_parts[0].len()..start_length].copy_from_slice(name_parts[1]);
        short_name[start_length..name_length].copy_from_slice(name_parts[2]);
        scope_variables.find_named_place(&short_name[..name_length])?
    };
    place_hint.store(
        variable_place.min(usize::from(u16::MAX)) as u16,
        Ordering::Relaxed,
    );
    Some(variable_place)
}

/// Whether a name is one PHP lets a variable be made with, and has no
/// meaning of its own: neither `this`, `GLOBALS` nor a superglobal.
pub fn is_plain_name(name_bytes: &[u8]) -> bool {
    is_variable_name(name_bytes)
        && name_bytes != b"this"
        && name_bytes != GLOBALS_NAME
        && check_special_name(name_bytes, true).is_ok()
}

impl From<ArrayFailure> for ScopeFailure {
    fn from(_array_failure: ArrayFailure) -> ScopeFailure {
        ScopeFailure::MemoryShortage
    }
}

/// What `compact` warns about.
pub enum CompactNotice<'name> {
    UndefinedName(&'name [u8]),
    /// The argument's number, and the type of what is no name.
    WrongType(u32, &'static str),
}

impl CompactNotice<'_> {
    pub fn write_message(&self, message_writer: &mut impl Write) -> core::fmt::Result {
        match self {
            CompactNotice::UndefinedName(name_bytes) => {
                message_writer.write_str("compact(): Undefined variable $")?;
                crate::value_rules::write_lossy_text(name_bytes, message_writer)
            }
            CompactNotice::WrongType(argument_number, given_name) => write!(
                message_writer,
                "compact(): Argument #{argument_number} must be string or array of strings, {given_name} given"
            ),
        }
    }
}

/// One of `compact`'s values: the variables it names, a name or an array
/// of names (or of such arrays), go into `result_array`.
pub fn collect_names<Scope: ScopeVariables>(
    argument_view: ValueView<'_>,
    argument_number: u32,
    scope_variables: &mut Scope,
    result_array: &mut ArrayValue,
    give_notice: &mut dyn FnMut(CompactNotice<'_>),
) -> Result<(), ScopeFailure> {
    let ValueView::ArrayItems(names_view) = argument_view else {
        return collect_name(
            argument_view,
            argument_number,
            scope_variables,
            result_array,
            give_notice,
        );
    };
    let mut walk_stack = WalkStack::create_stack(WalkedPair::create_pair(names_view, names_view));
    while let Some(walked_pair) = walk_stack.find_last() {
        let walked_view = walked_pair.left_view;
        let Some(place_index) = walked_view.find_next_place(walked_pair.place_index) else {
            walk_stack.leave_pair();
            continue;
        };
        walked_pair.place_index = place_index + 1;
        let Some(item_value) = walked_view.find_place_value(place_index) else {
            continue;
        };
        if let Some(inner_view) = item_value.view_array() {
            if !walk_stack.push_pair(WalkedPair::create_pair(inner_view, inner_view)) {
                return Err(ScopeFailure::MemoryShortage);
            }
            continue;
        }
        collect_name(
            item_value.view_value(),
            argument_number,
            scope_variables,
            result_array,
            give_notice,
        )?;
    }
    Ok(())
}

/// [`collect_names`] of what is no array.
fn collect_name<Scope: ScopeVariables>(
    name_view: ValueView<'_>,
    argument_number: u32,
    scope_variables: &mut Scope,
    result_array: &mut ArrayValue,
    give_notice: &mut dyn FnMut(CompactNotice<'_>),
) -> Result<(), ScopeFailure> {
    let ValueView::TextBytes(name_bytes) = name_view else {
        give_notice(CompactNotice::WrongType(
            argument_number,
            find_given_name(name_view),
        ));
        return Ok(());
    };
    // Outside a method there is none, and PHP says nothing.
    if name_bytes == b"this" {
        return Ok(());
    }
    match scope_variables.copy_value(name_bytes)? {
        Some(item_value) => add_named_item(result_array, name_bytes, item_value)?,
        None => give_notice(CompactNotice::UndefinedName(name_bytes)),
    }
    Ok(())
}

/// Gives the array the element of a variable: its name is the key as it
/// is, a string even when it is a whole number's.
pub fn add_named_item(
    result_array: &mut ArrayValue,
    name_bytes: &[u8],
    item_value: ItemValue,
) -> Result<(), ArrayFailure> {
    let is_reference = item_value.is_reference();
    result_array.set_item(
        ArrayKey::TextKey(name_bytes),
        || create_text_key(name_bytes),
        item_value,
    )?;
    if is_reference {
        result_array.mark_references();
    }
    Ok(())
}

/// What `extract` does with a name, by the number of its flag (`EXTR_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExtractMode {
    OverwriteValue,
    SkipExisting,
    PrefixSame,
    PrefixAll,
    PrefixInvalid,
    PrefixIfExists,
    IfExists,
}

const EXTRACT_MODE_ITEMS: [ExtractMode; 7] = [
    ExtractMode::OverwriteValue,
    ExtractMode::SkipExisting,
    ExtractMode::PrefixSame,
    ExtractMode::PrefixAll,
    ExtractMode::PrefixInvalid,
    ExtractMode::PrefixIfExists,
    ExtractMode::IfExists,
];

/// `EXTR_REFS`, which goes with any other flag.
const REFERENCE_FLAG: i64 = 256;

/// Whether PHP lets a variable of this name be made: letters, digits
/// after the first, `_` and bytes from 0x7F up.
fn is_variable_name(name_bytes: &[u8]) -> bool {
    name_bytes
        .first()
        .is_some_and(|first_byte| !first_byte.is_ascii_digit())
        && name_bytes
            .iter()
            .all(|&name_byte| VARIABLE_BYTE_ITEMS[name_byte as usize])
}

/// Whether each byte can be in a variable's name, after its first.
static VARIABLE_BYTE_ITEMS: [bool; 256] = {
    let mut variable_byte_items = [false; 256];
    let mut byte_index = 0;
    while byte_index < 256 {
        variable_byte_items[byte_index] = (byte_index as u8).is_ascii_alphanumeric()
            || byte_index as u8 == b'_'
            || byte_index >= 0x7F;
        byte_index += 1;
    }
    variable_byte_items
};

/// The names with a prefix up to this long are put together on the stack.
const SHORT_NAME_SIZE: usize = 64;

/// `extract(array, flags, prefix)`: the array's elements become variables
/// of the scope; how many did. `argument_views` are the call's values, 1
/// to 3 of them. The array is held by the caller meanwhile, as a variable
/// that holds it may be written.
pub fn extract_variables<Scope: ScopeVariables>(
    argument_views: &[Option<ValueView<'_>>; 3],
    is_strict: bool,
    notice_list: &NoticeList,
    scope_variables: &mut Scope,
) -> Result<i64, FunctionFailure<'static>> {
    let create_spot = |argument_number, parameter_name| ArgumentSpot {
        function_name: "extract",
        argument_number,
        parameter_name,
    };
    let refuse_type = |argument_spot, type_name, given_view| {
        FunctionFailure::OperationFailed(OperationFailure::UnsupportedArgument(
            argument_spot,
            type_name,
            find_given_name(given_view),
        ))
    };
    let given_view = argument_views[0].unwrap_or(ValueView::NullValue);
    let ValueView::ArrayItems(array_view) = given_view else {
        return Err(refuse_type(create_spot(1, "array"), "array", given_view));
    };
    let extract_flags = match argument_views[1] {
        Some(ValueView::IntegerNumber(flags_number)) => flags_number,
        Some(flags_view) if is_strict => {
            return Err(refuse_type(create_spot(2, "flags"), "int", flags_view));
        }
        Some(flags_view) => {
            convert_to_integer_argument(create_spot(2, "flags"), flags_view, notice_list)
                .map_err(FunctionFailure::OperationFailed)?
        }
        None => 0,
    };
    let mut prefix_buffer = ValueBuffer::default();
    let prefix_bytes = match argument_views[2] {
        Some(ValueView::TextBytes(prefix_bytes)) => Some(prefix_bytes),
        Some(prefix_view) if is_strict || matches!(prefix_view, ValueView::ArrayItems(_)) => {
            return Err(refuse_type(create_spot(3, "prefix"), "string", prefix_view));
        }
        Some(prefix_view) => Some(convert_to_text_argument(
            create_spot(3, "prefix"),
            prefix_view,
            &mut prefix_buffer,
            notice_list,
        )),
        None => None,
    };
    extract_checked(array_view, extract_flags, prefix_bytes, scope_variables)
}

/// [`extract_variables`] of an array, with the number its flags are and
/// the bytes of its prefix, when it is given one: what a call with an
/// array, a whole number and a string asks for, with nothing to change
/// into another type and so no message of a change.
#[inline(always)]
pub fn extract_checked<Scope: ScopeVariables>(
    array_view: ArrayView<'_>,
    extract_flags: i64,
    prefix_bytes: Option<&[u8]>,
    scope_variables: &mut Scope,
) -> Result<i64, FunctionFailure<'static>> {
    let extract_mode = *EXTRACT_MODE_ITEMS
        .get((extract_flags & 0xFF) as usize)
        .ok_or(FunctionFailure::WrongExtractFlags)?;
    let takes_prefix = matches!(
        extract_mode,
        ExtractMode::PrefixSame
            | ExtractMode::PrefixAll
            | ExtractMode::PrefixInvalid
            | ExtractMode::PrefixIfExists
    );
    if takes_prefix && prefix_bytes.is_none() {
        return Err(FunctionFailure::MissingPrefix);
    }
    let prefix_bytes = prefix_bytes.unwrap_or_default();
    if !prefix_bytes.is_empty() && !is_variable_name(prefix_bytes) {
        return Err(FunctionFailure::WrongPrefix);
    }
    if extract_flags & REFERENCE_FLAG != 0 {
        return Err(FunctionFailure::MissingForm("extract() with EXTR_REFS"));
    }
    extract_items(array_view, extract_mode, prefix_bytes, scope_variables)
        .map_err(ScopeFailure::create_call_failure)
}

/// The most elements [`extract_named_places`] takes.
const MAX_QUICK_ELEMENTS: usize = 16;

/// `extract` the quick way, all of it or none: `None`, with nothing
/// written, unless the flags and the prefix are ones PHP takes with no
/// message, every key of the array is the name, after the prefix where
/// there is one, of a variable the scope's code names by a plain name
/// ([`find_hinted_place`]), none of them is the variable at `own_place`
/// (the array's own, which a write would take away from under the
/// walk), and the elements are few. A call it refuses runs as written,
/// with PHP's messages. `keep_place` is shown each element's place in the
/// array's order, its key and the place of its variable, as they are
/// found.
#[inline(always)]
pub fn extract_named_places<Scope: ScopeVariables>(
    array_view: ArrayView<'_>,
    extract_flags: i64,
    prefix_bytes: Option<&[u8]>,
    own_place: usize,
    scope_variables: &mut Scope,
    mut keep_place: impl FnMut(usize, &KeyText, usize),
) -> Option<i64> {
    let extract_mode = *EXTRACT_MODE_ITEMS.get(usize::try_from(extract_flags).ok()?)?;
    let (first_part, middle_part): (&[u8], &[u8]) = match extract_mode {
        ExtractMode::OverwriteValue | ExtractMode::SkipExisting | ExtractMode::IfExists => {
            (&[], &[])
        }
        ExtractMode::PrefixInvalid => {
            prefix_bytes?;
            (&[], &[])
        }
        ExtractMode::PrefixAll => (prefix_bytes?, b"_"),
        ExtractMode::PrefixSame | ExtractMode::PrefixIfExists => return None,
    };
    if prefix_bytes
        .is_some_and(|prefix_bytes| !prefix_bytes.is_empty() && !is_variable_name(prefix_bytes))
    {
        return None;
    }
    // Where each element is and where it goes, found before any is
    // written.
    let mut place_items = [(0u16, 0u16); MAX_QUICK_ELEMENTS];
    let mut element_count = 0;
    let mut next_place = 0;
    while let Some((place_index, _, place_key)) = array_view.find_walked_place(next_place) {
        next_place = place_index + 1;
        let key_text = place_key.err()?;
        let key_bytes = key_text.find_bytes();
        if key_bytes.is_empty() || element_count == MAX_QUICK_ELEMENTS {
            return None;
        }
        let variable_place =
            find_hinted_place(scope_variables, [first_part, middle_part, key_bytes])?;
        if variable_place == own_place {
            return None;
        }
        keep_place(element_count, key_text, variable_place);
        place_items[element_count] = (
            u16::try_from(place_index).ok()?,
            u16::try_from(variable_place).ok()?,
        );
        element_count += 1;
    }
    let mut variable_count = 0;
    for &(place_index, variable_place) in &place_items[..element_count] {
        let item_value = array_view.find_place_value(usize::from(place_index))?;
        let variable_place = usize::from(variable_place);
        let is_written = match extract_mode {
            ExtractMode::SkipExisting => !scope_variables.has_place_value(variable_place),
            ExtractMode::IfExists => scope_variables.has_place_value(variable_place),
            _ => true,
        };
        if is_written {
            // A write at a place gives no failure, in either scope.
            scope_variables
                .write_place(variable_place, item_value)
                .ok()?;
            variable_count += 1;
        }
    }
    Some(variable_count)
}

/// The elements of `extract`'s array, one after the other. An element
/// whose key is the name, after the prefix where there is one, of a
/// variable the scope's code names by a plain name is written at once
/// ([`find_hinted_place`]); every other goes through [`extract_slowly`].
fn extract_items<Scope: ScopeVariables>(
    array_view: ArrayView<'_>,
    extract_mode: ExtractMode,
    prefix_bytes: &[u8],
    scope_variables: &mut Scope,
) -> Result<i64, ScopeFailure> {
    // What comes before the key in the variable's name: nothing, or the
    // prefix and `_`. `None` for the ways that look at two names.
    let start_parts: Option<(&[u8], &[u8])> = match extract_mode {
        ExtractMode::OverwriteValue
        | ExtractMode::SkipExisting
        | ExtractMode::IfExists
        | ExtractMode::PrefixInvalid => Some((&[], &[])),
        ExtractMode::PrefixAll => Some((prefix_bytes, b"_")),
        ExtractMode::PrefixSame | ExtractMode::PrefixIfExists => None,
    };
    let mut variable_count = 0;
    let mut next_place = 0;
    while let Some((place_index, item_value, place_key)) = array_view.find_walked_place(next_place)
    {
        next_place = place_index + 1;
        let array_key = match place_key {
            Ok(key_number) => ArrayKey::WholeNumber(key_number),
            Err(key_text) => ArrayKey::TextKey(key_text.find_bytes()),
        };
        if let (Some((first_part, middle_part)), ArrayKey::TextKey(key_bytes)) =
            (start_parts, array_key)
            && !key_bytes.is_empty()
            && let Some(variable_place) =
                find_hinted_place(scope_variables, [first_part, middle_part, key_bytes])
        {
            let is_written = match extract_mode {
                ExtractMode::SkipExisting => !scope_variables.has_place_value(variable_place),
                ExtractMode::IfExists => scope_variables.has_place_value(variable_place),
                _ => true,
            };
            if is_written {
                scope_variables.write_place(variable_place, item_value)?;
                variable_count += 1;
            }
            continue;
        }
        if extract_slowly(
            array_key,
            item_value,
            (extract_mode, prefix_bytes),
            scope_variables,
        )? {
            variable_count += 1;
        }
    }
    Ok(variable_count)
}

/// One element of `extract`'s array, by PHP's rules for every key and
/// every way: whether it became a variable.
#[inline(never)]
fn extract_slowly<Scope: ScopeVariables>(
    array_key: ArrayKey<'_>,
    item_value: &ItemValue,
    (extract_mode, prefix_bytes): (ExtractMode, &[u8]),
    scope_variables: &mut Scope,
) -> Result<bool, ScopeFailure> {
    let mut digit_buffer = [0; 20];
    let (key_bytes, is_number) = match array_key {
        ArrayKey::TextKey(key_bytes) => (key_bytes, false),
        ArrayKey::WholeNumber(key_number) => (format_integer(key_number, &mut digit_buffer), true),
    };
    let is_this = !is_number && key_bytes == b"this";
    let is_valid = !is_number && is_variable_name(key_bytes);
    // Whether the element's variable has the prefix; `None`: it has no
    // variable.
    let has_prefix = match extract_mode {
        ExtractMode::OverwriteValue => (is_valid
            && (key_bytes != GLOBALS_NAME
                || scope_variables.find_state(key_bytes)? == VariableState::MissingName))
            .then_some(false),
        ExtractMode::SkipExisting => (is_valid
            && !is_this
            && scope_variables.find_state(key_bytes)? != VariableState::HasValue)
            .then_some(false),
        ExtractMode::IfExists => (is_valid
            && key_bytes != GLOBALS_NAME
            && scope_variables.find_state(key_bytes)? == VariableState::HasValue)
            .then_some(false),
        ExtractMode::PrefixAll => (is_number || !key_bytes.is_empty()).then_some(true),
        ExtractMode::PrefixInvalid => Some(!is_valid || is_this),
        ExtractMode::PrefixSame if is_number || key_bytes.is_empty() => None,
        ExtractMode::PrefixSame => match scope_variables.find_state(key_bytes)? {
            VariableState::HasValue => Some(true),
            VariableState::NoValue => Some(false),
            VariableState::MissingName => is_valid.then_some(is_this),
        },
        ExtractMode::PrefixIfExists if is_number => None,
        ExtractMode::PrefixIfExists => match scope_variables.find_state(key_bytes)? {
            VariableState::HasValue => Some(true),
            VariableState::NoValue => Some(false),
            VariableState::MissingName => None,
        },
    };
    match has_prefix {
        None => return Ok(false),
        Some(false) => scope_variables.write_value(key_bytes, item_value)?,
        Some(true) => {
            // The prefix, `_` and the key: on the stack when they are
            // short.
            let mut short_name = [0; SHORT_NAME_SIZE];
            let prefix_length = prefix_bytes.len() + 1;
            let name_length = prefix_length + key_bytes.len();
            let long_name;
            let joined_name = if name_length <= SHORT_NAME_SIZE {
                short_name[..prefix_bytes.len()].copy_from_slice(prefix_bytes);
                short_name[prefix_bytes.len()] = b'_';
                short_name[prefix_length..name_length].copy_from_slice(key_bytes);
                &short_name[..name_length]
            } else {
                long_name = Scope::join_name([prefix_bytes, b"_", key_bytes])?;
                long_name.as_ref()
            };
            if !is_variable_name(joined_name) {
                return Ok(false);
            }
            scope_variables.write_value(joined_name, item_value)?;
        }
    }
    Ok(true)
}

/// The `bool` `get_defined_functions` or `get_defined_constants` is given.
pub fn read_flag_argument(
    function_name: &'static str,
    parameter_name: &'static str,
    flag_view: Option<ValueView<'_>>,
    notice_list: &NoticeList,
) -> bool {
    let Some(flag_view) = flag_view else {
        return false;
    };
    if flag_view == ValueView::NullValue {
        let argument_spot = ArgumentSpot {
            function_name,
            argument_number: 1,
            parameter_name,
        };
        notice_list.add_notice(ValueNotice::NullArgument(argument_spot, "bool"));
    }
    convert_to_boolean(flag_view)
}

/// What PHP says when `get_defined_functions` is given a value.
pub const FUNCTION_FLAG_MESSAGE: &str =
    "get_defined_functions(): The $exclude_disabled parameter has no effect since PHP 8.0";

/// The constants of PHP's that nphp has a value for, in PHP's order, by
/// the group `get_defined_constants(true)` puts them in: the group's name
/// and how many of them it has.
const CONSTANT_GROUP_ITEMS: [(&str, usize); 2] = [("Core", 26), ("standard", 20)];
const LISTED_CONSTANT_ITEMS: [&str; 46] = [
    "E_ERROR",
    "E_WARNING",
    "E_PARSE",
    "E_NOTICE",
    "E_CORE_ERROR",
    "E_CORE_WARNING",
    "E_COMPILE_ERROR",
    "E_COMPILE_WARNING",
    "E_USER_ERROR",
    "E_USER_WARNING",
    "E_USER_NOTICE",
    "E_STRICT",
    "E_RECOVERABLE_ERROR",
    "E_DEPRECATED",
    "E_USER_DEPRECATED",
    "E_ALL",
    "TRUE",
    "FALSE",
    "NULL",
    "PHP_EOL",
    "PHP_INT_MAX",
    "PHP_INT_MIN",
    "PHP_FLOAT_DIG",
    "PHP_FLOAT_EPSILON",
    "PHP_FLOAT_MAX",
    "PHP_FLOAT_MIN",
    "EXTR_OVERWRITE",
    "EXTR_SKIP",
    "EXTR_PREFIX_SAME",
    "EXTR_PREFIX_ALL",
    "EXTR_PREFIX_INVALID",
    "EXTR_PREFIX_IF_EXISTS",
    "EXTR_IF_EXISTS",
    "EXTR_REFS",
    "SORT_REGULAR",
    "SORT_NUMERIC",
    "SORT_STRING",
    "SORT_LOCALE_STRING",
    "SORT_NATURAL",
    "SORT_FLAG_CASE",
    "CASE_LOWER",
    "CASE_UPPER",
    "COUNT_NORMAL",
    "COUNT_RECURSIVE",
    "INF",
    "NAN",
];

/// The value of one of [`LISTED_CONSTANT_ITEMS`].
fn find_listed_value(constant_name: &str) -> Option<ValueView<'static>> {
    match constant_name {
        "TRUE" => Some(ValueView::BooleanValue(true)),
        "FALSE" => Some(ValueView::BooleanValue(false)),
        "NULL" => Some(ValueView::NullValue),
        // Deprecated: read by its name it is a message nphp doesn't have.
        "E_STRICT" => Some(ValueView::IntegerNumber(2048)),
        _ => find_level_constant(constant_name.as_bytes())
            .map(ValueView::IntegerNumber)
            .or_else(|| find_number_constant(constant_name.as_bytes())),
    }
}

/// `get_defined_constants(categorize)`: `add_own_items` puts those the
/// script made in the array it is given, in the order they were made.
pub fn list_constants(
    is_grouped: bool,
    mut add_own_items: impl FnMut(&mut ArrayValue) -> Result<(), ArrayFailure>,
) -> Result<ArrayValue, ArrayFailure> {
    let create_table = |room_count| {
        ArrayValue::create_with_room(true, room_count).ok_or(ArrayFailure::MemoryShortage)
    };
    let mut result_array = create_table(if is_grouped {
        CONSTANT_GROUP_ITEMS.len() + 1
    } else {
        LISTED_CONSTANT_ITEMS.len()
    })?;
    let mut group_start = 0;
    for (group_name, group_count) in CONSTANT_GROUP_ITEMS {
        let group_names = &LISTED_CONSTANT_ITEMS[group_start..group_start + group_count];
        group_start += group_count;
        let mut group_array = match is_grouped {
            true => Some(create_table(group_count)?),
            false => None,
        };
        let filled_array = group_array.as_mut().unwrap_or(&mut result_array);
        for constant_name in group_names {
            let Some(value_view) = find_listed_value(constant_name) else {
                continue;
            };
            let item_value = create_plain_item(value_view).ok_or(ArrayFailure::MemoryShortage)?;
            add_named_item(filled_array, constant_name.as_bytes(), item_value)?;
        }
        if let Some(group_array) = group_array {
            add_named_item(
                &mut result_array,
                group_name.as_bytes(),
                ItemValue::create_array(group_array),
            )?;
        }
    }
    if !is_grouped {
        add_own_items(&mut result_array)?;
        return Ok(result_array);
    }
    let mut own_array = ArrayValue::create_empty();
    add_own_items(&mut own_array)?;
    if own_array.find_view().count_elements() > 0 {
        add_named_item(
            &mut result_array,
            b"user",
            ItemValue::create_array(own_array),
        )?;
    }
    Ok(result_array)
}

/// A new value of an array that is itself no array.
fn create_plain_item(value_view: ValueView<'_>) -> Option<ItemValue> {
    Some(match value_view {
        ValueView::NullValue | ValueView::ArrayItems(_) => ItemValue::NULL_VALUE,
        ValueView::ClosureItem(closure_view) => {
            ItemValue::create_closure(closure_view.share_closure())
        }
        ValueView::BooleanValue(boolean_value) => ItemValue::create_boolean(boolean_value),
        ValueView::IntegerNumber(integer_value) => {
            ItemValue::create_number(NumberValue::IntegerNumber(integer_value))
        }
        ValueView::FloatNumber(float_value) => {
            ItemValue::create_number(NumberValue::FloatNumber(float_value))
        }
        ValueView::TextBytes(text_bytes) => create_text_item(text_bytes)?,
    })
}

/// A new string of an array.
pub fn create_text_item(text_bytes: &[u8]) -> Option<ItemValue> {
    ItemValue::create_filled(text_bytes.len(), |item_bytes| {
        item_bytes.copy_from_slice(text_bytes);
        text_bytes.len()
    })
}

/// `get_defined_functions()`: PHP's own names (those nphp doesn't have
/// yet too, as `php` lists them), then the script's, in lower case, which
/// `add_own_names` adds in the order they were declared.
pub fn list_functions(
    add_own_names: impl FnOnce(&mut ArrayValue) -> Result<(), ArrayFailure>,
) -> Result<ArrayValue, ArrayFailure> {
    // Each line is a name, the last one too. As bytes: the lines of a `str`
    // are found by code that knows every character.
    let internal_names = name_lists::view_function_names();
    let name_items = || internal_names.split_inclusive(|&name_byte| name_byte == b'\n');
    let mut internal_list = ArrayValue::create_with_room(false, name_items().count())
        .ok_or(ArrayFailure::MemoryShortage)?;
    for name_line in name_items() {
        add_listed_text(&mut internal_list, name_line.trim_ascii_end())?;
    }
    let mut own_list = ArrayValue::create_empty();
    add_own_names(&mut own_list)?;
    let mut result_array =
        ArrayValue::create_with_room(true, 2).ok_or(ArrayFailure::MemoryShortage)?;
    add_named_item(
        &mut result_array,
        b"internal",
        ItemValue::create_array(internal_list),
    )?;
    add_named_item(
        &mut result_array,
        b"user",
        ItemValue::create_array(own_list),
    )?;
    Ok(result_array)
}

/// A string at the end of a list.
pub fn add_listed_text(text_list: &mut ArrayValue, text_bytes: &[u8]) -> Result<(), ArrayFailure> {
    text_list.append_item(create_text_item(text_bytes).ok_or(ArrayFailure::MemoryShortage)?)
}

#[cfg(all(test, not(nphp_runtime)))]
mod tests {
    use super::{CONSTANT_GROUP_ITEMS, LISTED_CONSTANT_ITEMS, find_listed_value, is_variable_name};

    #[test]
    fn list_constants_with_values() {
        let listed_count: usize = CONSTANT_GROUP_ITEMS
            .iter()
            .map(|(_, group_count)| group_count)
            .sum();
        assert_eq!(listed_count, LISTED_CONSTANT_ITEMS.len());
        for constant_name in LISTED_CONSTANT_ITEMS {
            assert!(
                find_listed_value(constant_name).is_some(),
                "{constant_name}"
            );
        }
    }

    #[test]
    fn check_variable_names() {
        for valid_name in ["a", "_", "a1", "\u{e9}", "__9"] {
            assert!(is_variable_name(valid_name.as_bytes()), "{valid_name}");
        }
        for invalid_name in ["", "1", "a-b", "a b", "a\0"] {
            assert!(!is_variable_name(invalid_name.as_bytes()), "{invalid_name}");
        }
    }
}
