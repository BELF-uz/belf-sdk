//! Runs scaffolded module runtimes through the native host, the same path an
//! installed client uses, so template protocol drift fails here.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use belf_module_host::{
    HostLimits, InstalledModule, ModuleProcess, RuntimeCompatibility, RuntimeDescriptor,
    RuntimeModule, SessionScope, ShutdownOutcome,
};
use belf_module_protocol::{MessageKind, ProtocolEnvelope};
use belf_sdk::{ModuleManifest, Preset, ScaffoldOptions, scaffold_module};
use serde_json::json;

static TEMP_SEQUENCE: AtomicUsize = AtomicUsize::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new(label: &str) -> Self {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "belf-sdk-template-runtime-{label}-{}-{sequence}",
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

fn tool_available(program: &str) -> bool {
    Command::new(program)
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

/// Copies a scaffolded module into the installed layout the host expects and
/// returns the modules root and registry entry.
fn install(module_root: &Path, modules_root: &Path) -> RuntimeModule {
    let manifest = ModuleManifest::load(&module_root.join("belf.module.yaml")).unwrap();
    let id = manifest.id.as_str().to_owned();
    // Templates declare one execution profile; the host runs its entrypoint
    // over stdio whatever the profile kind.
    let profile = manifest.normalized_execution_profiles().unwrap().remove(0);
    let version_root = modules_root
        .join(&id)
        .join("versions")
        .join(&manifest.version);
    copy_tree(module_root, &version_root);
    fs::write(
        modules_root.join(&id).join("current.json"),
        serde_json::to_vec(&json!({ "moduleId": id, "version": manifest.version })).unwrap(),
    )
    .unwrap();
    fs::write(
        version_root.join("module.json"),
        serde_json::to_vec(&json!({ "id": id, "version": manifest.version })).unwrap(),
    )
    .unwrap();
    RuntimeModule {
        id: id.clone(),
        version: manifest.version.clone(),
        directory: id,
        manifest: PathBuf::from("belf.module.yaml"),
        contract: PathBuf::from("contracts/module.contract.json"),
        compatibility: RuntimeCompatibility {
            core: manifest.compatibility.core.clone(),
            protocol: 1,
        },
        runtime: RuntimeDescriptor {
            kind: "native".to_owned(),
            language: profile.language.clone(),
            entrypoint: PathBuf::from(
                profile
                    .entrypoint_for(belf_module_protocol::current_platform())
                    .expect("the template profile has an entrypoint for this platform"),
            ),
        },
        client_requirements: None,
    }
}

fn copy_tree(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let target = destination.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn limits() -> HostLimits {
    HostLimits {
        startup_timeout: Duration::from_secs(20),
        command_timeout: Duration::from_secs(10),
        ..HostLimits::default()
    }
}

/// Starts the installed module, sends one undeclared command, and checks the
/// correlated error and a graceful shutdown.
fn exercise(modules_root: &Path, descriptor: &RuntimeModule) {
    let installed = InstalledModule::resolve(modules_root, descriptor).unwrap();
    let scope = SessionScope::new("org_template", Some("device_template".to_owned()));
    let mut process = ModuleProcess::spawn(installed, scope, limits()).unwrap_or_else(|error| {
        panic!(
            "{} did not complete the ready handshake: {error}",
            descriptor.id
        )
    });

    let response = process
        .invoke(ProtocolEnvelope {
            protocol_version: 1,
            message_id: "msg_template".to_owned(),
            module_id: descriptor.id.clone(),
            organization_id: Some("org_template".to_owned()),
            device_id: Some("device_template".to_owned()),
            kind: MessageKind::Command,
            name: format!("{}.missing", descriptor.id),
            timestamp: "2026-12-26T00:00:00Z".to_owned(),
            idempotency_key: Some("idem_template".to_owned()),
            payload: json!({}),
        })
        .unwrap();

    assert_eq!(response.kind, MessageKind::Error);
    assert_eq!(response.message_id, "msg_template");
    assert_eq!(response.name, format!("{}.unknown-command", descriptor.id));
    assert_eq!(response.organization_id.as_deref(), Some("org_template"));
    assert_eq!(response.device_id.as_deref(), Some("device_template"));
    assert_eq!(process.shutdown().unwrap(), ShutdownOutcome::Graceful);
}

#[test]
fn typescript_runtime_template_runs_under_the_native_host() {
    if !tool_available("node") {
        eprintln!("skipping: node is not installed");
        return;
    }
    let temp = TestDirectory::new("typescript");
    let root = scaffold_module(ScaffoldOptions {
        module_id: "calendar".to_owned(),
        preset: Preset::Backend,
        language: None,
        destination: temp.0.join("calendar"),
        in_place: true,
    })
    .unwrap()
    .root;
    let modules_root = temp.0.join("modules");
    let descriptor = install(&root, &modules_root);

    exercise(&modules_root, &descriptor);
}

#[test]
fn csharp_runtime_template_runs_under_the_native_host() {
    if !tool_available("dotnet") {
        eprintln!("skipping: dotnet is not installed");
        return;
    }
    let temp = TestDirectory::new("csharp");
    let root = scaffold_module(ScaffoldOptions {
        module_id: "employee-monitoring".to_owned(),
        preset: Preset::Native,
        language: None,
        destination: temp.0.join("employee-monitoring"),
        in_place: true,
    })
    .unwrap()
    .root;
    let build = Command::new("dotnet")
        .args(["build", "--nologo"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "dotnet build failed:\n{}",
        String::from_utf8_lossy(&build.stdout)
    );
    let modules_root = temp.0.join("modules");
    let descriptor = install(&root, &modules_root);

    exercise(&modules_root, &descriptor);
}
