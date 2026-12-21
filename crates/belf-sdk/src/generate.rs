use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::contract::ModuleContract;
use crate::languages;
use crate::path_safety::{ensure_existing_parent_directories, ensure_within};
use crate::{ModuleManifest, ValidationReport};

static GENERATION_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GeneratedFiles {
    pub source_hash: String,
    pub files: Vec<PathBuf>,
}

pub fn generate_bindings(module_root: &Path) -> Result<GeneratedFiles, GenerateError> {
    let root = absolute_path(module_root)?;
    for relative in [
        Path::new("belf.module.yaml"),
        Path::new("contracts/module.contract.json"),
    ] {
        ensure_within(&root, relative)
            .map_err(|error| GenerateError::UnsafeGeneratedPath(error.path))?;
    }
    let manifest = ModuleManifest::load(&root.join("belf.module.yaml"))?;
    require_valid("manifest", manifest.validate())?;
    let contract = ModuleContract::load(&root.join("contracts/module.contract.json"))?;
    require_valid("contract", contract.validate())?;
    if manifest.id != contract.module_id || manifest.version != contract.version {
        return Err(GenerateError::SourceMismatch {
            manifest_id: manifest.id.to_string(),
            manifest_version: manifest.version,
            contract_id: contract.module_id.to_string(),
            contract_version: contract.version,
        });
    }

    let (source_hash, mut outputs) = expected_bindings(&manifest, &contract)?;

    let file_hashes = outputs
        .iter()
        .map(|(name, contents)| (name.clone(), sha256_hex(contents.as_bytes())))
        .collect::<BTreeMap<_, _>>();
    let metadata = GenerationMetadata {
        schema_version: 1,
        generator_version: env!("CARGO_PKG_VERSION"),
        module_id: manifest.id.as_str(),
        source_hash: &source_hash,
        files: file_hashes,
    };
    outputs.insert("generation.json".to_owned(), json_pretty(&metadata)?);

    let generated_relative = Path::new("contracts/generated");
    ensure_generated_directory(&root, generated_relative)?;
    let generated_root = root.join(generated_relative);
    let mut files = Vec::new();
    for (name, contents) in outputs {
        let relative = PathBuf::from("contracts/generated").join(&name);
        replace_generated_file(&generated_root.join(name), contents.as_bytes())?;
        files.push(relative);
    }
    files.sort();

    Ok(GeneratedFiles { source_hash, files })
}

pub(crate) fn expected_bindings(
    manifest: &ModuleManifest,
    contract: &ModuleContract,
) -> Result<(String, BTreeMap<String, String>), GenerateError> {
    let source_hash = canonical_source_hash(manifest, contract)?;
    let outputs = languages::all()
        .filter_map(|pack| pack.binding.as_ref())
        .map(|binding| {
            (
                binding.file_name.to_owned(),
                (binding.generate)(manifest, contract, &source_hash),
            )
        })
        .collect();
    Ok((source_hash, outputs))
}

fn require_valid(source_kind: &'static str, report: ValidationReport) -> Result<(), GenerateError> {
    if report.is_valid() {
        Ok(())
    } else {
        Err(GenerateError::InvalidSource {
            source_kind,
            diagnostics: report
                .diagnostics
                .into_iter()
                .map(|diagnostic| diagnostic.code)
                .collect(),
        })
    }
}

pub(crate) fn canonical_source_hash(
    manifest: &ModuleManifest,
    contract: &ModuleContract,
) -> Result<String, GenerateError> {
    let mut hasher = Sha256::new();
    hasher.update(serde_json::to_vec(manifest)?);
    hasher.update([0]);
    hasher.update(serde_json::to_vec(contract)?);
    Ok(hex(&hasher.finalize()))
}

