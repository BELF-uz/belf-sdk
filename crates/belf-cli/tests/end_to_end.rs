use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use assert_cmd::Command;
use belf_sdk::manifest::{ClientRequirementsManifest, PersonalDataManifest};
use belf_sdk::{ExecutionProfileKind, ModuleManifest};
use zip::ZipArchive;

static TEMP_SEQUENCE: AtomicUsize = AtomicUsize::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new(label: &str) -> Self {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "belf-cli-e2e-{label}-{}-{sequence}",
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

#[test]
fn typescript_and_csharp_modules_complete_the_same_cli_workflow() {
    let temp = TestDirectory::new("workflow");
    let modules = temp.0.join("modules");
    fs::create_dir_all(&modules).unwrap();

    run_belf(&modules, &["module", "new", "calendar"]);
    let calendar = modules.join("calendar");
    for (kind, name) in [
        ("route", "list-events"),
        ("event", "event-created"),
        ("handler", "event-archived"),
        ("job", "daily-reminder"),
        ("migration", "create-events"),
        ("rpc", "get-events"),
        ("page", "overview"),
        ("translation", "status-active"),
    ] {
        run_belf(&calendar, &["module", "add", kind, name]);
    }
    write_layer_tests(&calendar, "js");

    run_belf(
        &modules,
        &["module", "new", "employee-monitoring", "--preset", "native"],
    );
    let monitoring = modules.join("employee-monitoring");
    for (kind, name) in [
        ("route", "start-session"),
        ("event", "activity-recorded"),
        ("handler", "policy-updated"),
        ("job", "flush-activity"),
    ] {
        run_belf(&monitoring, &["module", "add", kind, name]);
    }
    configure_monitoring_manifest(&monitoring);
    write_monitoring_hooks(&monitoring);
    write_layer_tests(&monitoring, "cs");

    for module in [&calendar, &monitoring] {
        run_belf(module, &["module", "generate"]);
        run_belf(module, &["module", "validate"]);
        run_belf(module, &["module", "check"]);
        run_belf(module, &["module", "test"]);
        assert!(module.join("contracts/generated/contracts.ts").is_file());
        assert!(module.join("contracts/generated/Contracts.cs").is_file());
        assert!(module.join("contracts/generated/contracts.rs").is_file());
        assert!(module.join("contracts/generated/contracts.go").is_file());
    }

    let registry = temp.0.join("registry.json");
    run_belf(
        &temp.0,
        &[
            "registry",
            "build",
            "--modules-dir",
            modules.to_str().unwrap(),
            "--output",
            registry.to_str().unwrap(),
        ],
    );
    let registry: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&registry).unwrap()).unwrap();
    assert_eq!(registry["modules"][0]["id"], "calendar");
    assert_eq!(registry["modules"][1]["id"], "employee-monitoring");
    assert_eq!(
        registry["modules"][1]["clientRequirements"]["required"],
        true
    );

    for module in [&calendar, &monitoring] {
        let first = temp.0.join(format!("packages-a-{}", module_id(module)));
        let second = temp.0.join(format!("packages-b-{}", module_id(module)));
        run_belf(
            module,
            &[
                "module",
                "package",
                ".",
                "--output",
                first.to_str().unwrap(),
            ],
        );
        run_belf(
            module,
            &[
                "module",
                "package",
                ".",
                "--output",
                second.to_str().unwrap(),
            ],
        );
        let archive = format!("{}-0.1.0.belf.zip", module_id(module));
        assert_eq!(
            fs::read(first.join(&archive)).unwrap(),
            fs::read(second.join(&archive)).unwrap()
        );
        smoke_test_packaged_runtime(
            &first.join(&archive),
            &temp.0.join(format!("extracted-{}", module_id(module))),
        );
    }

    run_belf(&temp.0, &["doctor"]);
}

fn smoke_test_packaged_runtime(archive_path: &Path, destination: &Path) {
    let file = fs::File::open(archive_path).unwrap();
    let mut archive = ZipArchive::new(file).unwrap();
    fs::create_dir_all(destination).unwrap();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        let relative = entry.enclosed_name().expect("packaged path is enclosed");
        let output = destination.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&output).unwrap();
            continue;
        }
        fs::create_dir_all(output.parent().unwrap()).unwrap();
        let mut file = fs::File::create(&output).unwrap();
        io::copy(&mut entry, &mut file).unwrap();
    }

    let manifest = ModuleManifest::load(&destination.join("belf.module.yaml")).unwrap();
    let profiles = manifest.normalized_execution_profiles().unwrap();
    let [profile] = profiles.as_slice() else {
        panic!("scaffolded modules declare one profile");
    };
    let entrypoint = profile.entrypoint.as_deref().unwrap();
    let mut command = match (profile.kind, profile.language.as_str()) {
        // Load the packaged bundle the way a worker host does: as an ES
        // module whose default export answers POST requests.
        (ExecutionProfileKind::Worker, "typescript") => {
            let mut command = Command::new("node");
            command.args([
                "--input-type=module",
                "-e",
                WORKER_SMOKE_TEST,
                entrypoint,
                manifest.id.as_str(),
            ]);
            command
        }
        (ExecutionProfileKind::NativeSidecar, "csharp") => {
            let mut command = Command::new("dotnet");
            command.args([entrypoint, "--self-test"]);
            command
        }
        (kind, language) => {
            panic!("unsupported packaged runtime in end-to-end test: {kind:?} {language}")
        }
    };
    command
        .current_dir(destination)
        .assert()
        .success()
        .stdout(predicates::str::contains(manifest.id.as_str()))
        .stdout(predicates::str::contains("status"));
}

