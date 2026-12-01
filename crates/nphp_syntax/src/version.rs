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
    pub const OLDEST: Self = PhpVersion::Php85;
    pub const LATEST: Self = PhpVersion::Php85;
    pub const ALL: &'static [Self] = &[PhpVersion::Php85];

    /// Parses a version such as `"8.5"`.
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|v| v.as_str() == s)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            PhpVersion::Php85 => "8.5",
        }
    }
}

impl fmt::Display for PhpVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
