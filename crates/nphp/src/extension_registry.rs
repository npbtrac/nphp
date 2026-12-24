//! The extensions nphp has (`extensions.txt`, which `build.rs` puts in
//! `extension_list.rs`): their functions, constants and settings by name
//! (epic 34, story 1).
//!
//! nphp's readers and the piece of a compiled program for `eval` need only
//! the names; the functions themselves are linked into nphp alone.

use nphp_extension::{ConstantDescription, ConstantValue, Extension, SettingDescription};

use crate::value_rules::{NameFilter, ValueView};

/// The numbers of the extensions' functions, as a call by name finds
/// them: this one and up, in the order of [`FUNCTION_NAMES`].
#[cfg(not(nphp_runtime))]
pub const EXTENSION_FUNCTION_BASE: i64 = 1 << 32;

/// A function, by its place in the order of all.
pub type FunctionIndex = u16;

macro_rules! list_extensions {
    ($($crate_name:ident)*) => {
        /// How many functions, constants and settings there are.
        pub const FUNCTION_COUNT: usize =
            0 $(+ <$crate_name::ExtensionEntry as Extension>::FUNCTION_ITEMS.len())*;
        const CONSTANT_COUNT: usize =
            0 $(+ <$crate_name::ExtensionEntry as Extension>::CONSTANT_ITEMS.len())*;
        pub const SETTING_COUNT: usize =
            0 $(+ <$crate_name::ExtensionEntry as Extension>::SETTING_ITEMS.len())*;

        /// The name of each function, in the order of the extensions.
        const FUNCTION_NAMES: [&str; FUNCTION_COUNT] = {
            let mut function_names = [""; FUNCTION_COUNT];
            let mut name_count = 0;
            $({
                let function_items = <$crate_name::ExtensionEntry as Extension>::FUNCTION_ITEMS;
                let mut item_index = 0;
                while item_index < function_items.len() {
                    function_names[name_count] = function_items[item_index].function_name;
                    name_count += 1;
                    item_index += 1;
                }
            })*
            function_names
        };

        /// Every constant of the extensions.
        pub static CONSTANT_ITEMS: [&ConstantDescription; CONSTANT_COUNT] = {
            let mut constant_items: [Option<&ConstantDescription>; CONSTANT_COUNT] =
                [None; CONSTANT_COUNT];
            let mut item_count = 0;
            $({
                let extension_items = <$crate_name::ExtensionEntry as Extension>::CONSTANT_ITEMS;
                let mut item_index = 0;
                while item_index < extension_items.len() {
                    constant_items[item_count] = Some(&extension_items[item_index]);
                    item_count += 1;
                    item_index += 1;
                }
            })*
            unwrap_items(constant_items)
        };

        /// Every setting of the extensions.
        pub static SETTING_ITEMS: [&SettingDescription; SETTING_COUNT] = {
            let mut setting_items: [Option<&SettingDescription>; SETTING_COUNT] =
                [None; SETTING_COUNT];
            let mut item_count = 0;
            $({
                let extension_items = <$crate_name::ExtensionEntry as Extension>::SETTING_ITEMS;
                let mut item_index = 0;
                while item_index < extension_items.len() {
                    check_setting(&extension_items[item_index]);
                    setting_items[item_count] = Some(&extension_items[item_index]);
                    item_count += 1;
                    item_index += 1;
                }
            })*
            unwrap_items(setting_items)
        };

        /// The extensions, in the order of `extensions.txt`.
        #[cfg(not(nphp_runtime))]
        pub static EXTENSION_ITEMS: &[ExtensionFacts] = &{
            let mut first_function = 0;
            let mut first_setting = 0;
            [$({
                let extension_facts =
                    ExtensionFacts::create_facts::<$crate_name::ExtensionEntry>(
                        stringify!($crate_name),
                        first_function,
                        first_setting,
                    );
                first_function += extension_facts.function_count;
                first_setting += extension_facts.setting_count;
                let _ = (first_function, first_setting);
                extension_facts
            }),*]
        };

        /// Each function's facts and entries, in the same order as its name.
        #[cfg(not(nphp_runtime))]
        pub static FUNCTION_ENTRIES: [FunctionEntry; FUNCTION_COUNT] = {
            let mut function_entries = [const { None }; FUNCTION_COUNT];
            let mut entry_count = 0;
            let mut extension_index = 0;
            $({
                let place_items =
                    crate::extension_calls::FunctionTable::<$crate_name::ExtensionEntry>::PLACE_ITEMS;
                let function_count =
                    <$crate_name::ExtensionEntry as Extension>::FUNCTION_ITEMS.len();
                let mut function_index = 0;
                while function_index < function_count {
                    if let Some(function_facts) = place_items[function_index] {
                        function_entries[entry_count] = Some(FunctionEntry {
                            function_facts,
                            extension_index,
                            function_index: function_index as u32,
                            listed_routine:
                                crate::extension_calls::call_listed::<$crate_name::ExtensionEntry>,
                            short_routine: function_facts.short_routine,
                        });
                    }
                    entry_count += 1;
                    function_index += 1;
                }
                extension_index += 1;
            })*
            let _ = (entry_count, extension_index);
            unwrap_items(function_entries)
        };
    };
}

