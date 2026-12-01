//! The PHP language versions nphp supports.
//!
//! nphp targets PHP 8.5 and newer only: there is no support for 8.4 or older,
//! and no older behavior is kept. New PHP versions are added here as they are
//! released, and any syntax they add is gated on them.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum PhpVersion {
    #[default]
    Php85,
}

impl PhpVersion {
    pub const OLDEST_VERSION: Self = PhpVersion::Php85;
    pub const LATEST_VERSION: Self = PhpVersion::Php85;
    pub const SUPPORTED_VERSION_ITEMS: &'static [Self] = &[PhpVersion::Php85];

    /// Parses a version such as `"8.5"`.
    pub fn parse_version_text(version_text: &str) -> Option<Self> {
        Self::SUPPORTED_VERSION_ITEMS
            .iter()
            .copied()
            .find(|supported_version| supported_version.get_version_text() == version_text)
    }

    pub fn get_version_text(self) -> &'static str {
        match self {
            PhpVersion::Php85 => "8.5",
        }
    }
}

impl fmt::Display for PhpVersion {
    fn fmt(&self, output_formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        output_formatter.write_str(self.get_version_text())
    }
}
