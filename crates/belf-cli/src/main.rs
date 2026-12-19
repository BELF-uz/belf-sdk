use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand, ValueEnum};

use belf_sdk::{
    Preset, ResourceKind, ScaffoldOptions, add_resource, build_registry, generate_bindings,
    scaffold_module,
};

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
enum PresetArg {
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
    #[arg(long, value_enum, default_value_t = PresetArg::Fullstack)]
    preset: PresetArg,
    #[arg(long)]
    language: Option<String>,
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

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    match cli.command {
        Command::Module {
            command: ModuleCommand::New(args),
        } => {
            let result = scaffold_module(ScaffoldOptions {
                module_id: args.id,
                preset: args.preset.into(),
                language: args.language,
                destination: std::env::current_dir()?,
                in_place: args.in_place,
            })?;
            println!("Created BELF module at {}", result.root.display());
        }
        Command::Module {
            command: ModuleCommand::Add(args),
        } => {
            let kind = args.kind.parse::<ResourceKind>()?;
            let result = add_resource(&args.path, kind, &args.name)?;
            println!("Added {} {}", result.kind, result.logical_id);
        }
        Command::Module {
            command: ModuleCommand::Generate(args),
        } => {
            let result = generate_bindings(&args.path)?;
            println!(
                "Generated {} binding files (source {})",
                result.files.len(),
                result.source_hash
            );
        }
        Command::Registry {
            command: RegistryCommand::Build(args),
        } => {
            let registry = build_registry(&args.modules_dir, &args.output)?;
            println!(
                "Generated registry with {} modules at {}",
                registry.modules.len(),
                args.output.display()
            );
        }
        Command::Module { .. } | Command::Doctor => {}
    }
    Ok(())
}

impl From<PresetArg> for Preset {
    fn from(value: PresetArg) -> Self {
        match value {
            PresetArg::Fullstack => Self::Fullstack,
            PresetArg::Backend => Self::Backend,
            PresetArg::Frontend => Self::Frontend,
            PresetArg::Native => Self::Native,
            PresetArg::Wasm => Self::Wasm,
            PresetArg::Integration => Self::Integration,
        }
    }
}
