//! Native modules in every scaffolded language complete the whole CLI
//! workflow, and their packaged runtime answers Module Protocol v1 requests.
//! A language whose toolchain is not installed is skipped with a notice.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use assert_cmd::Command;
use zip::ZipArchive;

static TEMP_SEQUENCE: AtomicUsize = AtomicUsize::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new(label: &str) -> Self {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "belf-cli-native-{label}-{}-{sequence}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// How a language's packaged runtime is started.
struct Runtime {
    entrypoint: &'static str,
    /// The interpreter that runs the entrypoint, or `None` for an executable.
    launcher: Option<(&'static str, &'static [&'static str])>,
}

const EXECUTABLE: Runtime = Runtime {
    entrypoint: "bin/billing-sync",
    launcher: None,
};

#[test]
fn rust_native_module_completes_the_cli_workflow() {
    native_workflow("rust", write_rust_layer_tests, EXECUTABLE);
}

#[test]
fn go_native_module_completes_the_cli_workflow() {
    if missing("go", &["version"]) {
        return;
    }
    native_workflow("go", write_go_layer_tests, EXECUTABLE);
}

#[test]
fn python_native_module_completes_the_cli_workflow() {
    if missing("python3", &["--version"]) {
        return;
    }
    native_workflow(
        "python",
        write_python_layer_tests,
        Runtime {
            entrypoint: "runtime/main.py",
            launcher: Some(("python3", &[])),
        },
    );
}

#[test]
fn java_native_module_completes_the_cli_workflow() {
    if missing("java", &["--version"]) || missing("mvn", &["--version"]) {
        return;
    }
    native_workflow(
        "java",
        write_java_layer_tests,
        Runtime {
            entrypoint: "bin/billing-sync.jar",
            launcher: Some(("java", &["-jar"])),
        },
    );
}

#[test]
fn kotlin_native_module_completes_the_cli_workflow() {
    if missing("java", &["--version"]) || missing("mvn", &["--version"]) {
        return;
    }
    native_workflow(
        "kotlin",
        write_kotlin_layer_tests,
        Runtime {
            entrypoint: "bin/billing-sync.jar",
            launcher: Some(("java", &["-jar"])),
        },
    );
}

fn missing(tool: &str, arguments: &[&str]) -> bool {
    let missing = ProcessCommand::new(tool).args(arguments).output().is_err();
    if missing {
        eprintln!("skipped: `{tool}` is not installed");
    }
    missing
}

fn native_workflow(language: &str, write_layer_tests: fn(&Path), runtime: Runtime) {
    let temp = TestDirectory::new(language);
    run_belf(
        &temp.0,
        &[
            "module",
            "new",
            "billing-sync",
            "--preset",
            "native",
            "--language",
            language,
        ],
    );
    let module = temp.0.join("billing-sync");
    for (kind, name) in [
        ("route", "list-invoices"),
        ("event", "invoice-paid"),
        ("handler", "payment-received"),
        ("job", "nightly-export"),
        ("migration", "create-invoices"),
        ("rpc", "get-invoices"),
    ] {
        run_belf(&module, &["module", "add", kind, name]);
    }
    write_layer_tests(&module);

    run_belf(&module, &["module", "generate"]);
    run_belf(&module, &["module", "check"]);
    run_belf(&module, &["module", "test"]);

    let packages = temp.0.join("packages");
    run_belf(
        &module,
        &[
            "module",
            "package",
            ".",
            "--output",
            packages.to_str().unwrap(),
        ],
    );
    let extracted = temp.0.join("extracted");
    let executable = runtime.launcher.is_none().then_some(runtime.entrypoint);
    extract(
        &packages.join("billing-sync-0.1.0.belf.zip"),
        &extracted,
        executable,
    );

    let mut command = match runtime.launcher {
        Some((launcher, arguments)) => {
            let mut command = ProcessCommand::new(launcher);
            command.args(arguments).arg(runtime.entrypoint);
            command
        }
        None => ProcessCommand::new(extracted.join(runtime.entrypoint)),
    };
    let mut runtime = command
        .current_dir(&extracted)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    runtime
        .stdin
        .take()
        .unwrap()
        .write_all(
            br#"{"protocolVersion":1,"messageId":"host-1","moduleId":"billing-sync","organizationId":null,"kind":"health","name":"billing-sync.health","timestamp":"2026-12-22T09:30:00+05:00","idempotencyKey":null,"payload":{}}
"#,
        )
        .unwrap();
    let output = runtime.wait_with_output().unwrap();
    assert!(output.status.success());
    let response: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(response["messageId"], "host-1:result");
    assert_eq!(response["moduleId"], "billing-sync");
    assert_eq!(response["payload"]["status"], "ok");
}

/// Extracts a package and checks that only a native executable entrypoint is
/// stored with execute permission.
fn extract(archive_path: &Path, destination: &Path, executable: Option<&str>) {
    let mut archive = ZipArchive::new(fs::File::open(archive_path).unwrap()).unwrap();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        let relative = entry.enclosed_name().expect("packaged path is enclosed");
        assert!(
            !relative.starts_with("target"),
            "build cache was packaged: {}",
            relative.display()
        );
        assert!(
            !relative
                .components()
                .any(|part| part.as_os_str() == "__pycache__"),
            "bytecode cache was packaged: {}",
            relative.display()
        );
        let expected_mode = if executable.is_some_and(|path| relative == Path::new(path)) {
            0o755
        } else {
            0o644
        };
        assert_eq!(
            entry.unix_mode().map(|mode| mode & 0o777),
            Some(expected_mode),
            "{}",
            relative.display()
        );
        let output = destination.join(&relative);
        fs::create_dir_all(output.parent().unwrap()).unwrap();
        let mut file = fs::File::create(&output).unwrap();
        io::copy(&mut entry, &mut file).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&output, fs::Permissions::from_mode(expected_mode)).unwrap();
        }
    }
}

