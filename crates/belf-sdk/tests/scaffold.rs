use std::collections::BTreeMap;
use std::fs;
#[cfg(unix)]
use std::io::Write;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use belf_sdk::{
    ExecutionProfileKind, ModuleContract, ModuleManifest, Preset, ScaffoldOptions, scaffold_module,
};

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
    assert_eq!(profile(&manifest).kind, ExecutionProfileKind::Worker);
    assert!(manifest.runtime.is_none());
    assert_eq!(profile(&manifest).language, "typescript");
    assert!(manifest.frontend.is_some());
    assert_eq!(contract.module_id.as_str(), "calendar");
}

#[test]
fn native_csharp_manifest_omits_optional_database_and_frontend_contributions() {
    let temp = TestDirectory::new("native");
    let result = scaffold_module(options(temp.path(), "proctoring", Preset::Native)).unwrap();
    let manifest = ModuleManifest::load(&result.root.join("belf.module.yaml")).unwrap();

    assert!(manifest.validate().is_valid());
    assert_eq!(profile(&manifest).kind, ExecutionProfileKind::NativeSidecar);
    assert!(manifest.runtime.is_none());
    assert_eq!(profile(&manifest).language, "csharp");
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
#[cfg(unix)]
fn in_place_generation_preserves_the_destination_directory_inode() {
    use std::os::unix::fs::MetadataExt;

    let temp = TestDirectory::new("in-place-inode");
    let inode_before = fs::metadata(temp.path()).unwrap().ino();
    let mut options = options(temp.path(), "calendar", Preset::Fullstack);
    options.in_place = true;

    scaffold_module(options).unwrap();

    assert_eq!(fs::metadata(temp.path()).unwrap().ino(), inode_before);
    assert!(temp.path().join("belf.module.yaml").is_file());
}

#[test]
#[cfg(unix)]
fn in_place_generation_keeps_an_existing_shell_working_directory_usable() {
    let temp = TestDirectory::new("in-place-shell-cwd");
    let mut shell = Command::new("sh")
        .current_dir(temp.path())
        .arg("-c")
        .arg("read ready; test -f belf.module.yaml")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut options = options(temp.path(), "calendar", Preset::Fullstack);
    options.in_place = true;

    scaffold_module(options).unwrap();
    writeln!(shell.stdin.take().unwrap(), "continue").unwrap();

    assert!(shell.wait().unwrap().success());
}

#[test]
fn production_presets_have_runnable_entrypoints_and_real_self_tests() {
    for (preset, id) in [
        (Preset::Fullstack, "fullstack-sample"),
        (Preset::Backend, "backend-sample"),
        (Preset::Frontend, "frontend-sample"),
    ] {
        let temp = TestDirectory::new(id);
        let result = scaffold_module(options(temp.path(), id, preset)).unwrap();
        let manifest = ModuleManifest::load(&result.root.join("belf.module.yaml")).unwrap();
        assert!(
            result
                .root
                .join(profile(&manifest).entrypoint.as_deref().unwrap())
                .is_file()
        );
        assert!(
            manifest
                .tests
                .commands
                .iter()
                .any(|command| command == "npm test")
        );
        let package = fs::read_to_string(result.root.join("package.json")).unwrap();
        assert!(package.contains("\"test\": \"node --test\""));
        let worker = fs::read_to_string(result.root.join("runtime/index.js")).unwrap();
        assert!(worker.contains("export default {"));
        assert!(worker.contains("async fetch(request)"));
        assert!(
            !worker.contains("from \"node:"),
            "a worker cannot import Node modules"
        );
        assert!(
            result
                .root
                .join("tests/integration/runtime.test.js")
                .is_file()
        );
    }

    let temp = TestDirectory::new("native-runnable");
    let result = scaffold_module(options(temp.path(), "native-sample", Preset::Native)).unwrap();
    let manifest = ModuleManifest::load(&result.root.join("belf.module.yaml")).unwrap();
    let project = fs::read_to_string(result.root.join("Belf.NativeSample.Module.csproj")).unwrap();
    assert!(project.contains("<OutputType>Exe</OutputType>"));
    assert!(result.root.join("Program.cs").is_file());
    assert!(
        manifest
            .tests
            .commands
            .iter()
            .any(|command| command.contains("--self-test"))
    );
    assert!(
        result
            .root
            .join("tests/integration/ModuleRuntime.test.cs")
            .is_file()
    );
}

#[test]
fn every_preset_round_trips_through_the_published_manifest_schema() {
    for (preset, id) in [
        (Preset::Fullstack, "schema-fullstack"),
        (Preset::Backend, "schema-backend"),
        (Preset::Frontend, "schema-frontend"),
        (Preset::Native, "schema-native"),
        (Preset::Wasm, "schema-wasm"),
        (Preset::Integration, "schema-integration"),
    ] {
        let temp = TestDirectory::new(id);
        let result = scaffold_module(options(temp.path(), id, preset)).unwrap();

        ModuleManifest::load(&result.root.join("belf.module.yaml")).unwrap();
    }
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

fn native_options(root: &Path, id: &str, language: &str) -> ScaffoldOptions {
    ScaffoldOptions {
        language: Some(language.to_owned()),
        ..options(root, id, Preset::Native)
    }
}

#[test]
fn native_rust_scaffold_is_a_self_contained_cargo_package() {
    let temp = TestDirectory::new("native-rust");
    let result = scaffold_module(native_options(temp.path(), "billing-sync", "rust")).unwrap();
    let manifest = ModuleManifest::load(&result.root.join("belf.module.yaml")).unwrap();

    assert!(manifest.validate().is_valid());
    assert_eq!(profile(&manifest).kind, ExecutionProfileKind::NativeSidecar);
    assert!(manifest.runtime.is_none());
    assert_eq!(profile(&manifest).language, "rust");
    assert_eq!(
        profile(&manifest).entrypoint.as_deref().unwrap(),
        "bin/billing-sync"
    );
    assert!(manifest.frontend.is_none());
    assert!(
        manifest
            .tests
            .commands
            .iter()
            .any(|command| command.starts_with("cargo install --path . --root ."))
    );
    for relative in [
        "Cargo.toml",
        "runtime/lib.rs",
        "runtime/main.rs",
        "runtime/protocol.rs",
        "services/billing-sync-service.rs",
        "tests/integration/main.rs",
        "tests/integration/runtime_test.rs",
    ] {
        assert!(result.root.join(relative).is_file(), "missing {relative}");
    }
    let cargo = fs::read_to_string(result.root.join("Cargo.toml")).unwrap();
    assert!(cargo.contains("name = \"belf-billing-sync-module\""));
    assert!(cargo.contains("name = \"billing-sync\""));
    assert!(cargo.contains("[workspace]"));
    let lib = fs::read_to_string(result.root.join("runtime/lib.rs")).unwrap();
    assert!(lib.contains("#[path = \"../services/billing-sync-service.rs\"]\npub mod service;"));
}

#[test]
fn native_go_scaffold_declares_the_module_path_used_by_import_checks() {
    let temp = TestDirectory::new("native-go");
    let result = scaffold_module(native_options(temp.path(), "billing-sync", "go")).unwrap();
    let manifest = ModuleManifest::load(&result.root.join("belf.module.yaml")).unwrap();

    assert!(manifest.validate().is_valid());
    assert_eq!(profile(&manifest).kind, ExecutionProfileKind::NativeSidecar);
    assert!(manifest.runtime.is_none());
    assert_eq!(profile(&manifest).language, "go");
    assert_eq!(
        profile(&manifest).entrypoint.as_deref().unwrap(),
        "bin/billing-sync"
    );
    assert_eq!(
        manifest.tests.commands,
        [
            "go vet ./...",
            "go test ./...",
            "go build -o bin/billing-sync ./runtime",
            "go run ./runtime --self-test",
        ]
    );
    for relative in [
        "runtime/main.go",
        "runtime/protocol/protocol.go",
        "services/billing-sync-service.go",
        "tests/integration/runtime_test.go",
    ] {
        assert!(result.root.join(relative).is_file(), "missing {relative}");
    }
    assert_eq!(
        fs::read_to_string(result.root.join("go.mod")).unwrap(),
        "module github.com/BELF-uz/belf-modules/billing-sync\n\ngo 1.22\n"
    );
}

#[test]
fn unsupported_language_lists_the_languages_of_the_preset_runtime() {
    let temp = TestDirectory::new("unsupported-language");
    let error = scaffold_module(native_options(temp.path(), "billing-sync", "swift")).unwrap_err();

    assert_eq!(
        error.to_string(),
        "language `swift` is not available for preset `native`; supported: `csharp, go, java, kotlin, python, rust`"
    );
    assert!(fs::read_dir(temp.path()).unwrap().next().is_none());
}

#[test]
fn native_python_scaffold_uses_importable_snake_case_files() {
    let temp = TestDirectory::new("native-python");
    let result = scaffold_module(native_options(temp.path(), "billing-sync", "python")).unwrap();
    let manifest = ModuleManifest::load(&result.root.join("belf.module.yaml")).unwrap();

    assert!(manifest.validate().is_valid());
    assert_eq!(profile(&manifest).kind, ExecutionProfileKind::NativeSidecar);
    assert!(manifest.runtime.is_none());
    assert_eq!(profile(&manifest).language, "python");
    assert_eq!(
        profile(&manifest).entrypoint.as_deref().unwrap(),
        "runtime/main.py"
    );
    for relative in [
        "pyproject.toml",
        "runtime/main.py",
        "runtime/protocol.py",
        "services/billing_sync_service.py",
        "tests/__init__.py",
        "tests/contracts/__init__.py",
        "tests/permissions/__init__.py",
        "tests/events/__init__.py",
        "tests/integration/__init__.py",
        "tests/integration/runtime_test.py",
    ] {
        assert!(result.root.join(relative).is_file(), "missing {relative}");
    }
    assert!(
        fs::read_to_string(result.root.join("runtime/main.py"))
            .unwrap()
            .contains("from services.billing_sync_service import MODULE_ID")
    );
}

#[test]
fn native_java_scaffold_builds_a_runtime_jar_from_the_module_layout() {
    let temp = TestDirectory::new("native-java");
    let result = scaffold_module(native_options(temp.path(), "billing-sync", "java")).unwrap();
    let manifest = ModuleManifest::load(&result.root.join("belf.module.yaml")).unwrap();

    assert!(manifest.validate().is_valid());
    assert_eq!(profile(&manifest).language, "java");
    assert_eq!(
        profile(&manifest).entrypoint.as_deref().unwrap(),
        "bin/billing-sync.jar"
    );
    assert_eq!(
        manifest.tests.commands,
        [
            "mvn --batch-mode --quiet verify",
            "java -jar bin/billing-sync.jar --self-test",
        ]
    );
    for relative in [
        "pom.xml",
        "runtime/Main.java",
        "runtime/Protocol.java",
        "services/BillingSyncService.java",
        "tests/integration/RuntimeTest.java",
    ] {
        assert!(result.root.join(relative).is_file(), "missing {relative}");
    }
    let pom = fs::read_to_string(result.root.join("pom.xml")).unwrap();
    assert!(pom.contains("<artifactId>billing-sync</artifactId>"));
    assert!(pom.contains("<mainClass>uz.belf.modules.billingsync.runtime.Main</mainClass>"));
    assert!(
        fs::read_to_string(result.root.join("services/BillingSyncService.java"))
            .unwrap()
            .starts_with("package uz.belf.modules.billingsync.services;\n")
    );
}

#[test]
fn native_kotlin_scaffold_builds_a_runtime_jar_with_maven() {
    let temp = TestDirectory::new("native-kotlin");
    let result = scaffold_module(native_options(temp.path(), "billing-sync", "kotlin")).unwrap();
    let manifest = ModuleManifest::load(&result.root.join("belf.module.yaml")).unwrap();

    assert!(manifest.validate().is_valid());
    assert_eq!(profile(&manifest).language, "kotlin");
    assert_eq!(
        profile(&manifest).entrypoint.as_deref().unwrap(),
        "bin/billing-sync.jar"
    );
    assert_eq!(
        manifest.tests.commands,
        [
            "mvn --batch-mode --quiet verify",
            "java -jar bin/billing-sync.jar --self-test",
        ]
    );
    for relative in [
        "pom.xml",
        "runtime/Main.kt",
        "runtime/Protocol.kt",
        "services/BillingSyncService.kt",
        "tests/integration/RuntimeTest.kt",
    ] {
        assert!(result.root.join(relative).is_file(), "missing {relative}");
    }
    let pom = fs::read_to_string(result.root.join("pom.xml")).unwrap();
    assert!(pom.contains("<artifactId>billing-sync</artifactId>"));
    assert!(pom.contains("<mainClass>uz.belf.modules.billingsync.runtime.MainKt</mainClass>"));
    assert!(!pom.contains("{{"));
    // Kotlin string templates survive placeholder rendering.
    assert!(
        fs::read_to_string(result.root.join("tests/integration/RuntimeTest.kt"))
            .unwrap()
            .contains("\"${BillingSyncService.MODULE_ID}.unknown-command\"")
    );
}

/// The single execution profile of a scaffolded module.
fn profile(manifest: &ModuleManifest) -> &belf_sdk::ExecutionProfile {
    let profiles = manifest.execution_profiles.as_ref().unwrap();
    assert_eq!(profiles.len(), 1);
    &profiles[0]
}
