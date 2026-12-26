use std::fs;
use std::path::{Component, Path, PathBuf};

use belf_module_protocol::{
    ExecutionProfile, ExecutionTransport, current_platform, is_canonical_module_id,
};
use semver::{Version, VersionReq};
use serde::Deserialize;
use thiserror::Error;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeRegistry {
    pub schema_version: u32,
    pub generator_version: String,
    pub modules: Vec<RuntimeModule>,
    #[serde(default, skip)]
    pub unavailable: Vec<UnavailableModule>,
}

/// Version 1 registries carry `runtime`; version 2 registries carry
/// `executionProfiles`. Both are read for one release.
const SUPPORTED_SCHEMAS: [u32; 2] = [1, 2];

#[derive(Clone, Debug, Deserialize)]
#[serde(try_from = "RegistryEntry")]
pub struct RuntimeModule {
    pub id: String,
    pub version: String,
    pub directory: String,
    pub manifest: PathBuf,
    pub contract: PathBuf,
    pub compatibility: RuntimeCompatibility,
    pub runtime: RuntimeDescriptor,
    pub client_requirements: Option<ClientRequirements>,
}

// Accept the previous registry for one release, while preserving the native
// process host's public runtime descriptor for existing callers.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RegistryEntry {
    id: String,
    version: String,
    directory: String,
    manifest: PathBuf,
    contract: PathBuf,
    compatibility: RuntimeCompatibility,
    #[serde(default, deserialize_with = "present")]
    runtime: Option<RuntimeDescriptor>,
    #[serde(default, deserialize_with = "present")]
    execution_profiles: Option<Vec<ExecutionProfile>>,
    client_requirements: Option<ClientRequirements>,
}

// An explicitly supplied null cannot conceal a mixed legacy/portable input.
fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

impl TryFrom<RegistryEntry> for RuntimeModule {
    type Error = String;

