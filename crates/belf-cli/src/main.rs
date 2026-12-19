use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

#[derive(Debug, Parser)]
#[command(name = "belf", version, about = "Build and verify BELF modules")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Create, extend, validate, test, and package a module.
    Module {
        #[command(subcommand)]
        command: ModuleCommand,
    },
    /// Build host registries from module manifests.
    Registry {
        #[command(subcommand)]
        command: RegistryCommand,
    },
    /// Report the local toolchain capabilities used by modules.
    Doctor,
}

#[derive(Debug, Subcommand)]
enum ModuleCommand {
    /// Create a module from a canonical preset.
    New(NewModuleArgs),
    /// Add a route, permission, event, handler, job, migration, RPC, page, or translation.
    Add(AddResourceArgs),
    /// Generate language bindings and module metadata.
    Generate(ModulePathArgs),
    /// Validate the manifest and source boundaries.
    Validate(ModulePathArgs),
    /// Run all strict architecture and security checks.
    Check(ModulePathArgs),
    /// Run the test commands declared by the module.
    Test(ModulePathArgs),
    /// Create a reproducible module archive.
    Package(PackageArgs),
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Preset {
    Fullstack,
    Backend,
    Frontend,
    Native,
    Wasm,
    Integration,
}

#[derive(Debug, Args)]
struct NewModuleArgs {
    id: String,
    #[arg(long, value_enum, default_value_t = Preset::Fullstack)]
    preset: Preset,
    #[arg(long, default_value = "typescript")]
    language: String,
    #[arg(long)]
    in_place: bool,
}

#[derive(Debug, Args)]
struct AddResourceArgs {
    kind: String,
    name: String,
    #[arg(long, default_value = ".")]
    path: PathBuf,
}

#[derive(Debug, Args)]
struct ModulePathArgs {
    #[arg(default_value = ".")]
    path: PathBuf,
}

#[derive(Debug, Args)]
struct PackageArgs {
    #[arg(default_value = ".")]
    path: PathBuf,
    #[arg(long, default_value = "dist")]
    output: PathBuf,
}

#[derive(Debug, Subcommand)]
enum RegistryCommand {
    /// Validate dependencies and write a deterministic host registry.
    Build(RegistryBuildArgs),
}

#[derive(Debug, Args)]
struct RegistryBuildArgs {
    #[arg(long)]
    modules_dir: PathBuf,
    #[arg(long)]
    output: PathBuf,
}

fn main() {
    let _cli = Cli::parse();
}
