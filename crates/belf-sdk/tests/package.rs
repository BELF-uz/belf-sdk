use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use belf_sdk::{
    ModuleManifest, PackageError, Preset, ResourceKind, RunnerError, ScaffoldOptions, add_resource,
    doctor, generate_bindings, package_module, run_declared_tests, scaffold_module,
};
use sha2::{Digest, Sha256};
use zip::ZipArchive;

static TEMP_SEQUENCE: AtomicUsize = AtomicUsize::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new(label: &str) -> Self {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "belf-sdk-package-{label}-{}-{sequence}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn strict_module(&self) -> PathBuf {
        let root = scaffold_module(ScaffoldOptions {
            module_id: "calendar".to_owned(),
            preset: Preset::Fullstack,
            language: None,
            destination: self.0.join("module"),
            in_place: true,
        })
        .unwrap()
        .root;
        add_resource(&root, ResourceKind::Route, "list-events").unwrap();
        add_resource(&root, ResourceKind::Event, "event-created").unwrap();
        add_resource(&root, ResourceKind::Handler, "event-archived").unwrap();
        add_resource(&root, ResourceKind::Migration, "create-events").unwrap();
        add_resource(&root, ResourceKind::Rpc, "get-events").unwrap();
        write_layer_tests(&root);
        set_test_commands(&root, &["rustc --version"]);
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
fn declared_test_commands_run_in_the_module_directory() {
    let temp = TestDirectory::new("runner-success");
    let root = temp.strict_module();

    let result = run_declared_tests(&root).unwrap();

    assert_eq!(result.commands.len(), 1);
    assert_eq!(result.commands[0].command, "rustc --version");
    assert!(result.commands[0].stdout.contains("rustc"));
}

#[test]
fn missing_test_tools_are_reported_before_process_execution() {
    let temp = TestDirectory::new("runner-missing");
    let root = temp.strict_module();
    set_test_commands(&root, &["belf-tool-that-does-not-exist --version"]);
    generate_bindings(&root).unwrap();

    let error = run_declared_tests(&root).unwrap_err();

    assert!(matches!(error, RunnerError::MissingTool { .. }));
    assert!(error.to_string().contains("belf-tool-that-does-not-exist"));
}

#[test]
fn tests_stop_at_strict_validation_before_running_commands() {
    let temp = TestDirectory::new("runner-validation");
    let root = scaffold_module(ScaffoldOptions {
        module_id: "calendar".to_owned(),
        preset: Preset::Fullstack,
        language: None,
        destination: temp.0.join("invalid"),
        in_place: true,
    })
    .unwrap()
    .root;

    let error = run_declared_tests(&root).unwrap_err();

    assert!(matches!(error, RunnerError::InvalidModule { .. }));
    assert!(error.to_string().contains("BELF-GENERATED-MISSING"));
}

#[test]
fn failed_test_command_preserves_its_exit_status() {
    let temp = TestDirectory::new("runner-failure");
    let root = temp.strict_module();
    set_test_commands(&root, &["sh -c 'exit 7'"]);
    generate_bindings(&root).unwrap();

    let error = run_declared_tests(&root).unwrap_err();

    assert!(matches!(
        error,
        RunnerError::CommandFailed {
            exit_code: Some(7),
            ..
        }
    ));
}

#[test]
fn doctor_reports_required_and_optional_language_toolchains() {
    let report = doctor();
    let names = report
        .tools
        .iter()
        .map(|tool| tool.name.as_str())
        .collect::<Vec<_>>();

    assert_eq!(
        names,
        [
            "cargo", "rustc", "node", "npm", "dotnet", "go", "python3", "java", "mvn"
        ]
    );
    assert!(
        report
            .tools
            .iter()
            .find(|tool| tool.name == "cargo")
            .is_some_and(|tool| tool.available)
    );
}

#[test]
fn package_contains_sorted_inventory_hashes_and_fixed_timestamps() {
    let temp = TestDirectory::new("inventory");
    let root = temp.strict_module();
    let manifest = ModuleManifest::load(&root.join("belf.module.yaml")).unwrap();
    fs::create_dir_all(root.join("obj")).unwrap();
    fs::write(root.join("obj/restore-cache.json"), "machine-local").unwrap();
    fs::create_dir_all(root.join("src/example/bin/Debug")).unwrap();
    fs::write(
        root.join("src/example/bin/Debug/example.runtimeconfig.json"),
        "machine-local",
    )
    .unwrap();
    fs::create_dir_all(root.join(".superpowers/ledger")).unwrap();
    fs::write(root.join(".superpowers/ledger/progress.md"), "local").unwrap();
    fs::create_dir_all(root.join("artifacts/old-rid")).unwrap();
    fs::write(root.join("artifacts/old-rid/archive.sha256"), "local").unwrap();

    let result = package_module(&root, &temp.0.join("out")).unwrap();
    let file = fs::File::open(&result.archive_path).unwrap();
    let mut archive = ZipArchive::new(file).unwrap();
    let names = (0..archive.len())
        .map(|index| {
            archive
                .by_index(index)
                .unwrap()
                .name()
                .unwrap()
                .into_owned()
        })
        .collect::<Vec<_>>();
    let mut sorted = names.clone();
    sorted.sort();

    assert_eq!(names, sorted);
    for required in [
        "SHA256SUMS",
        "module.json",
        "belf.module.yaml",
        "contracts/module.contract.json",
        "contracts/generated/generation.json",
        "docs/MODULE.md",
        "db/migrations/0001_calendar_create_events.sql",
        "frontend/index.jsx",
    ] {
        assert!(
            names.iter().any(|name| name == required),
            "missing {required}"
        );
    }
    assert!(!names.iter().any(|name| name.starts_with("obj/")));
    assert!(!names.iter().any(|name| name.contains("/bin/Debug/")));
    assert!(!names.iter().any(|name| name.starts_with(".superpowers/")));
    assert!(!names.iter().any(|name| name.starts_with("artifacts/")));
    assert!(!names.iter().any(|name| name.contains('\\')));
    for index in 0..archive.len() {
        let entry = archive.by_index(index).unwrap();
        let entry_name = entry.name().unwrap().into_owned();
        let modified = entry.last_modified().unwrap();
        assert_eq!(modified.year(), 1980);
        assert_eq!(modified.month(), 1);
        assert_eq!(modified.day(), 1);
        assert_eq!(modified.hour(), 0);
        assert_eq!(modified.minute(), 0);
        assert_eq!(modified.second(), 0);
        assert_eq!(
            entry.unix_mode().map(|mode| mode & 0o777),
            Some(
                if entry_name == manifest.runtime.as_ref().unwrap().entrypoint {
                    0o755
                } else {
                    0o644
                }
            ),
            "unexpected archive mode for {}",
            entry_name
        );
    }

    let mut checksum_file = archive.by_name("SHA256SUMS").unwrap();
    let mut checksums = String::new();
    checksum_file.read_to_string(&mut checksums).unwrap();
    drop(checksum_file);
    for line in checksums.lines() {
        let (expected, path) = line.split_once("  ").unwrap();
        let mut entry = archive.by_name(path).unwrap();
        let mut contents = Vec::new();
        entry.read_to_end(&mut contents).unwrap();
        assert_eq!(expected, hex(&Sha256::digest(&contents)));
    }
}

#[test]
fn identical_inputs_produce_byte_for_byte_identical_archives() {
    let temp = TestDirectory::new("deterministic");
    let root = temp.strict_module();

    let first = package_module(&root, &temp.0.join("first")).unwrap();
    let second = package_module(&root, &temp.0.join("second")).unwrap();

    assert_eq!(
        fs::read(first.archive_path).unwrap(),
        fs::read(second.archive_path).unwrap()
    );
    assert_eq!(first.archive_sha256, second.archive_sha256);
    assert_eq!(first.files, second.files);
}

#[test]
fn relative_output_paths_cannot_escape_the_module_root() {
    let temp = TestDirectory::new("output-escape");
    let root = temp.strict_module();

    let error = package_module(&root, Path::new("../outside")).unwrap_err();

    assert!(matches!(error, PackageError::UnsafePath { .. }));
}

#[test]
#[cfg(unix)]
fn package_rejects_non_portable_archive_names_and_normalization_collisions() {
    let temp = TestDirectory::new("portable-paths");
    let root = temp.strict_module();

    for name in ["..\\outside", "line\nbreak", "C:drive"] {
        let path = root.join(name);
        fs::write(&path, "unsafe").unwrap();
        let error = package_module(&root, &temp.0.join("out")).unwrap_err();
        assert!(matches!(error, PackageError::UnsafePath { .. }), "{error}");
        fs::remove_file(path).unwrap();
    }

    fs::create_dir_all(root.join("portable")).unwrap();
    fs::write(root.join("portable/name"), "first").unwrap();
    fs::write(root.join("portable\\name"), "second").unwrap();
    let error = package_module(&root, &temp.0.join("out")).unwrap_err();
    assert!(matches!(error, PackageError::UnsafePath { .. }), "{error}");
}

#[test]
#[cfg(unix)]
fn package_rejects_case_folded_archive_collisions() {
    let temp = TestDirectory::new("case-collision");
    let root = temp.strict_module();
    fs::write(root.join("Readme.txt"), "first").unwrap();
    if root.join("README.TXT").exists() {
        // A case-insensitive volume cannot hold both fixtures. Exercise
        // the valid single-file case here and both names in the unit test.
        let package = package_module(&root, &temp.0.join("out")).unwrap();
        assert!(package.files.iter().any(|entry| entry.path == "Readme.txt"));
        return;
    }
    fs::write(root.join("README.TXT"), "second").unwrap();

    let error = package_module(&root, &temp.0.join("out")).unwrap_err();

    assert!(
        matches!(error, PackageError::DuplicatePath { .. }),
        "{error}"
    );
}

#[test]
#[cfg(unix)]
fn package_output_rejects_a_symlinked_ancestor() {
    let temp = TestDirectory::new("output-parent-symlink");
    let root = temp.strict_module();
    let external = temp.0.join("external");
    fs::create_dir_all(&external).unwrap();
    let linked_output = temp.0.join("linked-output");
    std::os::unix::fs::symlink(&external, &linked_output).unwrap();

    let error = package_module(&root, &linked_output.join("artifacts")).unwrap_err();

    assert!(
        matches!(error, PackageError::InvalidOutput { .. }),
        "{error}"
    );
    assert_eq!(fs::read_dir(external).unwrap().count(), 0);
}

#[test]
fn packaging_requires_the_declared_runtime_artifact() {
    let temp = TestDirectory::new("runtime-artifact");
    let root = temp.strict_module();
    let manifest = ModuleManifest::load(&root.join("belf.module.yaml")).unwrap();
    let entrypoint = root.join(&manifest.runtime.as_ref().unwrap().entrypoint);
    if entrypoint.exists() {
        fs::remove_file(&entrypoint).unwrap();
    }

    let error = package_module(&root, &temp.0.join("out")).unwrap_err();

    assert!(matches!(error, PackageError::MissingRuntimeArtifact { .. }));
    assert!(
        error
            .to_string()
            .contains(&manifest.runtime.as_ref().unwrap().entrypoint)
    );
}

#[test]
#[cfg(unix)]
fn packaging_stops_at_validation_and_rejects_symlink_escapes() {
    let temp = TestDirectory::new("symlink");
    let root = temp.strict_module();
    std::os::unix::fs::symlink("/etc/passwd", root.join("services/calendar-escape.ts")).unwrap();

    let error = package_module(&root, &temp.0.join("out")).unwrap_err();

    assert!(matches!(error, PackageError::InvalidModule { .. }));
    assert!(error.to_string().contains("BELF-FS-SYMLINK"));
}

fn write_layer_tests(root: &Path) {
    for (relative, layer) in [
        ("tests/contracts/calendar-contract.test.ts", "contract"),
        (
            "tests/permissions/calendar-permissions.test.ts",
            "permission",
        ),
        ("tests/events/calendar-events.test.ts", "event"),
        (
            "tests/integration/calendar-integration.test.ts",
            "integration",
        ),
    ] {
        fs::write(
            root.join(relative),
            format!("export const {layer}BoundaryIsTested = true;\n"),
        )
        .unwrap();
    }
}

fn set_test_commands(root: &Path, commands: &[&str]) {
    let path = root.join("belf.module.yaml");
    let mut manifest = ModuleManifest::load(&path).unwrap();
    manifest.tests.commands = commands
        .iter()
        .map(|command| (*command).to_owned())
        .collect();
    fs::write(path, serde_yaml::to_string(&manifest).unwrap()).unwrap();
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn packaging_requires_every_profile_entrypoint() {
    let temp = TestDirectory::new("profile-artifacts");
    let root = temp.strict_module();
    let path = root.join("belf.module.yaml");
    let mut manifest = ModuleManifest::load(&path).unwrap();
    let mut profiles = manifest.normalized_execution_profiles().unwrap();
    profiles[0].legacy_runtime_kind = None;
    let mut second = profiles[0].clone();
    second.id = "alternative".into();
    second.entrypoint = Some("alternative.js".into());
    profiles.push(second);
    manifest.runtime = None;
    manifest.execution_profiles = Some(profiles);
    fs::write(&path, serde_yaml::to_string(&manifest).unwrap()).unwrap();
    generate_bindings(&root).unwrap();
    let output = temp.0.join("out");
    assert!(
        matches!(package_module(&root, &output), Err(PackageError::MissingRuntimeArtifact {path}) if path == "alternative.js")
    );
    fs::write(root.join("alternative.js"), "// alternative").unwrap();
    package_module(&root, &output).unwrap();
}

fn archive_modes(archive_path: &Path) -> std::collections::BTreeMap<String, u32> {
    let mut archive = ZipArchive::new(fs::File::open(archive_path).unwrap()).unwrap();
    (0..archive.len())
        .map(|index| {
            let entry = archive.by_index(index).unwrap();
            (
                entry.name().unwrap().into_owned(),
                entry.unix_mode().unwrap() & 0o777,
            )
        })
        .collect()
}

#[test]
fn packaging_requires_every_platform_executable_and_dockerfile() {
    use belf_sdk::{ExecutionProfile, ExecutionProfileKind, ExecutionTransport, ServiceLifecycle};

    let temp = TestDirectory::new("platform-artifacts");
    let root = temp.strict_module();
    let path = root.join("belf.module.yaml");
    let mut manifest = ModuleManifest::load(&path).unwrap();
    let mut worker = manifest.normalized_execution_profiles().unwrap().remove(0);
    worker.id = "api".into();
    worker.legacy_runtime_kind = None;
    let desktop = ExecutionProfile {
        id: "desktop".into(),
        kind: ExecutionProfileKind::NativeSidecar,
        language: "rust".into(),
        entrypoint: None,
        platforms: [
            ("linux-x64", "bin/linux-x64/calendar"),
            ("win-x64", "bin/win-x64/calendar.exe"),
        ]
        .into_iter()
        .map(|(platform, path)| (platform.into(), path.into()))
        .collect(),
        transport: ExecutionTransport::Stdio,
        lifecycle: Some(ServiceLifecycle::ChildProcess),
        dockerfile: None,
        legacy_runtime_kind: None,
    };
    let service = ExecutionProfile {
        id: "jobs".into(),
        kind: ExecutionProfileKind::SaasService,
        dockerfile: Some("service/Dockerfile".into()),
        ..worker.clone()
    };
    manifest.runtime = None;
    manifest.execution_profiles = Some(vec![worker, desktop, service]);
    fs::write(&path, serde_yaml::to_string(&manifest).unwrap()).unwrap();
    generate_bindings(&root).unwrap();
    let output = temp.0.join("out");

    for missing in [
        "bin/linux-x64/calendar",
        "bin/win-x64/calendar.exe",
        "service/Dockerfile",
    ] {
        assert!(
            matches!(package_module(&root, &output), Err(PackageError::MissingRuntimeArtifact { path }) if path == missing),
            "{missing}"
        );
        let file = root.join(missing);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "artifact").unwrap();
    }
    let result = package_module(&root, &output).unwrap();
    let modes = archive_modes(&result.archive_path);
    assert_eq!(modes["bin/linux-x64/calendar"], 0o755);
    assert_eq!(modes["bin/win-x64/calendar.exe"], 0o755);
    assert_eq!(modes["service/Dockerfile"], 0o644);
}

#[test]
fn packages_carry_the_installed_identity_marker() {
    let temp = TestDirectory::new("identity-marker");
    let root = temp.strict_module();
    let result = package_module(&root, &temp.0.join("out")).unwrap();
    let mut archive = ZipArchive::new(fs::File::open(&result.archive_path).unwrap()).unwrap();
    let mut marker = String::new();
    archive
        .by_name("module.json")
        .unwrap()
        .read_to_string(&mut marker)
        .unwrap();
    let marker: serde_json::Value = serde_json::from_str(&marker).unwrap();
    assert_eq!(
        marker,
        serde_json::json!({ "id": "calendar", "version": "0.1.0" })
    );

    fs::write(root.join("Module.json"), "{}").unwrap();
    assert!(matches!(
        package_module(&root, &temp.0.join("again")),
        Err(PackageError::ReservedPath { path }) if path == "module.json"
    ));
}

#[test]
fn packaging_keeps_an_entrypoint_inside_otherwise_skipped_directories() {
    let temp = TestDirectory::new("nested-entrypoint");
    let root = temp.strict_module();
    let manifest_path = root.join("belf.module.yaml");
    let manifest = fs::read_to_string(&manifest_path).unwrap();
    assert!(manifest.contains("entrypoint: runtime/index.js"));
    fs::write(
        &manifest_path,
        manifest.replace(
            "entrypoint: runtime/index.js",
            "entrypoint: artifacts/dist/bin/index.js",
        ),
    )
    .unwrap();
    let output = root.join("artifacts/dist/bin");
    fs::create_dir_all(&output).unwrap();
    fs::copy(root.join("runtime/index.js"), output.join("index.js")).unwrap();
    fs::write(output.join("helper.js"), "export {};\n").unwrap();
    fs::write(root.join("artifacts/dist/build.log"), "local").unwrap();
    fs::create_dir_all(root.join("artifacts/old-rid")).unwrap();
    fs::write(root.join("artifacts/old-rid/archive.sha256"), "local").unwrap();
    fs::create_dir_all(root.join("docs/artifacts")).unwrap();
    fs::write(root.join("docs/artifacts/diagram.md"), "# Diagram\n").unwrap();
    generate_bindings(&root).unwrap();

    let result = package_module(&root, &temp.0.join("out")).unwrap();
    let names: Vec<_> = result.files.iter().map(|file| file.path.as_str()).collect();

    assert!(names.contains(&"artifacts/dist/bin/index.js"));
    assert!(names.contains(&"artifacts/dist/bin/helper.js"));
    assert!(names.contains(&"docs/artifacts/diagram.md"));
    assert!(!names.contains(&"artifacts/dist/build.log"));
    assert!(
        !names
            .iter()
            .any(|name| name.starts_with("artifacts/old-rid/"))
    );
}
