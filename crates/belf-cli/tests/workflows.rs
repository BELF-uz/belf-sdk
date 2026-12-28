use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use assert_cmd::Command;
use belf_sdk::{
    ModuleManifest, Preset, ResourceKind, ScaffoldOptions, add_resource, generate_bindings,
    scaffold_module,
};
use predicates::prelude::*;

static TEMP_SEQUENCE: AtomicUsize = AtomicUsize::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new(label: &str) -> Self {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "belf-cli-workflows-{label}-{}-{sequence}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn module(&self, command: &str) -> PathBuf {
        let root = scaffold_module(ScaffoldOptions {
            module_id: "calendar".to_owned(),
            preset: Preset::Fullstack,
            language: None,
            destination: self.0.join("calendar"),
            in_place: true,
        })
        .unwrap()
        .root;
        add_resource(&root, ResourceKind::Route, "list-events").unwrap();
        for directory in ["contracts", "permissions", "integration"] {
            fs::write(
                root.join(format!("tests/{directory}/calendar.test.ts")),
                "export const tested = true;\n",
            )
            .unwrap();
        }
        let manifest_path = root.join("belf.module.yaml");
        let mut manifest = ModuleManifest::load(&manifest_path).unwrap();
        manifest.tests.commands = vec![command.to_owned()];
        fs::write(manifest_path, serde_yaml::to_string(&manifest).unwrap()).unwrap();
        generate_bindings(&root).unwrap();
        root
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn doctor_and_successful_test_workflow_are_executable() {
    Command::cargo_bin("belf")
        .unwrap()
        .arg("doctor")
        .assert()
        .success()
        .stdout(predicate::str::contains("cargo"));

    let temp = TestDirectory::new("test-success");
    let root = temp.module("rustc --version");
    Command::cargo_bin("belf")
        .unwrap()
        .current_dir(&root)
        .args(["module", "test"])
        .assert()
        .success()
        .stdout(predicate::str::contains("rustc"));
}

#[test]
fn failed_test_command_exit_code_is_propagated_by_the_cli() {
    let temp = TestDirectory::new("test-failure");
    let root = temp.module("sh -c 'exit 7'");

    Command::cargo_bin("belf")
        .unwrap()
        .current_dir(&root)
        .args(["module", "test"])
        .assert()
        .code(7);
}

#[test]
fn package_cli_validates_then_writes_the_named_archive() {
    let temp = TestDirectory::new("package");
    let root = temp.module("rustc --version");

    Command::cargo_bin("belf")
        .unwrap()
        .current_dir(&root)
        .args(["module", "package", ".", "--output", "artifacts"])
        .assert()
        .success()
        .stdout(predicate::str::contains("calendar-0.1.0.belf.zip"));

    assert!(root.join("artifacts/calendar-0.1.0.belf.zip").is_file());
}

#[test]
fn test_cli_reports_strict_validation_errors_before_execution() {
    let temp = TestDirectory::new("invalid");
    let root = scaffold_module(ScaffoldOptions {
        module_id: "calendar".to_owned(),
        preset: Preset::Fullstack,
        language: None,
        destination: temp.0.join("invalid"),
        in_place: true,
    })
    .unwrap()
    .root;

    Command::cargo_bin("belf")
        .unwrap()
        .current_dir(&root)
        .args(["module", "test"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("BELF-GENERATED-MISSING"));
}

#[test]
fn promotion_requires_a_trusted_keyset() {
    Command::cargo_bin("belf")
        .unwrap()
        .args([
            "package",
            "verify",
            "--artifact",
            "module.zip",
            "--metadata",
            "envelopes.json",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("--keys"));
}
