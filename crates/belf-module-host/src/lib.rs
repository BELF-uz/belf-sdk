//! Runtime discovery and process hosting for native BELF modules.

mod install;
mod registry;

pub use install::{InstallError, InstalledModule};
pub use registry::{
    ClientRequirements, RegistryError, RuntimeCompatibility, RuntimeDescriptor, RuntimeModule,
    RuntimeRegistry,
};
