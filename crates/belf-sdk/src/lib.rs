//! Domain rules and generators for BELF modules.

pub mod contract;
pub mod identity;
pub mod manifest;
pub mod protocol;
pub mod resource;
pub mod scaffold;
mod templates;

pub use contract::{
    CommandContract, ContractEvent, ContractField, ContractLoadError, ContractType, ModuleContract,
    TypeDefinition,
};
pub use identity::{DerivedNames, ModuleId, ModuleIdError};
pub use manifest::{
    Diagnostic, DiagnosticSeverity, ManifestLoadError, ModuleManifest, ValidationReport,
};
pub use protocol::{MessageKind, ProtocolEnvelope};
pub use resource::{
    ResourceError, ResourceKind, ResourceKindParseError, ResourceResult, add_resource,
};
pub use scaffold::{Preset, ScaffoldError, ScaffoldOptions, ScaffoldResult, scaffold_module};