include!(concat!(env!("OUT_DIR"), "/extension_list.rs"));

/// The items, all of which are there.
const fn unwrap_items<Item: Copy, const ITEM_COUNT: usize>(
    kept_items: [Option<Item>; ITEM_COUNT],
) -> [Item; ITEM_COUNT] {
    // An array of no items needs no first one.
    let mut item_places = [const { core::mem::MaybeUninit::<Item>::uninit() }; ITEM_COUNT];
    let mut item_index = 0;
    while item_index < ITEM_COUNT {
        match kept_items[item_index] {
            Some(kept_item) => item_places[item_index] = core::mem::MaybeUninit::new(kept_item),
            None => panic!("every item is there"),
        }
        item_index += 1;
    }
    // Safety: each place was just written, or nphp doesn't build.
    unsafe { (&raw const item_places).cast::<[Item; ITEM_COUNT]>().read() }
}

/// Stops the build of nphp for a setting that breaks the rule of settings:
/// what a script can change is read while it runs.
const fn check_setting(setting_description: &SettingDescription) {
    use nphp_extension::{SettingAccess, SettingRule};
    assert!(
        !matches!(
            (
                setting_description.setting_access,
                setting_description.setting_rule
            ),
            (SettingAccess::ScriptToo, SettingRule::FixedWhenCompiling)
        ),
        "a setting a script can change is read while it runs"
    );
}

/// The functions in the order of their names, for a search.
static SORTED_FUNCTIONS: [FunctionIndex; FUNCTION_COUNT] = {
    let mut sorted_items = [0; FUNCTION_COUNT];
    let mut item_count = 0;
    while item_count < FUNCTION_COUNT {
        let mut place_index = item_count;
        while place_index > 0 {
            let earlier_name = FUNCTION_NAMES[sorted_items[place_index - 1] as usize];
            match compare_names(
                earlier_name.as_bytes(),
                FUNCTION_NAMES[item_count].as_bytes(),
            ) {
                core::cmp::Ordering::Less => break,
                core::cmp::Ordering::Equal => panic!("two functions have the same name"),
                core::cmp::Ordering::Greater => {}
            }
            sorted_items[place_index] = sorted_items[place_index - 1];
            place_index -= 1;
        }
        sorted_items[place_index] = item_count as FunctionIndex;
        item_count += 1;
    }
    sorted_items
};

const fn compare_names(left_name: &[u8], right_name: &[u8]) -> core::cmp::Ordering {
    let mut byte_index = 0;
    while byte_index < left_name.len() && byte_index < right_name.len() {
        if left_name[byte_index] != right_name[byte_index] {
            return if left_name[byte_index] < right_name[byte_index] {
                core::cmp::Ordering::Less
            } else {
                core::cmp::Ordering::Greater
            };
        }
        byte_index += 1;
    }
    if left_name.len() < right_name.len() {
        core::cmp::Ordering::Less
    } else if left_name.len() > right_name.len() {
        core::cmp::Ordering::Greater
    } else {
        core::cmp::Ordering::Equal
    }
}

/// Says at once, for most names, that no extension has a function of that
/// name.
static FUNCTION_FILTER: NameFilter = {
    let mut name_items = [("", 0); FUNCTION_COUNT];
    let mut item_index = 0;
    while item_index < FUNCTION_COUNT {
        name_items[item_index].0 = FUNCTION_NAMES[item_index];
        item_index += 1;
    }
    NameFilter::create_from_items(&name_items)
};

/// The function of this name, in lower case, when an extension has it.
pub fn find_lower_function(lower_name: &[u8]) -> Option<FunctionIndex> {
    if !FUNCTION_FILTER.may_have(lower_name) {
        return None;
    }
    SORTED_FUNCTIONS
        .binary_search_by(|&function_index| {
            FUNCTION_NAMES[usize::from(function_index)]
                .as_bytes()
                .cmp(lower_name)
        })
        .ok()
        .map(|place_index| SORTED_FUNCTIONS[place_index])
}

/// The function of this name, in any case, when an extension has it: its
/// name in lower case, as PHP shows it.
pub fn find_function_name(function_name: &str) -> Option<&'static str> {
    if !FUNCTION_FILTER.may_have(function_name.as_bytes()) {
        return None;
    }
    FUNCTION_NAMES
        .into_iter()
        .find(|known_name| known_name.eq_ignore_ascii_case(function_name))
}

