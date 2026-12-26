use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::RuntimeModule;
use crate::registry::is_safe_relative_path;

#[derive(Clone, Debug)]
pub struct InstalledModule {
    modules_root: PathBuf,
    descriptor: RuntimeModule,
    module_id: String,
    version: String,
    version_root: PathBuf,
    executable: PathBuf,
    executable_sha256: [u8; 32],
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ModulePointer {
    module_id: String,
    version: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModuleIdentity {
    id: String,
    version: String,
}

impl InstalledModule {
    pub fn resolve(modules_root: &Path, module: &RuntimeModule) -> Result<Self, InstallError> {
        if !is_safe_relative_path(&module.runtime.entrypoint) {
            return Err(InstallError::UnsafePath {
                field: "runtime.entrypoint",
                path: module.runtime.entrypoint.clone(),
            });
        }
        if symlink_metadata(modules_root)?.file_type().is_symlink() {
            return Err(InstallError::Symlink(modules_root.to_path_buf()));
        }
        let canonical_root = canonical_directory(modules_root)?;
        let module_root = canonical_child(&canonical_root, Path::new(&module.id), true)?;

        let disabled = module_root.join("disabled.json");
        if fs::symlink_metadata(&disabled).is_ok() {
            return Err(InstallError::Disabled(module.id.clone()));
        }

        let pointer_path = canonical_child(&module_root, Path::new("current.json"), false)?;
        let pointer: ModulePointer = read_json(&pointer_path)?;
        if pointer.module_id != module.id {
            return Err(InstallError::PointerIdentity {
                expected: module.id.clone(),
                actual: pointer.module_id,
            });
        }
        Version::parse(&pointer.version)
            .map_err(|_| InstallError::UnsafeVersion(pointer.version.clone()))?;
        if pointer.version != module.version {
            return Err(InstallError::VersionMismatch {
                expected: module.version.clone(),
                actual: pointer.version,
            });
        }

        let versions_root = canonical_child(&module_root, Path::new("versions"), true)?;
        let version_root = canonical_child(&versions_root, Path::new(&pointer.version), true)?;
        let marker_path = canonical_child(&version_root, Path::new("module.json"), false)?;
        let identity: ModuleIdentity = read_json(&marker_path)?;
        if identity.id != module.id || identity.version != pointer.version {
            return Err(InstallError::MarkerIdentity {
                expected_id: module.id.clone(),
                expected_version: pointer.version,
                actual_id: identity.id,
                actual_version: identity.version,
            });
        }

        let executable_relative =
            platform_executable_relative_path(&module.runtime.entrypoint, cfg!(windows));
        reject_symlinks(&version_root, &executable_relative)?;
        let executable_path = version_root.join(&executable_relative);
        let metadata = match fs::symlink_metadata(&executable_path) {
            Ok(metadata) => metadata,
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
                return Err(InstallError::MissingExecutable(executable_path));
            }
            Err(source) => {
                return Err(InstallError::Io {
                    path: executable_path,
                    source,
                });
            }
        };
        if metadata.file_type().is_symlink() {
            return Err(InstallError::Symlink(executable_path));
        }
        if !metadata.is_file() {
            return Err(InstallError::MissingExecutable(executable_path));
        }
        let executable = executable_path
            .canonicalize()
            .map_err(|source| InstallError::Io {
                path: executable_path.clone(),
                source,
            })?;
        if !executable.starts_with(&version_root) {
            return Err(InstallError::PathEscape(executable));
        }

        let executable_sha256 = hash_file(&executable)?;
        Ok(Self {
            modules_root: canonical_root,
            descriptor: module.clone(),
            module_id: module.id.clone(),
            version: module.version.clone(),
            version_root,
            executable,
            executable_sha256,
        })
    }

    pub fn module_id(&self) -> &str {
        &self.module_id
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn version_root(&self) -> &Path {
        &self.version_root
    }

    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Digest captured while validating the immutable installed executable.
    pub fn executable_sha256(&self) -> &[u8; 32] {
        &self.executable_sha256
    }

    pub(crate) fn revalidate_for_launch(&self) -> Result<Self, InstallError> {
        let current = Self::resolve(&self.modules_root, &self.descriptor)?;
        if current.executable_sha256 != self.executable_sha256 {
            return Err(InstallError::ExecutableChanged(current.executable));
        }
        Ok(current)
    }
}

fn hash_file(path: &Path) -> Result<[u8; 32], InstallError> {
    let mut file = File::open(path).map_err(|source| InstallError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let mut digest = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer).map_err(|source| InstallError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    Ok(digest.finalize().into())
}

fn reject_symlinks(root: &Path, relative: &Path) -> Result<(), InstallError> {
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(component) = component else {
            return Err(InstallError::UnsafePath {
                field: "runtime.entrypoint",
                path: relative.to_path_buf(),
            });
        };
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(InstallError::Symlink(current));
            }
            Ok(_) => {}
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => break,
            Err(source) => {
                return Err(InstallError::Io {
                    path: current,
                    source,
                });
            }
        }
    }
    Ok(())
}

