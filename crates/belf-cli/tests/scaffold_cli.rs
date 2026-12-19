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
            "belf-cli-scaffold-{}-{sequence}",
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
fn module_new_scaffolds_into_the_current_directory() {
    let temp = TestDirectory::new();
    let mut command = Command::cargo_bin("belf").unwrap();

    command
        .current_dir(temp.path())
        .args(["module", "new", "calendar"])
        .assert()
        .success()
        .stdout(predicate::str::contains("calendar"));

    assert!(temp.path().join("calendar/belf.module.yaml").is_file());
}

#[test]
fn module_new_rejects_unsafe_ids_without_side_effects() {
    let temp = TestDirectory::new();
    let mut command = Command::cargo_bin("belf").unwrap();

    command
        .current_dir(temp.path())
        .args(["module", "new", "../core"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("invalid module ID"));

    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
}

#[test]
fn module_add_generates_a_route_inside_an_existing_module() {
    let temp = TestDirectory::new();
    Command::cargo_bin("belf")
        .unwrap()
        .current_dir(temp.path())
        .args(["module", "new", "calendar"])
        .assert()
        .success();
    let module_root = temp.path().join("calendar");

    Command::cargo_bin("belf")
        .unwrap()
        .current_dir(&module_root)
        .args(["module", "add", "route", "list-events"])
        .assert()
        .success()
        .stdout(predicate::str::contains("calendar.list-events"));

    assert!(
        module_root
            .join("adapters/http/calendar-list-events-route.ts")
            .is_file()
    );
}
