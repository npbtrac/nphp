//! The extensions built into the `nphp` binary. Each is a Cargo feature
//! (`ext-standard`, ...), on by default, that a build can switch off.

use nphp_ext_api::ExtensionModule;

/// The extensions to load, in order: an extension comes after the ones
/// whose classes it builds on.
static EXTENSION_ITEMS: &[&ExtensionModule] = &[
    #[cfg(feature = "ext-core")]
    &nphp_ext_core::CORE_EXTENSION,
    #[cfg(feature = "ext-standard")]
    &nphp_ext_standard::STANDARD_EXTENSION,
];

pub fn collect_extension_items() -> Vec<&'static ExtensionModule> {
    EXTENSION_ITEMS.to_vec()
}
