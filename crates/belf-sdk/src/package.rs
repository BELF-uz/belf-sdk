use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::{self, Cursor, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;
use sha2::{Digest, Sha256};
use thiserror::Error;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

use crate::languages;
use crate::path_safety::{create_directory_all_without_symlinks, portable_relative};
use crate::{
    ManifestLoadError, ModuleManifest, ValidationLevel, ValidationReport, render_human_report,
    validate_module,
};

static PACKAGE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PackageResult {
    pub archive_path: PathBuf,
    pub archive_sha256: String,
    pub files: Vec<PackageFile>,
    /// Unsigned canonical JSON for detached signing by release infrastructure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Vec<u8>>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PackageFile {
    pub path: String,
    pub sha256: String,
    pub size: u64,
}

pub fn package_module(module_root: &Path, output: &Path) -> Result<PackageResult, PackageError> {
    build(module_root, output, None)
}

pub fn package_module_with_metadata(
    module_root: &Path,
    output: &Path,
    context: &crate::PackageBuildContext,
) -> Result<PackageResult, PackageError> {
    build(module_root, output, Some(context))
}

fn build(
    module_root: &Path,
    output: &Path,
    context: Option<&crate::PackageBuildContext>,
) -> Result<PackageResult, PackageError> {
    let root = absolute_path(module_root)?;
    let validation = validate_module(&root, ValidationLevel::Check);
    if !validation.is_valid() {
        return Err(invalid_module(validation));
    }
    let manifest = ModuleManifest::load(&root.join("belf.module.yaml"))?;
    let profiles = manifest
        .normalized_execution_profiles()
        .map_err(invalid_module)?;
    let mut required = BTreeSet::new();
    let mut executables = BTreeSet::new();
    for profile in &profiles {
        let native = profile.kind == crate::ExecutionProfileKind::NativeSidecar;
        if let Some(entrypoint) = &profile.entrypoint {
            let path = platform_runtime_entrypoint(entrypoint, cfg!(windows) && native);
            if native || manifest.runtime.is_some() {
                executables.insert(path.clone());
            }
            required.insert(path);
        }
        // Per-platform executables are named exactly, `.exe` included.
        for path in profile.platforms.values() {
            executables.insert(path.clone());
            required.insert(path.clone());
        }
        required.extend(profile.dockerfile.iter().cloned());
    }
    let output = resolve_output(&root, output)?;
    let unsigned = context.map(|c| c.prepare(&manifest)).transpose()?;
    let archive_name = format!("{}-{}.belf.zip", manifest.id, manifest.version);
    let archive_path = output.join(archive_name);

    if context.is_none() {
        ensure_output_directory(&output)?;
    }
    let mut entries = BTreeMap::new();
    collect_entries(&root, &root, &archive_path, &required, false, &mut entries)?;
    reject_normalized_collisions(&entries)?;
    for path in required {
        if !entries.contains_key(&path) {
            return Err(PackageError::MissingRuntimeArtifact { path });
        }
    }
    for reserved in [IDENTITY_MARKER, "SHA256SUMS"] {
        if entries
            .keys()
            .any(|path| path.eq_ignore_ascii_case(reserved))
        {
            return Err(PackageError::ReservedPath {
                path: reserved.to_owned(),
            });
        }
    }
    entries.insert(
        IDENTITY_MARKER.to_owned(),
        identity_marker(manifest.id.as_str(), &manifest.version),
    );
    let checksums = entries
        .iter()
        .map(|(path, contents)| format!("{}  {path}\n", sha256_hex(contents)))
        .collect::<String>();
    entries.insert("SHA256SUMS".to_owned(), checksums.into_bytes());

    let archive = create_archive(&entries, &executables)?;
    let archive_sha256 = sha256_hex(&archive);
    let metadata = unsigned
        .map(|mut m| {
            m.byte_length = archive.len() as u64;
            m.package_digest = format!("sha256:{archive_sha256}");
            m.canonical()
        })
        .transpose()?;
    if context.is_some() {
        ensure_output_directory(&output)?;
    }
    replace_archive(&archive_path, &archive)?;
    let files = entries
        .iter()
        .map(|(path, contents)| PackageFile {
            path: path.clone(),
            sha256: sha256_hex(contents),
            size: contents.len() as u64,
        })
        .collect();

    Ok(PackageResult {
        archive_path,
        archive_sha256,
        metadata,
        files,
    })
}

fn reject_normalized_collisions(entries: &BTreeMap<String, Vec<u8>>) -> Result<(), PackageError> {
    let mut normalized = BTreeMap::new();
    for path in entries.keys() {
        let key = path.to_ascii_lowercase();
        if let Some(existing) = normalized.insert(key, path) {
            return Err(PackageError::DuplicatePath {
                path: format!("{existing} / {path}"),
            });
        }
    }
    Ok(())
}

#[derive(Debug, Error)]
pub enum PackageError {
    #[error(transparent)]
    Metadata(#[from] belf_entitlement::Error),
    #[error("module validation failed:\n{rendered}")]
    InvalidModule {
        diagnostics: ValidationReport,
        rendered: String,
    },
    #[error(transparent)]
    Manifest(#[from] ManifestLoadError),
    #[error("failed to {action} `{path}`: {source}")]
    Io {
        action: &'static str,
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("symlink `{path}` is forbidden in a module package")]
    Symlink { path: String },
    #[error("unsafe package path `{path}`")]
    UnsafePath { path: String },
    #[error("package paths normalize to the same archive entry `{path}`")]
    DuplicatePath { path: String },
    #[error("declared runtime artifact `{path}` is missing or unsafe")]
    MissingRuntimeArtifact { path: String },
    #[error("module file `{path}` uses a package-reserved path")]
    ReservedPath { path: String },
    #[error("output path `{path}` must be a normal directory")]
    InvalidOutput { path: PathBuf },
    #[error(transparent)]
    Zip(#[from] zip::result::ZipError),
}

fn invalid_module(diagnostics: ValidationReport) -> PackageError {
    let rendered = render_human_report(&diagnostics);
    PackageError::InvalidModule {
        diagnostics,
        rendered,
    }
}

/// Collects package files beneath `current`.
///
/// Build and tool directories are skipped: version control, language build
/// caches, nested .NET `bin/` output, and the root `artifacts/` folder. A
/// skipped directory that contains a required profile file (an entrypoint, a
/// platform executable, or a Dockerfile) is still entered, but only along the
/// path to that file, and the file's own directory is collected in full. A
/// layout such as `dist/bin/server` therefore keeps its executable and the
/// files beside it, without pulling in the rest of a build cache.
fn collect_entries(
    root: &Path,
    current: &Path,
    archive_path: &Path,
    required: &BTreeSet<String>,
    toward_required_only: bool,
    entries: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), PackageError> {
    let mut directory_entries = fs::read_dir(current)
        .map_err(|source| io_error("read directory", current, source))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|source| io_error("read directory entry", current, source))?;
    directory_entries.sort_by_key(|entry| entry.file_name());
    for entry in directory_entries {
        let path = entry.path();
        let relative = path
            .strip_prefix(root)
            .map_err(|_| PackageError::UnsafePath {
                path: path.display().to_string(),
            })?;
        let display = safe_archive_path(relative)?;
        let file_type = entry
            .file_type()
            .map_err(|source| io_error("inspect package entry", &path, source))?;
        if file_type.is_symlink() {
            return Err(PackageError::Symlink { path: display });
        }
        if file_type.is_dir() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let at_root = current == root;
            let holds_required = required.iter().any(|path| {
                path.strip_prefix(display.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
            });
            let excluded = (name == "bin" && !at_root)
                || (name == "artifacts" && at_root)
                || matches!(name.as_ref(), ".git" | ".superpowers")
                || languages::is_build_cache_directory(&name);
            if !holds_required && (excluded || toward_required_only) {
                continue;
            }
            let required_directory = required.iter().any(|path| {
                Path::new(path)
                    .parent()
                    .is_some_and(|parent| parent == Path::new(&display))
            });
            let toward_only = (toward_required_only || excluded) && !required_directory;
            collect_entries(root, &path, archive_path, required, toward_only, entries)?;
        } else if file_type.is_file() {
            if toward_required_only {
                continue;
            }
            if path == archive_path
                || display.ends_with(".belf.zip")
                || display.contains(".belf-package-tmp-")
            {
                continue;
            }
            let contents =
                fs::read(&path).map_err(|source| io_error("read package file", &path, source))?;
            if entries.insert(display.clone(), contents).is_some() {
                return Err(PackageError::DuplicatePath { path: display });
            }
        } else {
            return Err(PackageError::UnsafePath { path: display });
        }
    }
    Ok(())
}

fn create_archive(
    entries: &BTreeMap<String, Vec<u8>>,
    executables: &BTreeSet<String>,
) -> Result<Vec<u8>, PackageError> {
    let cursor = Cursor::new(Vec::new());
    let mut writer = ZipWriter::new(cursor);
    let timestamp = DateTime::from_date_and_time(1980, 1, 1, 0, 0, 0)
        .expect("the ZIP epoch is a valid timestamp");
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .last_modified_time(timestamp);
    for (path, contents) in entries {
        let permissions = if executables.contains(path) {
            0o755
        } else {
            0o644
        };
        writer.start_file(path, options.unix_permissions(permissions))?;
        writer
            .write_all(contents)
            .map_err(|source| io_error("write archive entry", Path::new(path), source))?;
    }
    let cursor = writer.finish()?;
    Ok(cursor.into_inner())
}

fn replace_archive(path: &Path, contents: &[u8]) -> Result<(), PackageError> {
    let parent = path.parent().ok_or_else(|| PackageError::InvalidOutput {
        path: path.to_path_buf(),
    })?;
    let (temporary, mut file) = (0..100)
        .find_map(|_| {
            let sequence = PACKAGE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let temporary = parent.join(format!(
                ".belf-package-tmp-{}-{sequence}",
                std::process::id()
            ));
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)
            {
                Ok(file) => Some(Ok((temporary, file))),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => None,
                Err(source) => Some(Err(io_error(
                    "create temporary archive",
                    &temporary,
                    source,
                ))),
            }
        })
        .transpose()?
        .ok_or_else(|| PackageError::InvalidOutput {
            path: parent.to_path_buf(),
        })?;
    if let Err(source) = file.write_all(contents).and_then(|()| file.sync_all()) {
        let _ = fs::remove_file(&temporary);
        return Err(io_error("write temporary archive", &temporary, source));
    }
    drop(file);

    let sequence = PACKAGE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let backup = parent.join(format!(
        ".belf-package-backup-{}-{sequence}",
        std::process::id()
    ));
    let had_existing = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            let _ = fs::remove_file(&temporary);
            return Err(PackageError::InvalidOutput {
                path: path.to_path_buf(),
            });
        }
        Ok(_) => {
            fs::rename(path, &backup).map_err(|source| io_error("backup archive", path, source))?;
            true
        }
        Err(source) if source.kind() == io::ErrorKind::NotFound => false,
        Err(source) => {
            let _ = fs::remove_file(&temporary);
            return Err(io_error("inspect archive", path, source));
        }
    };
    if let Err(source) = fs::rename(&temporary, path) {
        if had_existing {
            let _ = fs::rename(&backup, path);
        }
        let _ = fs::remove_file(&temporary);
        return Err(io_error("install archive", path, source));
    }
    if had_existing {
        fs::remove_file(&backup)
            .map_err(|source| io_error("remove archive backup", &backup, source))?;
    }
    Ok(())
}

