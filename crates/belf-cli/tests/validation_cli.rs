use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use assert_cmd::Command;
use predicates::prelude::*;

static TEMP_SEQUENCE: AtomicUsize = AtomicUsize::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "belf-cli-validation-{}-{sequence}",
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
fn validate_uses_human_output_and_check_supports_machine_readable_json() {
    let temp = TestDirectory::new();
    Command::cargo_bin("belf")
        .unwrap()
        .current_dir(temp.path())
        .args(["module", "new", "calendar"])
        .assert()
        .success();
    let module = temp.path().join("calendar");

    Command::cargo_bin("belf")
        .unwrap()
        .current_dir(&module)
        .args(["module", "validate"])
        .assert()
        .success()
        .stdout(predicate::str::contains("valid"));

    Command::cargo_bin("belf")
        .unwrap()
        .current_dir(&module)
        .args(["module", "check", "--format", "json"])
        .assert()
        .failure()
        .stdout(predicate::str::contains("\"diagnostics\""))
        .stdout(predicate::str::contains("BELF-GENERATED-MISSING"));
}
