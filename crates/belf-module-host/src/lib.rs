//! Runtime discovery and process hosting for native BELF modules.

mod error;
mod install;
mod process;
mod registry;

pub use error::{ModuleHostError, TimeoutPhase};
pub use install::{InstallError, InstalledModule};
pub use process::{
    DEFAULT_INHERITED_ENVIRONMENT, HealthState, HostLimits, LaunchOptions, ModuleDiagnostics,
    ModuleHealth, ModuleProcess, SessionScope, ShutdownOutcome,
};
pub use registry::{
    ClientRequirements, RegistryError, RuntimeCompatibility, RuntimeDescriptor, RuntimeModule,
    RuntimeRegistry, UnavailableModule, UnavailableReason,
};
