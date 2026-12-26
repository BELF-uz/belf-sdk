use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use thiserror::Error;

use crate::contract::ModuleContract;
use crate::languages::{self, RuntimeTarget};
use crate::manifest::{
    CompatibilityManifest, DataManifest, EventsManifest, FrontendManifest, FrontendMenuManifest,
    FrontendRouteManifest, HooksManifest, LocalizedText, ModuleManifest, RuntimeManifest,
    TestsManifest,
};
use crate::templates::assets_for;
use crate::{
    DerivedNames, ExecutionProfile, ExecutionProfileKind, ExecutionTransport, ModuleId,
    ModuleIdError, ServiceLifecycle,
};

static STAGING_SEQUENCE: AtomicU64 = AtomicU64::new(0);

const CANONICAL_DIRECTORIES: &[&str] = &[
    "contracts/generated",
    "runtime",
    "services",
    "adapters/http",
    "adapters/events",
    "adapters/jobs",
    "db/migrations",
    "db/functions",
    "db/policies",
    "db/tests",
    "frontend/i18n",
    "frontend/pages",
    "frontend/styles",
    "frontend/tests",
    "tests/contracts",
    "tests/permissions",
    "tests/events",
    "tests/integration",
    "docs",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Preset {
    Fullstack,
    Backend,
    Frontend,
    Native,
    Wasm,
    Integration,
}

impl Preset {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fullstack => "fullstack",
            Self::Backend => "backend",
            Self::Frontend => "frontend",
            Self::Native => "native",
            Self::Wasm => "wasm",
            Self::Integration => "integration",
        }
    }

    fn default_language(self) -> &'static str {
        match self {
            Self::Fullstack | Self::Backend | Self::Frontend => "typescript",
            Self::Native => "csharp",
            Self::Wasm => "rust",
            Self::Integration => "json",
        }
    }

    /// The runtime kind of the preset's language targets: `node` and `wasm`
    /// scaffold a worker profile, `native` a native sidecar, and `remote` a
    /// legacy runtime.
    fn runtime_kind(self) -> &'static str {
        match self {
            Self::Fullstack | Self::Backend | Self::Frontend => "node",
            Self::Native => "native",
            Self::Wasm => "wasm",
            Self::Integration => "remote",
        }
    }

    pub(crate) fn has_frontend(self) -> bool {
        matches!(self, Self::Fullstack | Self::Frontend)
    }

    /// Whether the scaffold includes the language's HTTP adapter.
    pub(crate) fn has_http_routes(self) -> bool {
        !matches!(self, Self::Frontend)
    }
}

