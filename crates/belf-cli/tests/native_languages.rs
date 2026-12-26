//! Native modules in every scaffolded language complete the whole CLI
//! workflow, and their installed package runs under `belf-module-host`, the
//! same path the BELF Client uses. A language whose toolchain is not
//! installed is skipped with a notice.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use assert_cmd::Command;
use belf_module_host::{
    HostLimits, InstalledModule, ModuleProcess, RuntimeCompatibility, RuntimeDescriptor,
    RuntimeModule, SessionScope, ShutdownOutcome,
};
use belf_module_protocol::{MessageKind, ProtocolEnvelope};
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

/// The packaged runtime entrypoint. The host picks the launcher (none for an
/// executable, `python3` or `java -jar` otherwise) from its extension.
struct Runtime {
    entrypoint: &'static str,
}

const EXECUTABLE: Runtime = Runtime {
    entrypoint: "bin/billing-sync",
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
    let modules = temp.0.join("installed");
    let version_root = modules.join("billing-sync/versions/0.1.0");
    extract(
        &packages.join("billing-sync-0.1.0.belf.zip"),
        &version_root,
        runtime.entrypoint,
    );
    fs::write(
        modules.join("billing-sync/current.json"),
        br#"{"moduleId":"billing-sync","version":"0.1.0"}"#,
    )
    .unwrap();
    exercise_installed(&modules, language, runtime.entrypoint);
}

/// Starts the installed package through the native host, sends one command
/// the contract does not declare, and checks the correlated error.
fn exercise_installed(modules: &Path, language: &str, entrypoint: &str) {
    let descriptor = RuntimeModule {
        id: "billing-sync".to_owned(),
        version: "0.1.0".to_owned(),
        directory: "billing-sync".to_owned(),
        manifest: PathBuf::from("belf.module.yaml"),
        contract: PathBuf::from("contracts/module.contract.json"),
        compatibility: RuntimeCompatibility {
            core: ">=1.0.0".to_owned(),
            protocol: 1,
        },
        runtime: RuntimeDescriptor {
            kind: "native".to_owned(),
            language: language.to_owned(),
            entrypoint: PathBuf::from(entrypoint),
        },
        client_requirements: None,
    };
    let installed = InstalledModule::resolve(modules, &descriptor).unwrap();
    let limits = HostLimits {
        startup_timeout: Duration::from_secs(30),
        command_timeout: Duration::from_secs(10),
        ..HostLimits::default()
    };
    let scope = SessionScope::new("org_billing", Some("device_billing".to_owned()));
    let mut process = ModuleProcess::spawn(installed, scope, limits)
        .unwrap_or_else(|error| panic!("{language} module did not become ready: {error}"));

    let response = process
        .invoke(ProtocolEnvelope {
            protocol_version: 1,
            message_id: "host-1".to_owned(),
            module_id: "billing-sync".to_owned(),
            organization_id: Some("org_billing".to_owned()),
            device_id: Some("device_billing".to_owned()),
            kind: MessageKind::Command,
            name: "billing-sync.missing".to_owned(),
            timestamp: "2026-12-22T09:30:00+05:00".to_owned(),
            idempotency_key: Some("idem_host_1".to_owned()),
            payload: serde_json::json!({}),
        })
        .unwrap_or_else(|error| panic!("{language} module did not answer: {error}"));

    assert_eq!(response.kind, MessageKind::Error);
    assert_eq!(response.message_id, "host-1");
    assert_eq!(response.name, "billing-sync.unknown-command");
    assert_eq!(response.organization_id.as_deref(), Some("org_billing"));
    assert_eq!(response.device_id.as_deref(), Some("device_billing"));
    assert_eq!(process.shutdown().unwrap(), ShutdownOutcome::Graceful);
}

/// Extracts a package and checks that only the declared runtime entrypoint is
/// stored with execute permission.
fn extract(archive_path: &Path, destination: &Path, entrypoint: &str) {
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
        let expected_mode = if relative == Path::new(entrypoint) {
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
