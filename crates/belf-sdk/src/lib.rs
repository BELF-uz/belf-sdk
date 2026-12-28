//! Domain rules and generators for BELF modules.

mod checks;
pub mod contract;
pub mod generate;
pub mod identity;
mod languages;
pub mod manifest;
pub mod package;
mod package_metadata;
pub use package::package_module_with_metadata;
pub use package_metadata::{PackageBuildContext, verify_promotion};
mod path_safety;
pub mod protocol;
pub mod registry;
pub mod resource;
pub mod runner;
pub mod scaffold;
mod schema_validation;
mod templates;
pub mod validation;

pub use belf_module_protocol::{
    ExecutionProfile, ExecutionProfileKind, ExecutionTransport, FrameError, FrameReader,
    ProtocolEnvelope as RuntimeProtocolEnvelope, ProtocolViolation, ServiceLifecycle, write_frame,
};
pub use contract::{
    CommandContract, ContractEvent, ContractField, ContractLoadError, ContractType, ModuleContract,
    TypeDefinition,
};
pub use generate::{GenerateError, GeneratedFiles, generate_bindings};
pub use identity::{DerivedNames, ModuleId, ModuleIdError};
pub use manifest::{
    ClientRequirementsManifest, Diagnostic, DiagnosticSeverity, ManifestLoadError, ModuleManifest,
    ValidationReport,
};
pub use package::{PackageError, PackageFile, PackageResult, package_module};
pub use protocol::{MessageKind, ProtocolEnvelope};
pub use registry::{
    Registry, RegistryClientRequirements, RegistryCompatibility, RegistryError, RegistryFrontend,
    RegistryModule, RegistryRoute, build_registry,
};
pub use resource::{
    ResourceError, ResourceKind, ResourceKindParseError, ResourceResult, add_resource,
};
pub use runner::{
    DoctorReport, RunnerError, TestCommandResult, TestRunReport, ToolStatus, doctor,
    run_declared_tests,
};
pub use scaffold::{Preset, ScaffoldError, ScaffoldOptions, ScaffoldResult, scaffold_module};
pub use validation::{ValidationLevel, render_human_report, validate_module};
