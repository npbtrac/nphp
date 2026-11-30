//! The PHP language versions nphp supports. PHP 8.3 and older are not
//! supported.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum PhpVersion {
    Php84,
    #[default]
    Php85,
}

impl PhpVersion {
    pub const OLDEST: Self = PhpVersion::Php84;
    pub const LATEST: Self = PhpVersion::Php85;
    pub const ALL: &'static [Self] = &[PhpVersion::Php84, PhpVersion::Php85];

    /// Parses `"8.4"` or `"8.5"`.
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|v| v.as_str() == s)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            PhpVersion::Php84 => "8.4",
            PhpVersion::Php85 => "8.5",
        }
    }
}

impl fmt::Display for PhpVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