fn canonical_directory(path: &Path) -> Result<PathBuf, InstallError> {
    let canonical = path.canonicalize().map_err(|source| InstallError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    if !canonical.is_dir() {
        return Err(InstallError::NotDirectory(canonical));
    }
    Ok(canonical)
}

fn canonical_child(root: &Path, relative: &Path, directory: bool) -> Result<PathBuf, InstallError> {
    if !is_safe_relative_path(relative) {
        return Err(InstallError::UnsafePath {
            field: "installed module",
            path: relative.to_path_buf(),
        });
    }
    let path = root.join(relative);
    let metadata = symlink_metadata(&path)?;
    if metadata.file_type().is_symlink() {
        return Err(InstallError::Symlink(path));
    }
    if directory && !metadata.is_dir() {
        return Err(InstallError::NotDirectory(path));
    }
    if !directory && !metadata.is_file() {
        return Err(InstallError::MissingFile(path));
    }
    let canonical = path.canonicalize().map_err(|source| InstallError::Io {
        path: path.clone(),
        source,
    })?;
    if !canonical.starts_with(root) {
        return Err(InstallError::PathEscape(canonical));
    }
    Ok(canonical)
}

fn symlink_metadata(path: &Path) -> Result<fs::Metadata, InstallError> {
    fs::symlink_metadata(path).map_err(|source| InstallError::Io {
        path: path.to_path_buf(),
        source,
    })
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, InstallError> {
    let bytes = fs::read(path).map_err(|source| InstallError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    serde_json::from_slice(&bytes).map_err(|source| InstallError::InvalidJson {
        path: path.to_path_buf(),
        source,
    })
}

fn platform_executable_relative_path(entrypoint: &Path, windows: bool) -> PathBuf {
    if windows && entrypoint.extension().is_none() {
        let mut executable = entrypoint.as_os_str().to_os_string();
        executable.push(".exe");
        PathBuf::from(executable)
    } else {
        entrypoint.to_path_buf()
    }
}

#[derive(Debug, Error)]
pub enum InstallError {
    #[error("module `{0}` is disabled")]
    Disabled(String),
    #[error("unsafe module version `{0}`")]
    UnsafeVersion(String),
    #[error("module pointer identity mismatch: expected `{expected}`, got `{actual}`")]
    PointerIdentity { expected: String, actual: String },
    #[error("active module version mismatch: expected `{expected}`, got `{actual}`")]
    VersionMismatch { expected: String, actual: String },
    #[error(
        "module marker mismatch: expected `{expected_id}`@`{expected_version}`, got `{actual_id}`@`{actual_version}`"
    )]
    MarkerIdentity {
        expected_id: String,
        expected_version: String,
        actual_id: String,
        actual_version: String,
    },
    #[error("unsafe {field} path `{path}`")]
    UnsafePath { field: &'static str, path: PathBuf },
    #[error("symlinks are not allowed in installed module paths: `{0}`")]
    Symlink(PathBuf),
    #[error("installed module path escapes its trusted root: `{0}`")]
    PathEscape(PathBuf),
    #[error("installed module path is not a directory: `{0}`")]
    NotDirectory(PathBuf),
    #[error("installed module file is missing: `{0}`")]
    MissingFile(PathBuf),
    #[error("declared module executable is missing: `{0}`")]
    MissingExecutable(PathBuf),
    #[error("declared module executable changed after installation validation: `{0}`")]
    ExecutableChanged(PathBuf),
    #[error("failed to access installed module path `{path}`: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("installed module JSON `{path}` is invalid: {source}")]
    InvalidJson {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
}

#[cfg(test)]
mod platform_path_tests {
    use super::platform_executable_relative_path;
    use std::path::Path;

    #[test]
    fn windows_adds_exe_to_an_extension_neutral_entrypoint() {
        assert_eq!(
            platform_executable_relative_path(Path::new("bin/employee-monitoring"), true),
            Path::new("bin/employee-monitoring.exe")
        );
    }

    #[test]
    fn unix_keeps_the_extension_neutral_entrypoint() {
        assert_eq!(
            platform_executable_relative_path(Path::new("bin/employee-monitoring"), false),
            Path::new("bin/employee-monitoring")
        );
    }

    #[test]
    fn windows_preserves_an_explicit_extension() {
        assert_eq!(
            platform_executable_relative_path(Path::new("bin/legacy-module.dll"), true),
            Path::new("bin/legacy-module.dll")
        );
    }
}
