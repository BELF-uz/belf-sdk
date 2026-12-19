use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use belf_sdk::{ModuleContract, ModuleManifest, Preset, ScaffoldOptions, scaffold_module};

static TEMP_SEQUENCE: AtomicUsize = AtomicUsize::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new(label: &str) -> Self {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "belf-sdk-scaffold-{label}-{}-{sequence}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn options(root: &Path, id: &str, preset: Preset) -> ScaffoldOptions {
    ScaffoldOptions {
        module_id: id.to_owned(),
        preset,
        language: None,
        destination: root.to_path_buf(),
        in_place: false,
    }
}

#[test]
fn fullstack_scaffold_has_the_canonical_module_boundaries() {
    let temp = TestDirectory::new("tree");
    let result = scaffold_module(options(temp.path(), "calendar", Preset::Fullstack)).unwrap();

    for relative in [
        "contracts/generated",
        "services",
        "adapters/http",
        "adapters/events",
        "adapters/jobs",
        "db/migrations",
        "db/functions",
        "db/policies",
        "db/tests",
        "frontend/i18n",
        "frontend/styles",
        "frontend/tests",
        "tests/contracts",
        "tests/permissions",
        "tests/events",
        "tests/integration",
        "docs",
    ] {
        assert!(result.root.join(relative).is_dir(), "missing {relative}");
    }

    for relative in [
        "belf.module.yaml",
        "contracts/module.contract.json",
        "services/calendar-service.ts",
        "frontend/api.js",
        "frontend/i18n/ru.json",
        "frontend/i18n/en.json",
        "frontend/styles/calendar.css",
        "docs/MODULE.md",
        "README.md",
    ] {
        assert!(result.root.join(relative).is_file(), "missing {relative}");
    }
}

#[test]
fn substitutes_the_id_into_namespaces_without_framework_coupling() {
    let temp = TestDirectory::new("names");
    let result = scaffold_module(options(
        temp.path(),
        "employee-monitoring",
        Preset::Fullstack,
    ))
    .unwrap();
    let service =
        fs::read_to_string(result.root.join("services/employee-monitoring-service.ts")).unwrap();
    let styles =
        fs::read_to_string(result.root.join("frontend/styles/employee-monitoring.css")).unwrap();

    assert!(service.contains("employee-monitoring"));
    assert!(!service.to_ascii_lowercase().contains("express"));
    assert!(styles.contains(".belf-module-employee-monitoring-root"));
}

#[test]
fn fullstack_manifest_and_contract_are_valid_sources_of_truth() {
    let temp = TestDirectory::new("fullstack-manifest");
    let result = scaffold_module(options(temp.path(), "calendar", Preset::Fullstack)).unwrap();

    let manifest = ModuleManifest::load(&result.root.join("belf.module.yaml")).unwrap();
    let contract =
        ModuleContract::load(&result.root.join("contracts/module.contract.json")).unwrap();

    assert!(manifest.validate().is_valid());
    assert!(contract.validate().is_valid());
    assert_eq!(manifest.runtime.kind, "node");
    assert_eq!(manifest.runtime.language, "typescript");
    assert!(manifest.frontend.is_some());
    assert_eq!(contract.module_id.as_str(), "calendar");
}

#[test]
fn native_csharp_manifest_omits_optional_database_and_frontend_contributions() {
    let temp = TestDirectory::new("native");
    let result = scaffold_module(options(temp.path(), "proctoring", Preset::Native)).unwrap();
    let manifest = ModuleManifest::load(&result.root.join("belf.module.yaml")).unwrap();

    assert!(manifest.validate().is_valid());
    assert_eq!(manifest.runtime.kind, "native");
    assert_eq!(manifest.runtime.language, "csharp");
    assert!(manifest.data.tables.is_empty());
    assert!(manifest.data.storage.is_empty());
    assert!(manifest.frontend.is_none());
    assert!(
        !fs::read_to_string(result.root.join("belf.module.yaml"))
            .unwrap()
            .contains("frontend:")
    );
    assert!(result.root.join("services/proctoring-service.cs").is_file());
    assert!(result.root.join("Belf.Proctoring.Module.csproj").is_file());
}

#[test]
fn refuses_to_overwrite_a_non_empty_destination() {
    let temp = TestDirectory::new("collision");
    let destination = temp.path().join("calendar");
    fs::create_dir_all(&destination).unwrap();
    fs::write(destination.join("owned.txt"), "keep me").unwrap();

    let error = scaffold_module(options(temp.path(), "calendar", Preset::Fullstack)).unwrap_err();

    assert!(error.to_string().contains("not empty"));
    assert_eq!(
        fs::read_to_string(destination.join("owned.txt")).unwrap(),
        "keep me"
    );
}

#[test]
fn in_place_generation_uses_an_existing_empty_directory() {
    let temp = TestDirectory::new("in-place");
    let mut options = options(temp.path(), "calendar", Preset::Fullstack);
    options.in_place = true;

    let result = scaffold_module(options).unwrap();

    assert_eq!(result.root, temp.path());
    assert!(temp.path().join("belf.module.yaml").is_file());
    assert!(!temp.path().join("calendar").exists());
}

#[test]
fn rejects_traversal_ids_before_writing_any_file() {
    let temp = TestDirectory::new("traversal");

    let error = scaffold_module(options(temp.path(), "../core", Preset::Fullstack)).unwrap_err();

    assert!(error.to_string().contains("invalid module ID"));
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
}

#[test]
fn identical_inputs_create_byte_for_byte_identical_files() {
    let left = TestDirectory::new("deterministic-left");
    let right = TestDirectory::new("deterministic-right");
    let left_result = scaffold_module(options(left.path(), "calendar", Preset::Fullstack)).unwrap();
    let right_result =
        scaffold_module(options(right.path(), "calendar", Preset::Fullstack)).unwrap();

    assert_eq!(snapshot(&left_result.root), snapshot(&right_result.root));
}

fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn visit(root: &Path, current: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
        let mut entries = fs::read_dir(current)
            .unwrap()
            .map(|entry| entry.unwrap())
            .collect::<Vec<_>>();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            if path.is_dir() {
                visit(root, &path, files);
            } else {
                files.insert(
                    path.strip_prefix(root).unwrap().to_path_buf(),
                    fs::read(path).unwrap(),
                );
            }
        }
    }

    let mut files = BTreeMap::new();
    visit(root, root, &mut files);
    files
}