const WORKER_SMOKE_TEST: &str = r#"
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
const [entrypoint, moduleId] = process.argv.slice(1);
const worker = (await import(pathToFileURL(resolve(entrypoint)).href)).default;
const response = await worker.fetch(new Request("https://module.invalid/", {
  method: "POST",
  body: JSON.stringify({ protocolVersion: 1, messageId: "smoke", moduleId, kind: "health",
    name: `${moduleId}.health`, timestamp: "2026-12-26T00:00:00Z", payload: {} }),
}));
if (response.status !== 200) throw new Error(`worker answered ${response.status}`);
process.stdout.write(await response.text());
"#;

#[test]
fn retained_reference_modules_pass_strict_check_and_registry_generation() {
    let temp = TestDirectory::new("retained");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let modules = root.join("examples/modules");

    for id in ["calendar", "employee-monitoring"] {
        run_belf(&modules.join(id), &["module", "check"]);
    }
    run_belf(
        &root,
        &[
            "registry",
            "build",
            "--modules-dir",
            modules.to_str().unwrap(),
            "--output",
            temp.0.join("registry.json").to_str().unwrap(),
        ],
    );
}

fn configure_monitoring_manifest(root: &Path) {
    let path = root.join("belf.module.yaml");
    let mut manifest = ModuleManifest::load(&path).unwrap();
    manifest.client_requirements = Some(ClientRequirementsManifest {
        required: true,
        version: ">=1.4.0, <2.0.0".to_owned(),
        capabilities: vec![
            "employee-monitoring.system-events".to_owned(),
            "employee-monitoring.screen-capture".to_owned(),
        ],
    });
    manifest.personal_data.push(PersonalDataManifest {
        category: "employee-activity".to_owned(),
        fields: vec!["employeeId".to_owned(), "activityId".to_owned()],
        exportable: true,
        erasable: true,
    });
    manifest.hooks.export_personal_data =
        Some("services/employee-monitoring-export-personal-data.cs".to_owned());
    manifest.hooks.delete_personal_data =
        Some("services/employee-monitoring-delete-personal-data.cs".to_owned());
    manifest.tests.commands = vec![
        "dotnet build --nologo".to_owned(),
        "dotnet run --no-build -- --self-test".to_owned(),
    ];
    fs::write(path, serde_yaml::to_string(&manifest).unwrap()).unwrap();
}

fn write_monitoring_hooks(root: &Path) {
    fs::write(
        root.join("services/employee-monitoring-export-personal-data.cs"),
        "namespace Belf.Modules.EmployeeMonitoring.Services;\npublic sealed class ExportPersonalDataService { }\n",
    )
    .unwrap();
    fs::write(
        root.join("services/employee-monitoring-delete-personal-data.cs"),
        "namespace Belf.Modules.EmployeeMonitoring.Services;\npublic sealed class DeletePersonalDataService { }\n",
    )
    .unwrap();
}

fn write_layer_tests(root: &Path, extension: &str) {
    for (directory, name) in [
        ("contracts", "ContractBoundary"),
        ("permissions", "PermissionBoundary"),
        ("events", "EventBoundary"),
        ("integration", "IntegrationBoundary"),
    ] {
        let contents = if extension == "cs" {
            format!(
                "namespace Belf.Modules.EmployeeMonitoring.Tests;\npublic static class {name} {{ public const bool Covered = true; }}\n"
            )
        } else {
            format!(
                "import assert from 'node:assert/strict';\nimport test from 'node:test';\n\ntest('{name}', () => assert.equal(true, true));\n"
            )
        };
        fs::write(
            root.join(format!("tests/{directory}/reference.test.{extension}")),
            contents,
        )
        .unwrap();
    }
}

fn module_id(root: &Path) -> String {
    ModuleManifest::load(&root.join("belf.module.yaml"))
        .unwrap()
        .id
        .to_string()
}

fn run_belf(current_dir: &Path, arguments: &[&str]) {
    Command::cargo_bin("belf")
        .unwrap()
        .current_dir(current_dir)
        .args(arguments)
        .assert()
        .success();
}

#[test]
fn readme_quick_start_produces_a_reproducible_package() {
    let temp = TestDirectory::new("readme");
    let commands = include_str!("../../../README.md")
        .split("```sh\n")
        .find(|block| block.starts_with("belf module new calendar "))
        .expect("README quick start")
        .split_once("```")
        .unwrap()
        .0;
    let mut cwd = temp.0.clone();
    for line in commands.lines() {
        if line == "cd calendar" {
            cwd.push("calendar");
        } else {
            let args = line.strip_prefix("belf ").expect("expected a belf command");
            run_belf(&cwd, &args.split_whitespace().collect::<Vec<_>>());
        }
    }
    let package = cwd.join("dist/calendar-0.1.0.belf.zip");
    let first = fs::read(&package).unwrap();
    run_belf(&cwd, &["module", "package"]);
    assert!(first == fs::read(package).unwrap(), "package changed");
}