/// The constant of this name, whose case counts, when an extension has it.
pub fn find_constant(constant_name: &[u8]) -> Option<&'static ConstantDescription> {
    CONSTANT_ITEMS
        .iter()
        .copied()
        .find(|constant_item| constant_item.constant_name.as_bytes() == constant_name)
}

/// The value of a constant.
pub fn view_constant(constant_item: &'static ConstantDescription) -> ValueView<'static> {
    match constant_item.constant_value {
        ConstantValue::NullValue => ValueView::NullValue,
        ConstantValue::BooleanValue(boolean_value) => ValueView::BooleanValue(boolean_value),
        ConstantValue::IntegerNumber(integer_value) => ValueView::IntegerNumber(integer_value),
        ConstantValue::FloatNumber(float_value) => ValueView::FloatNumber(float_value),
        ConstantValue::TextBytes(text_bytes) => ValueView::TextBytes(text_bytes),
    }
}

/// The setting of this name, by its index among all.
pub fn find_setting(setting_name: &[u8]) -> Option<usize> {
    SETTING_ITEMS
        .iter()
        .position(|setting_item| setting_item.setting_name.as_bytes() == setting_name)
}

/// The number a call by name has for a function; code from `eval` in a
/// compiled program has none, and asks the program.
#[cfg_attr(nphp_runtime, allow(unused_variables))]
pub fn find_function_number(lower_name: &[u8]) -> Option<i64> {
    #[cfg(not(nphp_runtime))]
    return find_lower_function(lower_name)
        .map(|function_index| EXTENSION_FUNCTION_BASE + i64::from(function_index));
    #[cfg(nphp_runtime)]
    None
}

#[cfg(not(nphp_runtime))]
pub use engine_entries::*;

/// What only nphp has: the functions themselves.
#[cfg(not(nphp_runtime))]
mod engine_entries {
    use nphp_extension::{Extension, ValueType};

    use super::{EXTENSION_FUNCTION_BASE, FUNCTION_COUNT, FUNCTION_ENTRIES, FunctionIndex};
    use crate::extension_calls::{FunctionFacts, ListedRoutine, ShortRoutine};
    use crate::value_types::TypeSet;

    /// An extension nphp has.
    pub struct ExtensionFacts {
        /// The library of its crate.
        pub crate_name: &'static str,
        pub extension_name: &'static str,
        /// Its functions and settings, among all.
        pub first_function: usize,
        pub function_count: usize,
        pub first_setting: usize,
        pub setting_count: usize,
        pub constant_items: &'static [nphp_extension::ConstantDescription],
    }

    impl ExtensionFacts {
        pub const fn create_facts<Extended: Extension>(
            crate_name: &'static str,
            first_function: usize,
            first_setting: usize,
        ) -> ExtensionFacts {
            ExtensionFacts {
                crate_name,
                extension_name: Extended::EXTENSION_NAME,
                first_function,
                function_count: Extended::FUNCTION_ITEMS.len(),
                first_setting,
                setting_count: Extended::SETTING_ITEMS.len(),
                constant_items: Extended::CONSTANT_ITEMS,
            }
        }
    }

    /// A function, and how it is called.
    #[derive(Clone, Copy)]
    pub struct FunctionEntry {
        pub function_facts: &'static FunctionFacts,
        pub extension_index: u32,
        /// Its index in its extension.
        pub function_index: u32,
        pub listed_routine: ListedRoutine,
        /// Its short entry ([`FunctionFacts::short_routine`]).
        pub short_routine: Option<ShortRoutine>,
    }

    impl FunctionEntry {
        /// The types of what it gives.
        pub fn find_returned_types(&self) -> TypeSet {
            let returned_type = self.function_facts.returned_type;
            if returned_type == ValueType::VOID_TYPE {
                return TypeSet::NULL_TYPE;
            }
            TypeSet::create_set(returned_type.find_number()).find_value_types()
        }
    }

    /// The function a number of a call by name is of; `None` for a number
    /// of another function.
    #[inline(always)]
    pub fn find_numbered_function(function_number: i64) -> Option<FunctionIndex> {
        let function_index = function_number.wrapping_sub(EXTENSION_FUNCTION_BASE) as u64;
        (function_index < FUNCTION_COUNT as u64).then_some(function_index as FunctionIndex)
    }

    pub fn find_entry(function_index: FunctionIndex) -> &'static FunctionEntry {
        &FUNCTION_ENTRIES[usize::from(function_index)]
    }

    /// The parameter of this name; one past the last for a value
    /// `...$values` takes by its name.
    pub fn find_parameter(function_index: FunctionIndex, parameter_name: &[u8]) -> Option<usize> {
        let function_facts = find_entry(function_index).function_facts;
        function_facts.parameter_items[..function_facts.count_single()]
            .iter()
            .position(|parameter_item| parameter_item.parameter_name.as_bytes() == parameter_name)
    }
}
