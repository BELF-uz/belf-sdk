use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use assert_cmd::Command;

static TEMP_SEQUENCE: AtomicUsize = AtomicUsize::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "belf-cli-generation-{}-{sequence}",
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

#[test]
fn module_generate_and_registry_build_are_executable_cli_workflows() {
    let temp = TestDirectory::new();
    let modules = temp.path().join("modules");
    fs::create_dir_all(&modules).unwrap();
    Command::cargo_bin("belf")
        .unwrap()
        .current_dir(&modules)
        .args(["module", "new", "calendar"])
        .assert()
        .success();
    let module = modules.join("calendar");

    Command::cargo_bin("belf")
        .unwrap()
        .current_dir(&module)
        .args(["module", "generate"])
        .assert()
        .success();
    assert!(module.join("contracts/generated/contracts.ts").is_file());

    let registry = temp.path().join("registry.json");
    Command::cargo_bin("belf")
        .unwrap()
        .args([
            "registry",
            "build",
            "--modules-dir",
            modules.to_str().unwrap(),
            "--output",
            registry.to_str().unwrap(),
        ])
        .assert()
        .success();
    assert!(registry.is_file());
}