/// The installed-version marker that BELF Client and the native host read
/// before they activate a module version.
const IDENTITY_MARKER: &str = "module.json";

fn identity_marker(id: &str, version: &str) -> Vec<u8> {
    let mut marker =
        serde_json::to_vec_pretty(&serde_json::json!({ "id": id, "version": version }))
            .expect("a JSON object of two strings serializes");
    marker.push(b'\n');
    marker
}

fn platform_runtime_entrypoint(entrypoint: &str, windows: bool) -> String {
    if windows && Path::new(entrypoint).extension().is_none() {
        format!("{entrypoint}.exe")
    } else {
        entrypoint.to_owned()
    }
}

fn resolve_output(root: &Path, output: &Path) -> Result<PathBuf, PackageError> {
    if output.is_absolute() {
        return Ok(output.to_path_buf());
    }
    if portable_relative(output).is_err() {
        return Err(PackageError::UnsafePath {
            path: output.display().to_string(),
        });
    }
    Ok(root.join(output))
}

fn ensure_output_directory(output: &Path) -> Result<(), PackageError> {
    create_directory_all_without_symlinks(output).map_err(|_| PackageError::InvalidOutput {
        path: output.to_path_buf(),
    })
}

fn safe_archive_path(path: &Path) -> Result<String, PackageError> {
    if portable_relative(path).is_err() {
        return Err(PackageError::UnsafePath {
            path: path.display().to_string(),
        });
    }

    let components = path
        .components()
        .map(|component| match component {
            Component::Normal(segment) => {
                segment.to_str().ok_or_else(|| PackageError::UnsafePath {
                    path: path.display().to_string(),
                })
            }
            _ => Err(PackageError::UnsafePath {
                path: path.display().to_string(),
            }),
        })
        .collect::<Result<Vec<_>, _>>()?;

    Ok(join_archive_path(components))
}

