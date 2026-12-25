//! The names of PHP 8.5.13's own functions, constants and settings, for
//! both modes. A compiled program has these 39 KiB once: the piece of the
//! runtime for names has them, and the piece for `eval`, which no program
//! carries without that one, reads them there (`build.rs` gives it their
//! addresses).

/// The functions, in lower case, one a line, sorted: what `php -n` lists
/// with `get_defined_functions()`.
pub const FUNCTION_NAMES: &str = include_str!("php_function_names.txt");
/// The constants (`PHP_EOL`, `E_ALL`), one a line, sorted: what `php -n`
/// lists with `get_defined_constants()`.
pub const CONSTANT_NAMES: &str = include_str!("php_constant_names.txt");
/// The settings (`php -n`), one a line, sorted: the name, a tab, who may
/// change it (the bits of `php_settings::USER_ACCESS`, 2 for a folder's
/// file, 4 for the system), and, after another tab, the built-in value
/// (none: `null`).
pub const SETTING_ITEMS: &str = include_str!("php_setting_items.txt");

/// The lists where a running program has them, away from the tables most
/// programs read (`build.rs`). (The constants above are for what is worked
/// out when nphp is built: a use of one while a program runs would bring a
/// copy of the list to its piece.)
#[cfg(nphp_runtime)]
mod kept_lists {
    use super::{CONSTANT_NAMES, FUNCTION_NAMES, SETTING_ITEMS};

    /// The bytes of a list, as they are kept.
    #[cfg(not(nphp_borrows_lists))]
    const fn copy_bytes<const BYTE_COUNT: usize>(list_text: &str) -> [u8; BYTE_COUNT] {
        *list_text.as_bytes().first_chunk().expect("its own length")
    }

    #[cfg(not(nphp_borrows_lists))]
    #[unsafe(no_mangle)]
    #[unsafe(link_section = ".far_rodata.functions")]
    pub static NPHP_FUNCTION_NAMES: [u8; FUNCTION_NAMES.len()] = copy_bytes(FUNCTION_NAMES);
    #[cfg(not(nphp_borrows_lists))]
    #[unsafe(no_mangle)]
    #[unsafe(link_section = ".far_rodata.constants")]
    pub static NPHP_CONSTANT_NAMES: [u8; CONSTANT_NAMES.len()] = copy_bytes(CONSTANT_NAMES);
    #[cfg(not(nphp_borrows_lists))]
    #[unsafe(no_mangle)]
    #[unsafe(link_section = ".far_rodata.settings")]
    pub static NPHP_SETTING_ITEMS: [u8; SETTING_ITEMS.len()] = copy_bytes(SETTING_ITEMS);

    // Safety: build.rs links these to the lists above in the piece for
    // names, built from the same files, which are only read.
    #[cfg(nphp_borrows_lists)]
    unsafe extern "C" {
        pub safe static NPHP_FUNCTION_NAMES: [u8; FUNCTION_NAMES.len()];
        pub safe static NPHP_CONSTANT_NAMES: [u8; CONSTANT_NAMES.len()];
        pub safe static NPHP_SETTING_ITEMS: [u8; SETTING_ITEMS.len()];
    }
}

/// [`FUNCTION_NAMES`], to read while a script runs.
pub fn view_function_names() -> &'static [u8] {
    #[cfg(nphp_runtime)]
    return &kept_lists::NPHP_FUNCTION_NAMES;
    #[cfg(not(nphp_runtime))]
    FUNCTION_NAMES.as_bytes()
}

/// [`CONSTANT_NAMES`], to read while a script runs.
pub fn view_constant_names() -> &'static [u8] {
    #[cfg(nphp_runtime)]
    return &kept_lists::NPHP_CONSTANT_NAMES;
    #[cfg(not(nphp_runtime))]
    CONSTANT_NAMES.as_bytes()
}

/// [`SETTING_ITEMS`], to read while a script runs.
pub fn view_setting_items() -> &'static [u8] {
    #[cfg(nphp_runtime)]
    return &kept_lists::NPHP_SETTING_ITEMS;
    #[cfg(not(nphp_runtime))]
    SETTING_ITEMS.as_bytes()
}
