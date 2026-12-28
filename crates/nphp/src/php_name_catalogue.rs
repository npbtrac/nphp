//! The names of PHP 8.5.13 for `nphp check`: each function, class,
//! constant and setting of its core and of the extensions php-src
//! bundles, with the extension it belongs to, and whether nphp has it.
//!
//! The names are in `php_name_catalogue.txt`, which
//! `crates/nphp/write_php_names.py` writes from php-src. What nphp has is
//! asked of the tables nphp itself runs scripts with, so a function nphp
//! learns leaves `nphp check`'s list with no change here.

use std::collections::HashMap;

use crate::extension_registry::{find_constant, find_function_name, find_setting};
use crate::php_messages::find_level_constant;
use crate::php_settings::{OwnSetting, find_php_setting};
use crate::value_rules::{OWN_FUNCTION_ITEMS, find_number_constant};

/// The catalogue, in a part of the program of its own: Linux maps a
/// program's file 64 KiB at a time around each page that is used, so
/// between the values scripts use it would make every script hold more
/// memory.
#[unsafe(link_section = "nphp_php_names")]
static CATALOGUE_BYTES: [u8; include_bytes!("php_name_catalogue.txt").len()] =
    *include_bytes!("php_name_catalogue.txt");

/// The classes of PHP that nphp has. It has none yet, and so no table of
/// them; `agrees_with_reader` (below) asks nphp's own reader about each of
/// PHP's classes and fails when this is not what it takes.
const OWN_CLASS_ITEMS: [&str; 0] = [];

/// What a name of PHP's names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PhpNameKind {
    FunctionName,
    /// A class, an interface, a trait or an enum.
    ClassName,
    ConstantName,
    IniSetting,
}

impl PhpNameKind {
    pub const ALL_KINDS: [PhpNameKind; 4] = [
        PhpNameKind::FunctionName,
        PhpNameKind::ClassName,
        PhpNameKind::ConstantName,
        PhpNameKind::IniSetting,
    ];

    /// The kind of one name, as the list prints it.
    pub fn find_kind_word(self) -> &'static str {
        match self {
            PhpNameKind::FunctionName => "function",
            PhpNameKind::ClassName => "class",
            PhpNameKind::ConstantName => "constant",
            PhpNameKind::IniSetting => "setting",
        }
    }

    /// The kind of several, as in the catalogue's headings.
    pub fn find_plural_word(self) -> &'static str {
        match self {
            PhpNameKind::FunctionName => "functions",
            PhpNameKind::ClassName => "classes",
            PhpNameKind::ConstantName => "constants",
            PhpNameKind::IniSetting => "settings",
        }
    }
}

/// A name of PHP's, by its place in the catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PhpNameNumber(pub u32);

/// One name of the catalogue.
#[derive(Debug, Clone, Copy)]
pub struct CatalogueName {
    pub php_name: &'static str,
    pub name_kind: PhpNameKind,
    /// The extension it belongs to, by its place among them.
    pub extension_number: u16,
}

/// The catalogue, to look names up in.
pub struct NameCatalogue {
    pub name_items: Vec<CatalogueName>,
    /// The extensions, in the catalogue's order: PHP's core first, the
    /// programs that run PHP last.
    pub extension_names: Vec<&'static str>,
    /// The names of functions and classes in lower case, as PHP doesn't
    /// look at their case; the others as they are.
    number_map: HashMap<(PhpNameKind, Box<[u8]>), PhpNameNumber>,
}

