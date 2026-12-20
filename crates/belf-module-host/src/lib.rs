//! Runtime discovery and process hosting for native BELF modules.

mod error;
mod install;
mod process;
mod registry;

pub use error::{ModuleHostError, TimeoutPhase};
pub use install::{InstallError, InstalledModule};
pub use process::{
    HealthState, HostLimits, ModuleDiagnostics, ModuleHealth, ModuleProcess, ShutdownOutcome,
};
pub use registry::{
    ClientRequirements, RegistryError, RuntimeCompatibility, RuntimeDescriptor, RuntimeModule,
    RuntimeRegistry, UnavailableModule, UnavailableReason,
};
