//! Domain rules and generators for BELF modules.

pub mod contract;
pub mod identity;
pub mod manifest;
pub mod protocol;

pub use contract::{
    CommandContract, ContractEvent, ContractField, ContractLoadError, ContractType, ModuleContract,
    TypeDefinition,
};
pub use identity::{DerivedNames, ModuleId, ModuleIdError};
pub use manifest::{
    Diagnostic, DiagnosticSeverity, ManifestLoadError, ModuleManifest, ValidationReport,
};
pub use protocol::{MessageKind, ProtocolEnvelope};