impl NameCatalogue {
    pub fn read_catalogue() -> NameCatalogue {
        let mut name_catalogue = NameCatalogue {
            name_items: Vec::new(),
            extension_names: Vec::new(),
            number_map: HashMap::new(),
        };
        let mut name_kind = PhpNameKind::FunctionName;
        let catalogue_text = std::str::from_utf8(&CATALOGUE_BYTES).unwrap_or_default();
        for catalogue_line in catalogue_text.lines() {
            if catalogue_line.starts_with('#') {
                continue;
            }
            let heading_parts = catalogue_line
                .strip_prefix('[')
                .and_then(|heading_text| heading_text.strip_suffix(']'))
                .and_then(|heading_text| heading_text.split_once(": "));
            if let Some((extension_name, plural_word)) = heading_parts {
                if name_catalogue.extension_names.last() != Some(&extension_name) {
                    name_catalogue.extension_names.push(extension_name);
                }
                name_kind = PhpNameKind::ALL_KINDS
                    .into_iter()
                    .find(|name_kind| name_kind.find_plural_word() == plural_word)
                    .unwrap_or(name_kind);
                continue;
            }
            let name_number = PhpNameNumber(name_catalogue.name_items.len() as u32);
            let name_key = create_name_key(name_kind, catalogue_line.as_bytes());
            name_catalogue
                .number_map
                .insert((name_kind, name_key), name_number);
            name_catalogue.name_items.push(CatalogueName {
                php_name: catalogue_line,
                name_kind,
                extension_number: name_catalogue.extension_names.len() as u16 - 1,
            });
        }
        name_catalogue
    }

    /// The name of PHP's that `full_name` (with its namespace, and no `\`
    /// before it) is.
    pub fn find_name(&self, name_kind: PhpNameKind, full_name: &[u8]) -> Option<PhpNameNumber> {
        // Longer than any name of PHP's: nothing to copy.
        if full_name.len() > LONGEST_NAME_LENGTH {
            return None;
        }
        self.number_map
            .get(&(name_kind, create_name_key(name_kind, full_name)))
            .copied()
    }

    /// The extension of this name, in any case, as `extension_loaded`
    /// takes it.
    pub fn find_extension(&self, extension_name: &[u8]) -> Option<u16> {
        self.extension_names
            .iter()
            .position(|known_name| known_name.as_bytes().eq_ignore_ascii_case(extension_name))
            .map(|extension_index| extension_index as u16)
    }

    pub fn get_name(&self, name_number: PhpNameNumber) -> CatalogueName {
        self.name_items[name_number.0 as usize]
    }

    /// Whether nphp has the name: a function it can call, a class its
    /// reader takes, a constant whose value it knows, a setting a script
    /// can change.
    pub fn is_name_present(&self, name_number: PhpNameNumber) -> bool {
        let catalogue_name = self.get_name(name_number);
        let name_bytes = catalogue_name.php_name.as_bytes();
        match catalogue_name.name_kind {
            PhpNameKind::FunctionName => {
                OWN_FUNCTION_ITEMS
                    .iter()
                    .any(|(own_name, _)| own_name.as_bytes().eq_ignore_ascii_case(name_bytes))
                    || find_function_name(catalogue_name.php_name).is_some()
            }
            PhpNameKind::ClassName => OWN_CLASS_ITEMS.contains(&catalogue_name.php_name),
            PhpNameKind::ConstantName => {
                find_level_constant(name_bytes).is_some()
                    || find_number_constant(name_bytes).is_some()
                    || find_constant(name_bytes).is_some()
            }
            PhpNameKind::IniSetting => {
                OwnSetting::find_own_setting(name_bytes).is_some()
                    || find_setting(name_bytes).is_some()
            }
        }
    }

    /// Whether nphp gives PHP's value of a setting that a script only
    /// asks for (`ini_get`): it does for all of the core's, also those it
    /// can't change yet.
    pub fn is_setting_readable(&self, name_number: PhpNameNumber) -> bool {
        self.is_name_present(name_number)
            || find_php_setting(self.get_name(name_number).php_name.as_bytes()).is_some()
    }
}

/// Longer than every name of the catalogue.
const LONGEST_NAME_LENGTH: usize = 80;

