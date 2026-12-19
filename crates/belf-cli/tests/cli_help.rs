use assert_cmd::Command;
use predicates::prelude::*;

#[test]
fn top_level_help_lists_public_command_families() {
    let mut command = Command::cargo_bin("belf").expect("belf binary");

    command
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("module"))
        .stdout(predicate::str::contains("registry"))
        .stdout(predicate::str::contains("doctor"));
}

#[test]
fn module_help_lists_the_complete_v1_workflow() {
    let mut command = Command::cargo_bin("belf").expect("belf binary");

    command
        .args(["module", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("new"))
        .stdout(predicate::str::contains("add"))
        .stdout(predicate::str::contains("generate"))
        .stdout(predicate::str::contains("validate"))
        .stdout(predicate::str::contains("check"))
        .stdout(predicate::str::contains("test"))
        .stdout(predicate::str::contains("package"));
}

#[test]
fn registry_help_lists_build() {
    let mut command = Command::cargo_bin("belf").expect("belf binary");

    command
        .args(["registry", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("build"));
}

#[test]
fn unknown_commands_are_rejected() {
    let mut command = Command::cargo_bin("belf").expect("belf binary");

    command
        .arg("unknown-command")
        .assert()
        .failure()
        .stderr(predicate::str::contains("unrecognized subcommand"));
}