    fn try_from(entry: RegistryEntry) -> Result<Self, Self::Error> {
        let runtime = match (entry.runtime, entry.execution_profiles) {
            (Some(runtime), None) => runtime,
            (None, Some(profiles)) if !profiles.is_empty() => {
                let mut child = None;
                let mut previous: Option<&str> = None;
                for profile in &profiles {
                    if previous.is_some_and(|id| id >= profile.id.as_str()) {
                        return Err(format!(
                            "{}: profile IDs must be unique and sorted",
                            entry.id
                        ));
                    }
                    previous = Some(&profile.id);
                    profile
                        .validate(&entry.id)
                        .map_err(|error| format!("{}: {error}", entry.id))?;
                    if profile.transport == ExecutionTransport::Stdio
                        && child.replace(profile).is_some()
                    {
                        return Err(format!("{}: ambiguous native child profiles", entry.id));
                    }
                }
                // A worker, service or web extension must never be started as a
                // local child process, and neither may a sidecar without an
                // executable for this platform. RuntimeRegistry filters these.
                let platform = current_platform();
                match child.and_then(|profile| Some((profile, profile.entrypoint_for(platform)?))) {
                    Some((profile, entrypoint)) => RuntimeDescriptor {
                        kind: "native".into(),
                        language: profile.language.clone(),
                        entrypoint: entrypoint.into(),
                    },
                    None => {
                        let selected = child.unwrap_or(&profiles[0]);
                        RuntimeDescriptor {
                            kind: "unsupported".into(),
                            language: selected.language.clone(),
                            entrypoint: selected.files().next().unwrap_or_default().into(),
                        }
                    }
                }
            }
            _ => {
                return Err(format!(
                    "{}: expected one runtime or a nonempty executionProfiles array",
                    entry.id
                ));
            }
        };
        Ok(Self {
            id: entry.id,
            version: entry.version,
            directory: entry.directory,
            manifest: entry.manifest,
            contract: entry.contract,
            compatibility: entry.compatibility,
            runtime,
            client_requirements: entry.client_requirements,
        })
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeCompatibility {
    pub core: String,
    pub protocol: u32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeDescriptor {
    pub kind: String,
    pub language: String,
    pub entrypoint: PathBuf,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientRequirements {
    pub required: bool,
    pub version: String,
    #[serde(default)]
    pub capabilities: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnavailableModule {
    pub id: String,
    pub version: String,
    pub reason: UnavailableReason,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UnavailableReason {
    UnsupportedProtocol(u32),
    IncompatibleCore {
        requirement: String,
        actual: Version,
    },
    IncompatibleClient {
        requirement: String,
        actual: Version,
    },
}

impl RuntimeRegistry {
    /// Loads the native projection of a generated registry.
    ///
    /// `core_version` is checked against each module's `compatibility.core`
    /// and `client_version` against its `clientRequirements.version`. A module
    /// that does not match either range moves to `unavailable` instead of
    /// failing the whole registry.
    pub fn load(
        path: &Path,
        core_version: &Version,
        client_version: &Version,
    ) -> Result<Self, RegistryError> {
        let bytes = fs::read(path).map_err(|source| RegistryError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        let mut registry: Self =
            serde_json::from_slice(&bytes).map_err(|source| RegistryError::InvalidJson {
                path: path.to_path_buf(),
                source,
            })?;
        if !SUPPORTED_SCHEMAS.contains(&registry.schema_version) {
            return Err(RegistryError::UnsupportedSchema(registry.schema_version));
        }
        registry
            .modules
            .retain(|module| module.runtime.kind == "native");
        registry.validate(core_version, client_version)?;
        Ok(registry)
    }

    fn validate(
        &mut self,
        core_version: &Version,
        client_version: &Version,
    ) -> Result<(), RegistryError> {
        if !SUPPORTED_SCHEMAS.contains(&self.schema_version) {
            return Err(RegistryError::UnsupportedSchema(self.schema_version));
        }

        let mut previous: Option<&str> = None;
        for module in &self.modules {
            if !is_canonical_module_id(&module.id) {
                return Err(RegistryError::InvalidModuleId(module.id.clone()));
            }
            match previous {
                Some(id) if id == module.id => {
                    return Err(RegistryError::DuplicateModule(module.id.clone()));
                }
                Some(id) if id > module.id.as_str() => {
                    return Err(RegistryError::UnsortedModules);
                }
                _ => previous = Some(&module.id),
            }
            if module.directory != module.id {
                return Err(RegistryError::DirectoryMismatch {
                    module_id: module.id.clone(),
                    directory: module.directory.clone(),
                });
            }
            Version::parse(&module.version).map_err(|source| RegistryError::InvalidVersion {
                module_id: module.id.clone(),
                version: module.version.clone(),
                source,
            })?;
            VersionReq::parse(&module.compatibility.core).map_err(|source| {
                RegistryError::InvalidCoreRequirement {
                    module_id: module.id.clone(),
                    requirement: module.compatibility.core.clone(),
                    source,
                }
            })?;
            for (field, value) in [
                ("manifest", module.manifest.as_path()),
                ("contract", module.contract.as_path()),
                ("runtime.entrypoint", module.runtime.entrypoint.as_path()),
            ] {
                if !is_safe_relative_path(value) {
                    return Err(RegistryError::UnsafeRegistryPath {
                        module_id: module.id.clone(),
                        field,
                        path: value.to_path_buf(),
                    });
                }
            }
            if let Some(requirements) = &module.client_requirements {
                VersionReq::parse(&requirements.version).map_err(|source| {
                    RegistryError::InvalidClientRequirement {
                        module_id: module.id.clone(),
                        requirement: requirements.version.clone(),
                        source,
                    }
                })?;
            }
        }

        let mut available = Vec::with_capacity(self.modules.len());
        let mut unavailable = Vec::new();
        for module in self.modules.drain(..) {
            let reason = if module.compatibility.protocol != 1 {
                Some(UnavailableReason::UnsupportedProtocol(
                    module.compatibility.protocol,
                ))
            } else {
                let requirement = VersionReq::parse(&module.compatibility.core)
                    .expect("core requirement was validated in the first pass");
                if requirement.matches(core_version) {
                    module.client_requirements.as_ref().and_then(|client| {
                        let requirement = VersionReq::parse(&client.version)
                            .expect("client requirement was validated in the first pass");
                        (!requirement.matches(client_version)).then(|| {
                            UnavailableReason::IncompatibleClient {
                                requirement: client.version.clone(),
                                actual: client_version.clone(),
                            }
                        })
                    })
                } else {
                    Some(UnavailableReason::IncompatibleCore {
                        requirement: module.compatibility.core.clone(),
                        actual: core_version.clone(),
                    })
                }
            };
            if let Some(reason) = reason {
                unavailable.push(UnavailableModule {
                    id: module.id,
                    version: module.version,
                    reason,
                });
            } else {
                available.push(module);
            }
        }
        self.modules = available;
        self.unavailable = unavailable;
        Ok(())
    }
}

pub(crate) fn is_safe_relative_path(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && !path.is_absolute()
        && path.components().all(|component| match component {
            Component::Normal(value) => value
                .to_str()
                .is_some_and(|segment| !segment.contains(['\\', ':'])),
            _ => false,
        })
}

#[derive(Debug, Error)]
pub enum RegistryError {
    #[error("failed to read runtime registry `{path}`: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("runtime registry `{path}` is not valid JSON: {source}")]
    InvalidJson {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("unsupported runtime registry schema version {0}")]
    UnsupportedSchema(u32),
    #[error("invalid module ID `{0}` in runtime registry")]
    InvalidModuleId(String),
    #[error("runtime registry modules must be sorted by ID")]
    UnsortedModules,
    #[error("duplicate runtime registry module `{0}`")]
    DuplicateModule(String),
    #[error("module `{module_id}` directory `{directory}` does not match its immutable ID")]
    DirectoryMismatch {
        module_id: String,
        directory: String,
    },
    #[error("module `{module_id}` has invalid version `{version}`: {source}")]
    InvalidVersion {
        module_id: String,
        version: String,
        #[source]
        source: semver::Error,
    },
    #[error("module `{module_id}` has invalid core requirement `{requirement}`: {source}")]
    InvalidCoreRequirement {
        module_id: String,
        requirement: String,
        #[source]
        source: semver::Error,
    },
    #[error("module `{module_id}` has unsafe `{field}` path `{path}`")]
    UnsafeRegistryPath {
        module_id: String,
        field: &'static str,
        path: PathBuf,
    },
    #[error("module `{module_id}` has invalid client requirement `{requirement}`: {source}")]
    InvalidClientRequirement {
        module_id: String,
        requirement: String,
        #[source]
        source: semver::Error,
    },
}