fn ensure_generated_directory(root: &Path, relative: &Path) -> Result<(), GenerateError> {
    ensure_within(root, relative)
        .map_err(|error| GenerateError::UnsafeGeneratedPath(error.path))?;
    ensure_existing_parent_directories(root, relative)
        .map_err(|error| GenerateError::UnsafeGeneratedPath(error.path))?;
    let path = root.join(relative);
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err(GenerateError::UnsafeGeneratedPath(path));
        }
        Ok(_) => return Ok(()),
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => {}
        Err(source) => {
            return Err(GenerateError::Io {
                action: "inspect generated directory",
                path,
                source,
            });
        }
    }
    fs::create_dir(&path).map_err(|source| GenerateError::Io {
        action: "create generated directory",
        path,
        source,
    })
}

fn replace_generated_file(path: &Path, contents: &[u8]) -> Result<(), GenerateError> {
    if let Ok(metadata) = fs::symlink_metadata(path)
        && metadata.file_type().is_symlink()
    {
        return Err(GenerateError::UnsafeGeneratedPath(path.to_path_buf()));
    }
    if fs::read(path).is_ok_and(|existing| existing == contents) {
        return Ok(());
    }

    let sequence = GENERATION_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| GenerateError::UnsafeGeneratedPath(path.to_path_buf()))?;
    let temporary = path.with_file_name(format!(
        ".{file_name}.belf-generate-{}-{sequence}",
        std::process::id()
    ));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|source| GenerateError::Io {
            action: "create generated temporary file",
            path: temporary.clone(),
            source,
        })?;
    if let Err(source) = file.write_all(contents) {
        let _ = fs::remove_file(&temporary);
        return Err(GenerateError::Io {
            action: "write generated temporary file",
            path: temporary,
            source,
        });
    }

    let backup = path.with_file_name(format!(
        ".{file_name}.belf-generate-backup-{}-{sequence}",
        std::process::id()
    ));
    let had_existing = path.exists();
    if had_existing {
        fs::rename(path, &backup).map_err(|source| GenerateError::Io {
            action: "backup generated file",
            path: path.to_path_buf(),
            source,
        })?;
    }
    if let Err(source) = fs::rename(&temporary, path) {
        if had_existing {
            let _ = fs::rename(&backup, path);
        }
        let _ = fs::remove_file(&temporary);
        return Err(GenerateError::Io {
            action: "install generated file",
            path: path.to_path_buf(),
            source,
        });
    }
    if had_existing {
        fs::remove_file(&backup).map_err(|source| GenerateError::Io {
            action: "remove generated backup",
            path: backup,
            source,
        })?;
    }
    Ok(())
}

fn absolute_path(path: &Path) -> Result<PathBuf, GenerateError> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        std::env::current_dir()
            .map(|current| current.join(path))
            .map_err(|source| GenerateError::Io {
                action: "resolve module root",
                path: path.to_path_buf(),
                source,
            })
    }
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        write!(output, "{byte:02x}").expect("writing to String cannot fail");
    }
    output
}

fn json_pretty<T: Serialize>(value: &T) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(value).map(|mut contents| {
        contents.push('\n');
        contents
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GenerationMetadata<'a> {
    schema_version: u32,
    generator_version: &'a str,
    module_id: &'a str,
    source_hash: &'a str,
    files: BTreeMap<String, String>,
}

#[derive(Debug, Error)]
pub enum GenerateError {
    #[error("{source_kind} source is invalid: {diagnostics:?}")]
    InvalidSource {
        source_kind: &'static str,
        diagnostics: Vec<String>,
    },
    #[error(
        "manifest {manifest_id}@{manifest_version} does not match contract {contract_id}@{contract_version}"
    )]
    SourceMismatch {
        manifest_id: String,
        manifest_version: String,
        contract_id: String,
        contract_version: String,
    },
    #[error("generated path `{0}` is unsafe")]
    UnsafeGeneratedPath(PathBuf),
    #[error(transparent)]
    LoadManifest(#[from] crate::ManifestLoadError),
    #[error(transparent)]
    LoadContract(#[from] crate::ContractLoadError),
    #[error("failed to serialize generated metadata: {0}")]
    Json(#[from] serde_json::Error),
    #[error("failed to {action} at `{path}`: {source}")]
    Io {
        action: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}
