//! Domain rules and generators for BELF modules.

mod checks;
pub mod contract;
pub mod generate;
pub mod identity;
pub mod manifest;
pub mod protocol;
pub mod registry;
pub mod resource;
pub mod scaffold;
mod templates;
pub mod validation;

pub use contract::{
    CommandContract, ContractEvent, ContractField, ContractLoadError, ContractType, ModuleContract,
    TypeDefinition,
};
pub use generate::{GenerateError, GeneratedFiles, generate_bindings};
pub use identity::{DerivedNames, ModuleId, ModuleIdError};
pub use manifest::{
    Diagnostic, DiagnosticSeverity, ManifestLoadError, ModuleManifest, ValidationReport,
};
pub use protocol::{MessageKind, ProtocolEnvelope};
pub use registry::{
    Registry, RegistryError, RegistryFrontend, RegistryModule, RegistryRoute, RegistryRuntime,
    build_registry,
};
pub use resource::{
    ResourceError, ResourceKind, ResourceKindParseError, ResourceResult, add_resource,
};
pub use scaffold::{Preset, ScaffoldError, ScaffoldOptions, ScaffoldResult, scaffold_module};
pub use validation::{ValidationLevel, render_human_report, validate_module};