fn write_rust_layer_tests(root: &Path) {
    for layer in ["contracts", "permissions", "events"] {
        let directory = root.join("tests").join(layer);
        fs::write(directory.join("main.rs"), "mod boundary_test;\n").unwrap();
        fs::write(
            directory.join("boundary_test.rs"),
            "#[test]\nfn boundary_is_covered() {\n    assert_eq!(belf_module::service::MODULE_ID, \"billing-sync\");\n}\n",
        )
        .unwrap();
    }
}

fn write_go_layer_tests(root: &Path) {
    for layer in ["contracts", "permissions", "events"] {
        fs::write(
            root.join("tests").join(layer).join("boundary_test.go"),
            format!(
                "package {layer}\n\nimport (\n\t\"testing\"\n\n\t\"github.com/BELF-uz/belf-modules/billing-sync/services\"\n)\n\nfunc TestBoundaryIsCovered(t *testing.T) {{\n\tif services.ModuleID != \"billing-sync\" {{\n\t\tt.Fatal(services.ModuleID)\n\t}}\n}}\n"
            ),
        )
        .unwrap();
    }
}

fn write_python_layer_tests(root: &Path) {
    for layer in ["contracts", "permissions", "events"] {
        fs::write(
            root.join("tests").join(layer).join("boundary_test.py"),
            "import unittest\n\nfrom services.billing_sync_service import MODULE_ID\n\n\nclass BoundaryTest(unittest.TestCase):\n    def test_boundary_is_covered(self) -> None:\n        self.assertEqual(MODULE_ID, \"billing-sync\")\n",
        )
        .unwrap();
    }
}

fn write_java_layer_tests(root: &Path) {
    for (layer, class) in [
        ("contracts", "ContractsBoundaryTest"),
        ("permissions", "PermissionsBoundaryTest"),
        ("events", "EventsBoundaryTest"),
    ] {
        fs::write(
            root.join("tests").join(layer).join(format!("{class}.java")),
            format!(
                "package uz.belf.modules.billingsync.tests.{layer};\n\nimport static org.junit.jupiter.api.Assertions.assertEquals;\n\nimport org.junit.jupiter.api.Test;\nimport uz.belf.modules.billingsync.services.BillingSyncService;\n\nclass {class} {{\n    @Test\n    void boundaryIsCovered() {{\n        assertEquals(\"billing-sync\", BillingSyncService.MODULE_ID);\n    }}\n}}\n"
            ),
        )
        .unwrap();
    }
}

fn write_kotlin_layer_tests(root: &Path) {
    for (layer, class) in [
        ("contracts", "ContractsBoundaryTest"),
        ("permissions", "PermissionsBoundaryTest"),
        ("events", "EventsBoundaryTest"),
    ] {
        fs::write(
            root.join("tests").join(layer).join(format!("{class}.kt")),
            format!(
                "package uz.belf.modules.billingsync.tests.{layer}\n\nimport kotlin.test.Test\nimport kotlin.test.assertEquals\nimport uz.belf.modules.billingsync.services.BillingSyncService\n\nclass {class} {{\n    @Test\n    fun boundaryIsCovered() {{\n        assertEquals(\"billing-sync\", BillingSyncService.MODULE_ID)\n    }}\n}}\n"
            ),
        )
        .unwrap();
    }
}

fn run_belf(current_dir: &Path, arguments: &[&str]) {
    Command::cargo_bin("belf")
        .unwrap()
        .current_dir(current_dir)
        .args(arguments)
        .assert()
        .success();
}