#[derive(Clone, Debug)]
pub struct ScaffoldOptions {
    pub module_id: String,
    pub preset: Preset,
    pub language: Option<String>,
    pub destination: PathBuf,
    pub in_place: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScaffoldResult {
    pub root: PathBuf,
    pub files: Vec<PathBuf>,
}

pub fn scaffold_module(options: ScaffoldOptions) -> Result<ScaffoldResult, ScaffoldError> {
    let module_id = ModuleId::parse(&options.module_id)?;
    let language = options
        .language
        .as_deref()
        .unwrap_or_else(|| options.preset.default_language());
    let runtime_kind = options.preset.runtime_kind();
    let Some(target) = languages::find(language).and_then(|pack| pack.runtime(runtime_kind)) else {
        return Err(ScaffoldError::UnsupportedLanguage {
            preset: options.preset.as_str(),
            language: language.to_owned(),
            supported: languages::supported_for_runtime(runtime_kind).join(", "),
        });
    };

    let destination_base = absolute_path(&options.destination)?;
    let root = if options.in_place {
        destination_base
    } else {
        destination_base.join(module_id.as_str())
    };
    preflight_destination(&root)?;

    let parent = root
        .parent()
        .ok_or_else(|| ScaffoldError::InvalidDestination { path: root.clone() })?;
    fs::create_dir_all(parent).map_err(|source| ScaffoldError::Io {
        action: "create destination parent",
        path: parent.to_path_buf(),
        source,
    })?;

    let staging = create_staging_directory(parent, &module_id)?;
    let generation = generate_staging(&staging, &module_id, options.preset, language, target);
    if let Err(error) = generation {
        let _ = fs::remove_dir_all(&staging);
        return Err(error);
    }

    if root.exists() {
        publish_staged_children(&staging, &root)?;
    } else if let Err(source) = fs::rename(&staging, &root) {
        let _ = fs::remove_dir_all(&staging);
        return Err(ScaffoldError::Io {
            action: "publish scaffold",
            path: root,
            source,
        });
    }

    let mut files = Vec::new();
    collect_files(&root, &root, &mut files)?;
    files.sort();
    Ok(ScaffoldResult { root, files })
}

fn publish_staged_children(staging: &Path, root: &Path) -> Result<(), ScaffoldError> {
    let mut entries = fs::read_dir(staging)
        .map_err(|source| ScaffoldError::Io {
            action: "read staged scaffold",
            path: staging.to_path_buf(),
            source,
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|source| ScaffoldError::Io {
            action: "read staged scaffold entry",
            path: staging.to_path_buf(),
            source,
        })?;
    entries.sort_by_key(|entry| entry.file_name());
    let mut installed = Vec::new();
    for entry in entries {
        let source_path = entry.path();
        let target = root.join(entry.file_name());
        if let Err(source) = fs::rename(&source_path, &target) {
            for name in installed.iter().rev() {
                let _ = fs::rename(root.join(name), staging.join(name));
            }
            let _ = fs::remove_dir_all(staging);
            return Err(ScaffoldError::Io {
                action: "publish staged scaffold entry",
                path: target,
                source,
            });
        }
        installed.push(entry.file_name());
    }
    fs::remove_dir(staging).map_err(|source| ScaffoldError::Io {
        action: "remove empty staging directory",
        path: staging.to_path_buf(),
        source,
    })
}

fn absolute_path(path: &Path) -> Result<PathBuf, ScaffoldError> {
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    std::env::current_dir()
        .map(|current| current.join(path))
        .map_err(|source| ScaffoldError::Io {
            action: "resolve current directory",
            path: path.to_path_buf(),
            source,
        })
}

fn preflight_destination(root: &Path) -> Result<(), ScaffoldError> {
    let Ok(metadata) = fs::symlink_metadata(root) else {
        return Ok(());
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(ScaffoldError::InvalidDestination {
            path: root.to_path_buf(),
        });
    }
    let mut entries = fs::read_dir(root).map_err(|source| ScaffoldError::Io {
        action: "inspect destination",
        path: root.to_path_buf(),
        source,
    })?;
    if entries
        .next()
        .transpose()
        .map_err(|source| ScaffoldError::Io {
            action: "inspect destination",
            path: root.to_path_buf(),
            source,
        })?
        .is_some()
    {
        return Err(ScaffoldError::DestinationNotEmpty {
            path: root.to_path_buf(),
        });
    }
    Ok(())
}

fn create_staging_directory(parent: &Path, module_id: &ModuleId) -> Result<PathBuf, ScaffoldError> {
    for _ in 0..100 {
        let sequence = STAGING_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let staging = parent.join(format!(
            ".{}.belf-stage-{}-{sequence}",
            module_id,
            std::process::id()
        ));
        match fs::create_dir(&staging) {
            Ok(()) => return Ok(staging),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(source) => {
                return Err(ScaffoldError::Io {
                    action: "create staging directory",
                    path: staging,
                    source,
                });
            }
        }
    }
    Err(ScaffoldError::StagingExhausted)
}

fn generate_staging(
    root: &Path,
    module_id: &ModuleId,
    preset: Preset,
    language: &str,
    target: &'static RuntimeTarget,
) -> Result<(), ScaffoldError> {
    for relative in CANONICAL_DIRECTORIES {
        let path = root.join(relative);
        fs::create_dir_all(&path).map_err(|source| ScaffoldError::Io {
            action: "create canonical directory",
            path,
            source,
        })?;
    }

    let names = DerivedNames::from(module_id);
    let display_name = display_name(module_id);
    let pascal_id = pascal_id(module_id);
    for asset in assets_for(preset, target) {
        let relative = render(asset.path, &names, &display_name, &pascal_id);
        let relative_path = Path::new(&relative);
        if !safe_relative_path(relative_path) {
            return Err(ScaffoldError::UnsafeTemplatePath { path: relative });
        }
        let path = root.join(relative_path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|source| ScaffoldError::Io {
                action: "create template parent",
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let contents = render(asset.contents, &names, &display_name, &pascal_id);
        fs::write(&path, contents).map_err(|source| ScaffoldError::Io {
            action: "write template",
            path,
            source,
        })?;
    }

    let entrypoint = render(target.entrypoint, &names, &display_name, &pascal_id);
    let runtime = scaffold_runtime(target.kind, language, entrypoint);
    let tests = target
        .test_commands
        .iter()
        .map(|command| render(command, &names, &display_name, &pascal_id))
        .collect();
    let manifest = build_manifest(module_id, preset, runtime, tests, &display_name, &pascal_id);
    let manifest_report = manifest.validate();
    if !manifest_report.is_valid() {
        return Err(ScaffoldError::InvalidGeneratedManifest {
            diagnostics: manifest_report
                .diagnostics
                .into_iter()
                .map(|diagnostic| diagnostic.code)
                .collect(),
        });
    }
    let manifest_yaml = serde_yaml::to_string(&manifest)?;
    fs::write(root.join("belf.module.yaml"), manifest_yaml).map_err(|source| {
        ScaffoldError::Io {
            action: "write manifest",
            path: root.join("belf.module.yaml"),
            source,
        }
    })?;

    let contract = ModuleContract::load(&root.join("contracts/module.contract.json"))?;
    let contract_report = contract.validate();
    if !contract_report.is_valid() {
        return Err(ScaffoldError::InvalidGeneratedContract {
            diagnostics: contract_report
                .diagnostics
                .into_iter()
                .map(|diagnostic| diagnostic.code)
                .collect(),
        });
    }

    for relative in CANONICAL_DIRECTORIES {
        let directory = root.join(relative);
        let is_empty = fs::read_dir(&directory)
            .map_err(|source| ScaffoldError::Io {
                action: "inspect canonical directory",
                path: directory.clone(),
                source,
            })?
            .next()
            .is_none();
        if is_empty {
            let marker = directory.join(".gitkeep");
            fs::write(&marker, "").map_err(|source| ScaffoldError::Io {
                action: "write directory marker",
                path: marker,
                source,
            })?;
        }
    }

    Ok(())
}

/// How a new module declares where it runs: one execution profile, or the
/// legacy `runtime` for a remote integration, which BELF does not host.
enum ScaffoldRuntime {
    Profile(ExecutionProfile),
    Legacy(RuntimeManifest),
}

fn scaffold_runtime(kind: &str, language: &str, entrypoint: String) -> ScaffoldRuntime {
    let (id, kind, transport, lifecycle) = match kind {
        "native" => (
            "desktop",
            ExecutionProfileKind::NativeSidecar,
            ExecutionTransport::Stdio,
            Some(ServiceLifecycle::ChildProcess),
        ),
        "node" | "wasm" => (
            "server",
            ExecutionProfileKind::Worker,
            ExecutionTransport::Https,
            None,
        ),
        _ => {
            return ScaffoldRuntime::Legacy(RuntimeManifest {
                kind: kind.to_owned(),
                language: language.to_owned(),
                entrypoint,
            });
        }
    };
    ScaffoldRuntime::Profile(ExecutionProfile {
        id: id.to_owned(),
        kind,
        language: language.to_owned(),
        entrypoint: Some(entrypoint),
        platforms: Default::default(),
        transport,
        lifecycle,
        dockerfile: None,
        legacy_runtime_kind: None,
    })
}

fn build_manifest(
    module_id: &ModuleId,
    preset: Preset,
    runtime: ScaffoldRuntime,
    tests: Vec<String>,
    display_name: &str,
    pascal_id: &str,
) -> ModuleManifest {
    let frontend_enabled = preset.has_frontend();

    ModuleManifest {
        schema_version: 1,
        id: module_id.clone(),
        display_name: LocalizedText {
            en: display_name.to_owned(),
            ru: display_name.to_owned(),
        },
        version: "0.1.0".to_owned(),
        compatibility: CompatibilityManifest {
            core: ">=1.0.0, <2.0.0".to_owned(),
            protocol: 1,
        },
        runtime: match &runtime {
            ScaffoldRuntime::Legacy(runtime) => Some(runtime.clone()),
            ScaffoldRuntime::Profile(_) => None,
        },
        execution_profiles: match runtime {
            ScaffoldRuntime::Profile(profile) => Some(vec![profile]),
            ScaffoldRuntime::Legacy(_) => None,
        },
        client_requirements: None,
        depends_on: Vec::new(),
        permissions: Vec::new(),
        routes: Vec::new(),
        rpcs: Vec::new(),
        events: EventsManifest {
            publishes: Vec::new(),
            subscribes: Vec::new(),
        },
        jobs: Vec::new(),
        data: DataManifest {
            tables: Vec::new(),
            storage: Vec::new(),
            migrations: "forward-only".to_owned(),
        },
        personal_data: Vec::new(),
        hooks: HooksManifest::default(),
        frontend: frontend_enabled.then(|| FrontendManifest {
            entrypoint: "frontend/index.jsx".to_owned(),
            routes: vec![FrontendRouteManifest {
                id: module_id.to_string(),
                path: format!("/{}", module_id.as_str()),
                component: format!("{pascal_id}Root"),
            }],
            menu: vec![FrontendMenuManifest {
                id: module_id.to_string(),
                route: format!("/{}", module_id.as_str()),
                label: format!("modules.{}.menu", module_id.as_str()),
            }],
            translations: vec!["ru".to_owned(), "en".to_owned()],
        }),
        tests: TestsManifest { commands: tests },
    }
}

fn display_name(module_id: &ModuleId) -> String {
    module_id
        .as_str()
        .split('-')
        .map(|segment| {
            let mut characters = segment.chars();
            match characters.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + characters.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn pascal_id(module_id: &ModuleId) -> String {
    display_name(module_id).replace(' ', "")
}

fn render(template: &str, names: &DerivedNames, display_name: &str, pascal_id: &str) -> String {
    template
        .replace("{{module_id}}", &names.registry_key)
        .replace("{{display_name}}", display_name)
        .replace("{{pascal_id}}", pascal_id)
        .replace("{{snake_id}}", &names.registry_key.replace('-', "_"))
        .replace("{{flat_id}}", &names.registry_key.replace('-', ""))
        .replace("{{sql_prefix}}", &names.sql_prefix)
        .replace("{{storage_prefix}}", &names.storage_prefix)
        .replace("{{css_prefix}}", &names.css_prefix)
        .replace("{{translation_prefix}}", &names.translation_prefix)
}

fn safe_relative_path(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && !path.is_absolute()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

fn collect_files(
    root: &Path,
    current: &Path,
    files: &mut Vec<PathBuf>,
) -> Result<(), ScaffoldError> {
    let mut entries = fs::read_dir(current)
        .map_err(|source| ScaffoldError::Io {
            action: "collect generated files",
            path: current.to_path_buf(),
            source,
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|source| ScaffoldError::Io {
            action: "collect generated files",
            path: current.to_path_buf(),
            source,
        })?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            collect_files(root, &path, files)?;
        } else {
            files.push(
                path.strip_prefix(root)
                    .expect("file must be in root")
                    .to_path_buf(),
            );
        }
    }
    Ok(())
}

#[derive(Debug, Error)]
pub enum ScaffoldError {
    #[error(transparent)]
    InvalidModuleId(#[from] ModuleIdError),
    #[error(
        "language `{language}` is not available for preset `{preset}`; supported: `{supported}`"
    )]
    UnsupportedLanguage {
        preset: &'static str,
        language: String,
        supported: String,
    },
    #[error("destination `{path}` is not empty")]
    DestinationNotEmpty { path: PathBuf },
    #[error("destination `{path}` must be a normal directory")]
    InvalidDestination { path: PathBuf },
    #[error("template produced unsafe relative path `{path}`")]
    UnsafeTemplatePath { path: String },
    #[error("failed to allocate a unique staging directory")]
    StagingExhausted,
    #[error("generated manifest is invalid: {diagnostics:?}")]
    InvalidGeneratedManifest { diagnostics: Vec<String> },
    #[error("generated contract is invalid: {diagnostics:?}")]
    InvalidGeneratedContract { diagnostics: Vec<String> },
    #[error("YAML serialization failed: {0}")]
    SerializeManifest(#[from] serde_yaml::Error),
    #[error(transparent)]
    LoadContract(#[from] crate::ContractLoadError),
    #[error("failed to {action} at `{path}`: {source}")]
    Io {
        action: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}
