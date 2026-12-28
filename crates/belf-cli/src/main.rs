use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand, ValueEnum};

use belf_sdk::{
    Preset, ResourceKind, RunnerError, ScaffoldOptions, ValidationLevel, add_resource,
    build_registry, doctor, generate_bindings, package_module, render_human_report,
    run_declared_tests, scaffold_module, validate_module,
};

#[derive(Debug, Parser)]
#[command(name = "belf", version, about = "Build and verify BELF modules")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Check signed release metadata against host policy.
    Package {
        #[command(subcommand)]
        command: PromotionCommand,
    },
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
enum PromotionCommand {
    Verify {
        #[arg(long)]
        artifact: PathBuf,
        #[arg(long)]
        metadata: PathBuf,
        #[arg(long)]
        keys: PathBuf,
    },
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
    Validate(ValidationArgs),
    /// Run all strict architecture and security checks.
    Check(ValidationArgs),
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

#[derive(Clone, Copy, Debug, ValueEnum)]
enum ReportFormatArg {
    Human,
    Json,
}

#[derive(Debug, Args)]
struct ValidationArgs {
    #[arg(default_value = ".")]
    path: PathBuf,
    #[arg(long, value_enum, default_value_t = ReportFormatArg::Human)]
    format: ReportFormatArg,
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
            let exit_code = error
                .downcast_ref::<RunnerError>()
                .and_then(RunnerError::exit_code)
                .and_then(|code| u8::try_from(code).ok())
                .map(ExitCode::from)
                .unwrap_or(ExitCode::FAILURE);
            eprintln!("{error}");
            exit_code
        }
    }
}

fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    match cli.command {
        Command::Package {
            command:
                PromotionCommand::Verify {
                    artifact,
                    metadata,
                    keys,
                },
        } => {
            let digest = belf_sdk::verify_promotion(&artifact, &metadata, &keys)?;
            println!("Verified {digest}");
        }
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
        Command::Module {
            command: ModuleCommand::Validate(args),
        } => run_validation(args, ValidationLevel::Validate)?,
        Command::Module {
            command: ModuleCommand::Check(args),
        } => run_validation(args, ValidationLevel::Check)?,
        Command::Module {
            command: ModuleCommand::Test(args),
        } => {
            let report = run_declared_tests(&args.path)?;
            for result in &report.commands {
                print!("{}", result.stdout);
                eprint!("{}", result.stderr);
            }
            println!("Passed {} declared test command(s)", report.commands.len());
        }
        Command::Module {
            command: ModuleCommand::Package(args),
        } => {
            let result = package_module(&args.path, &args.output)?;
            println!(
                "Packaged {} files at {} (sha256 {})",
                result.files.len(),
                result.archive_path.display(),
                result.archive_sha256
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
        Command::Doctor => {
            let report = doctor();
            for tool in report.tools {
                let status = if tool.available {
                    "available"
                } else {
                    "missing"
                };
                let version = tool
                    .version
                    .map(|version| format!(" — {version}"))
                    .unwrap_or_default();
                println!("{:<8} {status}{version}", tool.name);
            }
        }
    }
    Ok(())
}

fn run_validation(
    args: ValidationArgs,
    level: ValidationLevel,
) -> Result<(), Box<dyn std::error::Error>> {
    let report = validate_module(&args.path, level);
    match args.format {
        ReportFormatArg::Human => print!("{}", render_human_report(&report)),
        ReportFormatArg::Json => println!("{}", serde_json::to_string_pretty(&report)?),
    }
    if report.is_valid() {
        Ok(())
    } else {
        Err(std::io::Error::other("module validation failed").into())
    }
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