fn create_name_key(name_kind: PhpNameKind, full_name: &[u8]) -> Box<[u8]> {
    match name_kind {
        PhpNameKind::FunctionName | PhpNameKind::ClassName => full_name.to_ascii_lowercase(),
        PhpNameKind::ConstantName | PhpNameKind::IniSetting => full_name.to_vec(),
    }
    .into_boxed_slice()
}

#[cfg(test)]
mod php_name_catalogue_tests {
    use std::rc::Rc;

    use super::{LONGEST_NAME_LENGTH, NameCatalogue, OWN_CLASS_ITEMS, PhpNameKind, PhpNameNumber};
    use crate::name_lists::SETTING_ITEMS;
    use crate::scope_names::ScopeNames;
    use crate::script_reader::read_eval_code;
    use crate::value_rules::OWN_FUNCTION_ITEMS;

    /// Every name is found again, by its own name, and only by it.
    #[test]
    fn finds_every_name() {
        let name_catalogue = NameCatalogue::read_catalogue();
        assert!(name_catalogue.name_items.len() > 6000);
        assert_eq!(
            name_catalogue.number_map.len(),
            name_catalogue.name_items.len(),
            "a name is in the catalogue twice"
        );
        for (name_index, catalogue_name) in name_catalogue.name_items.iter().enumerate() {
            assert!(catalogue_name.php_name.len() < LONGEST_NAME_LENGTH);
            assert_eq!(
                name_catalogue
                    .find_name(catalogue_name.name_kind, catalogue_name.php_name.as_bytes()),
                Some(PhpNameNumber(name_index as u32))
            );
        }
        let find_name =
            |name_kind, name_bytes| name_catalogue.find_name(name_kind, name_bytes).is_some();
        assert!(find_name(PhpNameKind::FunctionName, b"STRLEN"));
        assert!(find_name(PhpNameKind::ClassName, b"dom\\document"));
        assert!(!find_name(PhpNameKind::ConstantName, b"php_eol"));
        assert!(!find_name(PhpNameKind::FunctionName, b"add_tax"));
    }

    /// The catalogue has all of what nphp has: a function or a setting
    /// nphp learns is in it.
    #[test]
    fn knows_what_nphp_has() {
        let name_catalogue = NameCatalogue::read_catalogue();
        for (own_name, _) in OWN_FUNCTION_ITEMS {
            let name_number = name_catalogue
                .find_name(PhpNameKind::FunctionName, own_name.as_bytes())
                .unwrap_or_else(|| panic!("{own_name} is not in the catalogue"));
            assert!(name_catalogue.is_name_present(name_number), "{own_name}");
        }
        let name_number = name_catalogue.find_name(PhpNameKind::FunctionName, b"extension_loaded");
        assert!(name_number.is_some_and(|name_number| name_catalogue.is_name_present(name_number)));
        for setting_line in SETTING_ITEMS.lines() {
            let setting_name = setting_line.split('\t').next().expect("a name");
            assert!(
                name_catalogue
                    .find_name(PhpNameKind::IniSetting, setting_name.as_bytes())
                    .is_some(),
                "{setting_name} is not in the catalogue"
            );
        }
    }

    /// [`OWN_CLASS_ITEMS`] is what nphp's reader takes `new` of: a class
    /// nphp learns must be added to it, or this fails.
    #[test]
    fn agrees_with_reader() {
        for catalogue_name in NameCatalogue::read_catalogue().name_items {
            if catalogue_name.name_kind != PhpNameKind::ClassName {
                continue;
            }
            let class_code = format!("new \\{};", catalogue_name.php_name);
            let is_taken = read_eval_code(
                class_code.as_bytes(),
                "nphp check",
                "nphp check",
                (&Rc::new(ScopeNames::default()), false),
                &mut |_| false,
            )
            .is_ok();
            assert_eq!(
                OWN_CLASS_ITEMS.contains(&catalogue_name.php_name),
                is_taken,
                "{}: OWN_CLASS_ITEMS is not what nphp's reader takes",
                catalogue_name.php_name
            );
        }
    }
}