fn join_archive_path<'a>(components: impl IntoIterator<Item = &'a str>) -> String {
    components.into_iter().collect::<Vec<_>>().join("/")
}

fn absolute_path(path: &Path) -> Result<PathBuf, PackageError> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        std::env::current_dir()
            .map(|current| current.join(path))
            .map_err(|source| io_error("resolve module root", path, source))
    }
}

fn io_error(action: &'static str, path: &Path, source: io::Error) -> PackageError {
    PackageError::Io {
        action,
        path: path.to_path_buf(),
        source,
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod platform_path_tests {
    use super::{join_archive_path, platform_runtime_entrypoint};

    #[test]
    fn archive_paths_join_platform_components_with_zip_separators() {
        assert_eq!(
            join_archive_path(["bin", "employee-monitoring.exe"]),
            "bin/employee-monitoring.exe"
        );
    }

    #[test]
    fn windows_packages_exe_while_manifest_stays_extension_neutral() {
        assert_eq!(
            platform_runtime_entrypoint("bin/employee-monitoring", true),
            "bin/employee-monitoring.exe"
        );
    }

    #[test]
    fn unix_packages_the_manifest_entrypoint_verbatim() {
        assert_eq!(
            platform_runtime_entrypoint("bin/employee-monitoring", false),
            "bin/employee-monitoring"
        );
    }

    #[test]
    fn windows_preserves_an_explicit_extension() {
        assert_eq!(
            platform_runtime_entrypoint("runtime/index.js", true),
            "runtime/index.js"
        );
    }
}

#[test]
fn rejects_case_folded_collisions_on_every_filesystem() {
    let entries = BTreeMap::from([
        ("Readme.txt".into(), b"first".to_vec()),
        ("README.TXT".into(), b"second".to_vec()),
    ]);
    assert!(matches!(
        reject_normalized_collisions(&entries),
        Err(PackageError::DuplicatePath { .. })
    ));
}
