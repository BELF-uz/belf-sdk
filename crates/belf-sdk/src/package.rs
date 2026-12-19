use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Cursor, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;
use sha2::{Digest, Sha256};
use thiserror::Error;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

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
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PackageFile {
    pub path: String,
    pub sha256: String,
    pub size: u64,
}

pub fn package_module(module_root: &Path, output: &Path) -> Result<PackageResult, PackageError> {
    let root = absolute_path(module_root)?;
    let validation = validate_module(&root, ValidationLevel::Check);
    if !validation.is_valid() {
        return Err(invalid_module(validation));
    }
    let manifest = ModuleManifest::load(&root.join("belf.module.yaml"))?;
    let output = resolve_output(&root, output)?;
    ensure_output_directory(&output)?;
    let archive_name = format!("{}-{}.belf.zip", manifest.id, manifest.version);
    let archive_path = output.join(archive_name);

    let mut entries = BTreeMap::new();
    collect_entries(&root, &root, &archive_path, &mut entries)?;
    if entries.contains_key("SHA256SUMS") {
        return Err(PackageError::ReservedPath {
            path: "SHA256SUMS".to_owned(),
        });
    }
    let checksums = entries
        .iter()
        .map(|(path, contents)| format!("{}  {path}\n", sha256_hex(contents)))
        .collect::<String>();
    entries.insert("SHA256SUMS".to_owned(), checksums.into_bytes());

    let archive = create_archive(&entries)?;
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
        archive_sha256: sha256_hex(&archive),
        files,
    })
}

#[derive(Debug, Error)]
pub enum PackageError {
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

fn collect_entries(
    root: &Path,
    current: &Path,
    archive_path: &Path,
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
            if matches!(
                entry.file_name().to_string_lossy().as_ref(),
                ".git" | "target" | "node_modules" | "obj"
            ) {
                continue;
            }
            collect_entries(root, &path, archive_path, entries)?;
        } else if file_type.is_file() {
            if path == archive_path
                || display.ends_with(".belf.zip")
                || display.contains(".belf-package-tmp-")
            {
                continue;
            }
            let contents =
                fs::read(&path).map_err(|source| io_error("read package file", &path, source))?;
            entries.insert(display, contents);
        } else {
            return Err(PackageError::UnsafePath { path: display });
        }
    }
    Ok(())
}

fn create_archive(entries: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, PackageError> {
    let cursor = Cursor::new(Vec::new());
    let mut writer = ZipWriter::new(cursor);
    let timestamp = DateTime::from_date_and_time(1980, 1, 1, 0, 0, 0)
        .expect("the ZIP epoch is a valid timestamp");
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .last_modified_time(timestamp)
        .unix_permissions(0o644);
    for (path, contents) in entries {
        writer.start_file(path, options)?;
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
    let sequence = PACKAGE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let temporary = parent.join(format!(
        ".belf-package-tmp-{}-{sequence}",
        std::process::id()
    ));
    fs::write(&temporary, contents)
        .map_err(|source| io_error("write temporary archive", &temporary, source))?;
    if path.exists() {
        fs::remove_file(path).map_err(|source| io_error("replace archive", path, source))?;
    }
    if let Err(source) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(io_error("install archive", path, source));
    }
    Ok(())
}

fn resolve_output(root: &Path, output: &Path) -> Result<PathBuf, PackageError> {
    if output.is_absolute() {
        return Ok(output.to_path_buf());
    }
    if output
        .components()
        .any(|component| !matches!(component, Component::Normal(_) | Component::CurDir))
    {
        return Err(PackageError::UnsafePath {
            path: output.display().to_string(),
        });
    }
    Ok(root.join(output))
}

fn ensure_output_directory(output: &Path) -> Result<(), PackageError> {
    match fs::symlink_metadata(output) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err(PackageError::InvalidOutput {
                path: output.to_path_buf(),
            });
        }
        Ok(_) => return Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(source) => return Err(io_error("inspect output directory", output, source)),
    }
    fs::create_dir_all(output)
        .map_err(|source| io_error("create output directory", output, source))?;
    let metadata = fs::symlink_metadata(output)
        .map_err(|source| io_error("inspect output directory", output, source))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(PackageError::InvalidOutput {
            path: output.to_path_buf(),
        });
    }
    Ok(())
}

fn safe_archive_path(path: &Path) -> Result<String, PackageError> {
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(PackageError::UnsafePath {
            path: path.display().to_string(),
        });
    }
    path.to_str()
        .map(|path| path.replace('\\', "/"))
        .ok_or_else(|| PackageError::UnsafePath {
            path: path.display().to_string(),
        })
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
