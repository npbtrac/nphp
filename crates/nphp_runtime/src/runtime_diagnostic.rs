//! Warnings, notices and deprecations raised by runtime operations.
//!
//! Converting or comparing values can make PHP print a message without
//! stopping, such as "Array to string conversion". The runtime doesn't
//! print anything itself: operations add a [`RuntimeDiagnostic`] to a list
//! the caller passes in, and the engine reports it the way PHP does
//! (`display_errors`, `set_error_handler`, ...).

/// How serious a diagnostic is; each maps to one of PHP's `E_*` levels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticLevel {
    /// `E_WARNING`
    Warning,
    /// `E_NOTICE`
    Notice,
    /// `E_DEPRECATED`
    Deprecated,
    /// `E_USER_DEPRECATED`: what `#[\Deprecated]` raises.
    UserDeprecated,
}

impl DiagnosticLevel {
    /// The label PHP prints, as in "Warning: Array to string conversion".
    pub fn get_level_label(self) -> &'static str {
        match self {
            DiagnosticLevel::Warning => "Warning",
            DiagnosticLevel::Notice => "Notice",
            DiagnosticLevel::Deprecated | DiagnosticLevel::UserDeprecated => "Deprecated",
        }
    }
}

/// One message, with the exact text PHP uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeDiagnostic {
    pub diagnostic_level: DiagnosticLevel,
    pub diagnostic_message: String,
}

impl RuntimeDiagnostic {
    pub fn create_warning(diagnostic_message: impl Into<String>) -> Self {
        Self {
            diagnostic_level: DiagnosticLevel::Warning,
            diagnostic_message: diagnostic_message.into(),
        }
    }

    pub fn create_notice(diagnostic_message: impl Into<String>) -> Self {
        Self {
            diagnostic_level: DiagnosticLevel::Notice,
            diagnostic_message: diagnostic_message.into(),
        }
    }

    pub fn create_deprecation(diagnostic_message: impl Into<String>) -> Self {
        Self {
            diagnostic_level: DiagnosticLevel::Deprecated,
            diagnostic_message: diagnostic_message.into(),
        }
    }
}
