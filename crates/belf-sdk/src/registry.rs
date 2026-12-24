use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::path_safety::create_directory_all_without_symlinks;
use crate::{
    ModuleContract, ModuleId, ModuleManifest, ValidationLevel, ValidationReport, validate_module,
};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Registry {
    pub schema_version: u32,
    pub generator_version: String,
    pub modules: Vec<RegistryModule>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryModule {
    pub id: ModuleId,
    pub version: String,
    pub directory: String,
    pub manifest: String,
    pub contract: String,
    pub compatibility: RegistryCompatibility,
    pub execution_profiles: Vec<crate::ExecutionProfile>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_requirements: Option<RegistryClientRequirements>,
    pub dependencies: Vec<String>,
    pub permissions: Vec<String>,
    pub routes: Vec<RegistryRoute>,
    pub published_events: Vec<String>,
    pub subscribed_events: Vec<String>,
    pub jobs: Vec<String>,
    pub rpcs: Vec<String>,
    pub frontend: Option<RegistryFrontend>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryClientRequirements {
    pub required: bool,
    pub version: String,
    pub capabilities: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryCompatibility {
    pub core: String,
    pub protocol: u32,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryRoute {
    pub id: String,
    pub method: String,
    pub path: String,
    pub permission: String,
    pub handler: String,
    pub authorization: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryFrontend {
    pub entrypoint: String,
    pub routes: Vec<RegistryFrontendRoute>,
    pub menu: Vec<RegistryMenuItem>,
    pub translations: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryFrontendRoute {
    pub id: String,
    pub path: String,
    pub component: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryMenuItem {
    pub id: String,
    pub route: String,
    pub label: String,
}

pub fn build_registry(modules_dir: &Path, output: &Path) -> Result<Registry, RegistryError> {
    let modules_dir = absolute_path(modules_dir)?;
    let output = absolute_path(output)?;
    let manifests = discover_modules(&modules_dir)?;
    validate_dependency_graph(&manifests)?;

    let modules = manifests.values().map(registry_module).collect::<Vec<_>>();
    let registry = Registry {
        schema_version: 1,
        generator_version: env!("CARGO_PKG_VERSION").to_owned(),
        modules,
    };
    let mut contents = serde_json::to_string_pretty(&registry)?;
    contents.push('\n');
    write_registry(&output, contents.as_bytes())?;
    Ok(registry)
}

struct DiscoveredModule {
    directory: String,
    manifest: ModuleManifest,
    profiles: Vec<crate::ExecutionProfile>,
}

fn discover_modules(
    modules_dir: &Path,
) -> Result<BTreeMap<String, DiscoveredModule>, RegistryError> {
    let mut entries = fs::read_dir(modules_dir)
        .map_err(|source| RegistryError::Io {
            action: "read modules directory",
            path: modules_dir.to_path_buf(),
            source,
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|source| RegistryError::Io {
            action: "read module entry",
            path: modules_dir.to_path_buf(),
            source,
        })?;
    entries.sort_by_key(|entry| entry.file_name());

    let mut modules = BTreeMap::new();
    for entry in entries {
        let file_type = entry.file_type().map_err(|source| RegistryError::Io {
            action: "inspect module entry",
            path: entry.path(),
            source,
        })?;
        if file_type.is_symlink() {
            return Err(RegistryError::SymlinkModule(entry.path()));
        }
        if !file_type.is_dir() {
            continue;
        }
        let manifest_path = entry.path().join("belf.module.yaml");
        if !manifest_path.is_file() {
            continue;
        }
        let manifest = ModuleManifest::load_without_schema(&manifest_path).map_err(|source| {
            RegistryError::Manifest {
                path: manifest_path.clone(),
                source,
            }
        })?;
        let mut report = manifest.validate();
        for (index, route) in manifest.routes.iter().enumerate() {
            if route.authorization != ["organization", "module", "permission", "contract"] {
                report.error(
                    "BELF-AUTHORIZATION-ORDER",
                    format!("routes[{index}].authorization"),
                    "authorization must run in this order: organization, module, permission, contract",
                );
            }
        }
        if !report.is_valid() {
            return Err(RegistryError::InvalidManifest {
                path: manifest_path,
                diagnostics: diagnostic_messages(report),
            });
        }
        ModuleManifest::load(&manifest_path).map_err(|source| RegistryError::Manifest {
            path: manifest_path.clone(),
            source,
        })?;
        let contract_path = entry.path().join("contracts/module.contract.json");
        let contract = ModuleContract::load_without_schema(&contract_path).map_err(|source| {
            RegistryError::Contract {
                path: contract_path.clone(),
                source,
            }
        })?;
        let mut report = contract.validate();
        if contract.module_id != manifest.id || contract.version != manifest.version {
            report.error(
                "BELF-CONTRACT-MANIFEST-MISMATCH",
                "contracts/module.contract.json",
                format!(
                    "contract {}@{} does not match manifest {}@{}",
                    contract.module_id, contract.version, manifest.id, manifest.version
                ),
            );
        }
        for (index, route) in manifest.routes.iter().enumerate() {
            if !contract
                .commands
                .iter()
                .any(|command| command.id == route.id)
            {
                report.error(
                    "BELF-CONTRACT-REFERENCE",
                    format!("routes[{index}].id"),
                    format!("route `{}` has no canonical command", route.id),
                );
            }
        }
        for (index, published) in manifest.events.publishes.iter().enumerate() {
            if !contract
                .events
                .iter()
                .any(|event| event.id == published.id && event.payload == published.contract)
            {
                report.error(
                    "BELF-EVENT-CONTRACT-MISSING",
                    format!("events.publishes[{index}].contract"),
                    format!(
                        "event `{}` does not declare payload `{}` in the canonical contract",
                        published.id, published.contract
                    ),
                );
            }
        }
        if !report.is_valid() {
            return Err(RegistryError::InvalidContract {
                path: contract_path,
                diagnostics: diagnostic_messages(report),
            });
        }
        ModuleContract::load(&contract_path).map_err(|source| RegistryError::Contract {
            path: contract_path.clone(),
            source,
        })?;
        let architectural = validate_module(&entry.path(), ValidationLevel::Validate);
        if !architectural.is_valid() {
            return Err(RegistryError::InvalidManifest {
                path: manifest_path,
                diagnostics: diagnostic_messages(architectural),
            });
        }
        let id = manifest.id.to_string();
        let directory = entry.file_name().to_string_lossy().into_owned();
        if modules
            .insert(
                id.clone(),
                DiscoveredModule {
                    directory,
                    profiles: manifest.normalized_execution_profiles().map_err(|report| {
                        RegistryError::InvalidManifest {
                            path: manifest_path,
                            diagnostics: diagnostic_messages(report),
                        }
                    })?,
                    manifest,
                },
            )
            .is_some()
        {
            return Err(RegistryError::DuplicateModuleId(id));
        }
    }
    Ok(modules)
}

fn validate_dependency_graph(
    modules: &BTreeMap<String, DiscoveredModule>,
) -> Result<(), RegistryError> {
    for (module_id, module) in modules {
        for dependency in &module.manifest.depends_on {
            let dependency_id = dependency.id.as_str();
            let Some(target) = modules.get(dependency_id) else {
                return Err(RegistryError::MissingDependency {
                    module: module_id.clone(),
                    dependency: dependency_id.to_owned(),
                });
            };
            let requirement = VersionReq::parse(&dependency.version).map_err(|_| {
                RegistryError::InvalidDependencyVersion {
                    module: module_id.clone(),
                    dependency: dependency_id.to_owned(),
                    requirement: dependency.version.clone(),
                }
            })?;
            let target_version = Version::parse(&target.manifest.version).map_err(|_| {
                RegistryError::InvalidModuleVersion {
                    module: dependency_id.to_owned(),
                    version: target.manifest.version.clone(),
                }
            })?;
            if !requirement.matches(&target_version) {
                return Err(RegistryError::IncompatibleDependency {
                    module: module_id.clone(),
                    dependency: dependency_id.to_owned(),
                    version: target.manifest.version.clone(),
                    requirement: dependency.version.clone(),
                });
            }
        }
    }

    let mut visiting = BTreeSet::new();
    let mut visited = BTreeSet::new();
    let mut stack = Vec::new();
    for module_id in modules.keys() {
        visit_module(module_id, modules, &mut visiting, &mut visited, &mut stack)?;
    }
    Ok(())
}

fn visit_module(
    module_id: &str,
    modules: &BTreeMap<String, DiscoveredModule>,
    visiting: &mut BTreeSet<String>,
    visited: &mut BTreeSet<String>,
    stack: &mut Vec<String>,
) -> Result<(), RegistryError> {
    if visited.contains(module_id) {
        return Ok(());
    }
    if visiting.contains(module_id) {
        let start = stack.iter().position(|item| item == module_id).unwrap_or(0);
        let mut cycle = stack[start..].to_vec();
        cycle.push(module_id.to_owned());
        return Err(RegistryError::DependencyCycle(cycle));
    }
    visiting.insert(module_id.to_owned());
    stack.push(module_id.to_owned());
    let module = modules.get(module_id).expect("visited module must exist");
    let mut dependencies = module
        .manifest
        .depends_on
        .iter()
        .map(|dependency| dependency.id.to_string())
        .collect::<Vec<_>>();
    dependencies.sort();
    for dependency in dependencies {
        visit_module(&dependency, modules, visiting, visited, stack)?;
    }
    stack.pop();
    visiting.remove(module_id);
    visited.insert(module_id.to_owned());
    Ok(())
}

fn registry_module(discovered: &DiscoveredModule) -> RegistryModule {
    let manifest = &discovered.manifest;
    let mut dependencies = manifest
        .depends_on
        .iter()
        .map(|dependency| dependency.id.to_string())
        .collect::<Vec<_>>();
    dependencies.sort();
    let mut permissions = manifest
        .permissions
        .iter()
        .map(|permission| permission.id.clone())
        .collect::<Vec<_>>();
    permissions.sort();
    let mut routes = manifest
        .routes
        .iter()
        .map(|route| RegistryRoute {
            id: route.id.clone(),
            method: route.method.clone(),
            path: route.path.clone(),
            permission: route.permission.clone(),
            handler: route.handler.clone(),
            authorization: route.authorization.clone(),
        })
        .collect::<Vec<_>>();
    routes.sort_by(|left, right| left.id.cmp(&right.id));
    let frontend = manifest.frontend.as_ref().map(|frontend| {
        let mut routes = frontend
            .routes
            .iter()
            .map(|route| RegistryFrontendRoute {
                id: route.id.clone(),
                path: route.path.clone(),
                component: route.component.clone(),
            })
            .collect::<Vec<_>>();
        routes.sort_by(|left, right| left.id.cmp(&right.id));
        let mut menu = frontend
            .menu
            .iter()
            .map(|item| RegistryMenuItem {
                id: item.id.clone(),
                route: item.route.clone(),
                label: item.label.clone(),
            })
            .collect::<Vec<_>>();
        menu.sort_by(|left, right| left.id.cmp(&right.id));
        let mut translations = frontend.translations.clone();
        translations.sort();
        RegistryFrontend {
            entrypoint: frontend.entrypoint.clone(),
            routes,
            menu,
            translations,
        }
    });

    RegistryModule {
        id: manifest.id.clone(),
        version: manifest.version.clone(),
        directory: discovered.directory.clone(),
        manifest: format!("{}/belf.module.yaml", discovered.directory),
        contract: format!("{}/contracts/module.contract.json", discovered.directory),
        compatibility: RegistryCompatibility {
            core: manifest.compatibility.core.clone(),
            protocol: manifest.compatibility.protocol,
        },
        execution_profiles: discovered.profiles.clone(),
        client_requirements: manifest.client_requirements.as_ref().map(|requirements| {
            let mut capabilities = requirements.capabilities.clone();
            capabilities.sort();
            RegistryClientRequirements {
                required: requirements.required,
                version: requirements.version.clone(),
                capabilities,
            }
        }),
        dependencies,
        permissions,
        routes,
        published_events: sorted_strings(
            manifest
                .events
                .publishes
                .iter()
                .map(|event| event.id.clone()),
        ),
        subscribed_events: sorted_strings(
            manifest
                .events
                .subscribes
                .iter()
                .map(|event| event.id.clone()),
        ),
        jobs: sorted_strings(manifest.jobs.iter().map(|job| job.id.clone())),
        rpcs: sorted_strings(manifest.rpcs.iter().map(|rpc| rpc.id.clone())),
        frontend,
    }
}

fn diagnostic_messages(report: ValidationReport) -> Vec<String> {
    report
        .diagnostics
        .into_iter()
        .map(|diagnostic| {
            format!(
                "{} {}: {}",
                diagnostic.code, diagnostic.path, diagnostic.message
            )
        })
        .collect()
}

fn sorted_strings(values: impl Iterator<Item = String>) -> Vec<String> {
    let mut values = values.collect::<Vec<_>>();
    values.sort();
    values
}

fn write_registry(path: &Path, contents: &[u8]) -> Result<(), RegistryError> {
    if let Ok(metadata) = fs::symlink_metadata(path)
        && metadata.file_type().is_symlink()
    {
        return Err(RegistryError::UnsafeOutput(path.to_path_buf()));
    }
    if let Some(parent) = path.parent() {
        create_directory_all_without_symlinks(parent)
            .map_err(|_| RegistryError::UnsafeOutput(parent.to_path_buf()))?;
    }
    if fs::read(path).is_ok_and(|existing| existing == contents) {
        return Ok(());
    }
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| RegistryError::UnsafeOutput(path.to_path_buf()))?;
    let temporary =
        path.with_file_name(format!(".{file_name}.belf-registry-{}", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|source| RegistryError::Io {
            action: "create registry temporary file",
            path: temporary.clone(),
            source,
        })?;
    file.write_all(contents)
        .map_err(|source| RegistryError::Io {
            action: "write registry temporary file",
            path: temporary.clone(),
            source,
        })?;
    if path.exists() {
        fs::remove_file(path).map_err(|source| RegistryError::Io {
            action: "replace registry output",
            path: path.to_path_buf(),
            source,
        })?;
    }
    fs::rename(&temporary, path).map_err(|source| RegistryError::Io {
        action: "install registry output",
        path: path.to_path_buf(),
        source,
    })
}

fn absolute_path(path: &Path) -> Result<PathBuf, RegistryError> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        std::env::current_dir()
            .map(|current| current.join(path))
            .map_err(|source| RegistryError::Io {
                action: "resolve path",
                path: path.to_path_buf(),
                source,
            })
    }
}

#[derive(Debug, Error)]
pub enum RegistryError {
    #[error("duplicate module ID `{0}`")]
    DuplicateModuleId(String),
    #[error("module `{module}` has missing dependency `{dependency}`")]
    MissingDependency { module: String, dependency: String },
    #[error("dependency cycle: {}", .0.join(" -> "))]
    DependencyCycle(Vec<String>),
    #[error(
        "module `{module}` requires `{dependency}` `{requirement}`, but version `{version}` does not satisfy `{requirement}`"
    )]
    IncompatibleDependency {
        module: String,
        dependency: String,
        version: String,
        requirement: String,
    },
    #[error("module `{module}` has invalid dependency `{dependency}` range `{requirement}`")]
    InvalidDependencyVersion {
        module: String,
        dependency: String,
        requirement: String,
    },
    #[error("module `{module}` has invalid semantic version `{version}`")]
    InvalidModuleVersion { module: String, version: String },
    #[error("failed to load manifest `{path}`: {source}")]
    Manifest {
        path: PathBuf,
        #[source]
        source: crate::ManifestLoadError,
    },
    #[error("manifest `{path}` is invalid: {diagnostics:?}")]
    InvalidManifest {
        path: PathBuf,
        diagnostics: Vec<String>,
    },
    #[error("failed to load contract `{path}`: {source}")]
    Contract {
        path: PathBuf,
        #[source]
        source: crate::ContractLoadError,
    },
    #[error("contract `{path}` is invalid or mismatched: {diagnostics:?}")]
    InvalidContract {
        path: PathBuf,
        diagnostics: Vec<String>,
    },
    #[error("module directory symlinks are forbidden: `{0}`")]
    SymlinkModule(PathBuf),
    #[error("registry output path is unsafe: `{0}`")]
    UnsafeOutput(PathBuf),
    #[error("failed to serialize registry: {0}")]
    Json(#[from] serde_json::Error),
    #[error("failed to {action} at `{path}`: {source}")]
    Io {
        action: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}
