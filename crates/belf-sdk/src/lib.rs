//! Domain rules and generators for BELF modules.

pub mod identity;
pub mod manifest;

pub use identity::{DerivedNames, ModuleId, ModuleIdError};
pub use manifest::{
    Diagnostic, DiagnosticSeverity, ManifestLoadError, ModuleManifest, ValidationReport,
};
