use std::fs;
use std::path::{Path, PathBuf};

use crate::checks::{CheckContext, SourceFile};
use crate::languages;
use crate::{DiagnosticSeverity, ModuleContract, ModuleManifest, ValidationReport};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ValidationLevel {
    Validate,
    Check,
}

pub fn validate_module(module_root: &Path, level: ValidationLevel) -> ValidationReport {
    let mut report = ValidationReport::default();
    let root = match absolute_path(module_root) {
        Ok(root) => root,
        Err(message) => {
            report.error("BELF-FS-ROOT", module_root.display().to_string(), message);
            return report;
        }
    };
    let metadata = match fs::symlink_metadata(&root) {
        Ok(metadata) => metadata,
        Err(error) => {
            report.error(
                "BELF-FS-ROOT",
                root.display().to_string(),
                format!("cannot inspect module root: {error}"),
            );
            return report;
        }
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        report.error(
            "BELF-FS-ROOT",
            root.display().to_string(),
            "module root must be a normal directory",
        );
        return report;
    }

    check_structure(&root, &mut report);
    let mut files = Vec::new();
    collect_files(&root, &root, &mut files, &mut report);
    files.sort_by(|left, right| left.relative.cmp(&right.relative));

    let manifest_path = root.join("belf.module.yaml");
    let manifest = match ModuleManifest::load_without_schema(&manifest_path) {
        Ok(manifest) => manifest,
        Err(error) => {
            report.error("BELF-MANIFEST-LOAD", "belf.module.yaml", error.to_string());
            sort_report(&mut report);
            return report;
        }
    };
    report.extend(manifest.validate());
    if let Err(error) = ModuleManifest::load(&manifest_path) {
        report.error(
            "BELF-MANIFEST-SCHEMA",
            "belf.module.yaml",
            error.to_string(),
        );
    }

    let contract_path = root.join("contracts/module.contract.json");
    let contract = match ModuleContract::load_without_schema(&contract_path) {
        Ok(contract) => contract,
        Err(error) => {
            report.error(
                "BELF-CONTRACT-LOAD",
                "contracts/module.contract.json",
                error.to_string(),
            );
            sort_report(&mut report);
            return report;
        }
    };
    report.extend(contract.validate());
    if let Err(error) = ModuleContract::load(&contract_path) {
        report.error(
            "BELF-CONTRACT-SCHEMA",
            "contracts/module.contract.json",
            error.to_string(),
        );
    }
    if manifest.id != contract.module_id || manifest.version != contract.version {
        report.error(
            "BELF-CONTRACT-MANIFEST-MISMATCH",
            "contracts/module.contract.json",
            "contract moduleId/version must match the manifest",
        );
    }

    let context = CheckContext {
        root: &root,
        manifest: &manifest,
        contract: &contract,
        files: &files,
    };
    crate::checks::run(&context, level, &mut report);
    sort_report(&mut report);
    report
}

pub fn render_human_report(report: &ValidationReport) -> String {
    if report.is_valid() {
        return "Module is valid (0 errors).\n".to_owned();
    }
    let mut output = String::new();
    for diagnostic in &report.diagnostics {
        let severity = match diagnostic.severity {
            DiagnosticSeverity::Error => "error",
            DiagnosticSeverity::Warning => "warning",
        };
        output.push_str(&format!(
            "{severity} {} {}: {}\n",
            diagnostic.code, diagnostic.path, diagnostic.message
        ));
    }
    let errors = report
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity == DiagnosticSeverity::Error)
        .count();
    output.push_str(&format!("Module is invalid ({errors} errors).\n"));
    output
}

fn check_structure(root: &Path, report: &mut ValidationReport) {
    for relative in [
        "contracts",
        "services",
        "adapters/http",
        "adapters/events",
        "adapters/jobs",
        "db/migrations",
        "db/functions",
        "db/policies",
        "db/tests",
        "frontend",
        "tests/contracts",
        "tests/permissions",
        "tests/events",
        "tests/integration",
        "docs",
    ] {
        if !root.join(relative).is_dir() {
            report.error(
                "BELF-STRUCTURE-MISSING",
                relative,
                "required canonical directory is missing",
            );
        }
    }
}

fn collect_files(
    root: &Path,
    current: &Path,
    files: &mut Vec<SourceFile>,
    report: &mut ValidationReport,
) {
    let entries = match fs::read_dir(current) {
        Ok(entries) => entries,
        Err(error) => {
            report.error(
                "BELF-FS-READ",
                display_relative(root, current),
                format!("cannot read directory: {error}"),
            );
            return;
        }
    };
    let mut entries = match entries.collect::<Result<Vec<_>, _>>() {
        Ok(entries) => entries,
        Err(error) => {
            report.error(
                "BELF-FS-READ",
                display_relative(root, current),
                format!("cannot read directory entry: {error}"),
            );
            return;
        }
    };
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let relative = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(error) => {
                report.error(
                    "BELF-FS-READ",
                    display_relative(root, &path),
                    format!("cannot inspect entry: {error}"),
                );
                continue;
            }
        };
        if file_type.is_symlink() {
            report.error(
                "BELF-FS-SYMLINK",
                display_relative(root, &path),
                "symlinks are forbidden inside modules",
            );
            continue;
        }
        if file_type.is_dir() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            // `bin` and `dist` hold the built runtime entrypoint: packaged,
            // but not source to check.
            if matches!(name.as_ref(), ".git" | "bin" | "dist")
                || languages::is_build_cache_directory(&name)
            {
                continue;
            }
            collect_files(root, &path, files, report);
        } else if file_type.is_file() {
            files.push(SourceFile {
                relative,
                contents: fs::read_to_string(&path).ok(),
            });
        }
    }
}

fn absolute_path(path: &Path) -> Result<PathBuf, String> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        std::env::current_dir()
            .map(|current| current.join(path))
            .map_err(|error| format!("cannot resolve current directory: {error}"))
    }
}

fn display_relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn sort_report(report: &mut ValidationReport) {
    report.diagnostics.sort_by(|left, right| {
        (&left.path, &left.code, &left.message).cmp(&(&right.path, &right.code, &right.message))
    });
}
