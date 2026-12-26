use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use belf_sdk::manifest::{ClientRequirementsManifest, DependencyManifest};
use belf_sdk::{
    ModuleContract, ModuleManifest, Preset, ResourceKind, ScaffoldOptions, add_resource,
    build_registry, scaffold_module,
};

static TEMP_SEQUENCE: AtomicUsize = AtomicUsize::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new(label: &str) -> Self {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "belf-sdk-registry-{label}-{}-{sequence}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn scaffold(&self, id: &str) -> PathBuf {
        scaffold_module(ScaffoldOptions {
            module_id: id.to_owned(),
            preset: Preset::Fullstack,
            language: None,
            destination: self.0.join("modules"),
            in_place: false,
        })
        .unwrap()
        .root
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn registry_entries_and_dependencies_are_sorted_and_output_is_deterministic() {
    let temp = TestDirectory::new("sorted");
    temp.scaffold("zeta");
    let alpha = temp.scaffold("alpha");
    let beta = temp.scaffold("beta");
    add_dependency(&alpha, "beta", "^0.1.0");
    add_dependency(&alpha, "zeta", "^0.1.0");
    let output = temp.path().join("registry.json");

    let first = build_registry(&temp.path().join("modules"), &output).unwrap();
    let first_bytes = fs::read(&output).unwrap();
    let second = build_registry(&temp.path().join("modules"), &output).unwrap();

    assert_eq!(
        first
            .modules
            .iter()
            .map(|module| module.id.as_str())
            .collect::<Vec<_>>(),
        ["alpha", "beta", "zeta"]
    );
    assert_eq!(first.modules[0].dependencies, ["beta", "zeta"]);
    assert_eq!(first, second);
    assert_eq!(fs::read(output).unwrap(), first_bytes);
    assert!(beta.join("belf.module.yaml").is_file());
}

#[test]
fn duplicate_module_ids_are_rejected() {
    let temp = TestDirectory::new("duplicate");
    let first = scaffold_outside(&temp, "first-source", "calendar");
    let second = scaffold_outside(&temp, "second-source", "calendar");
    let modules = temp.path().join("modules");
    fs::create_dir_all(&modules).unwrap();
    fs::rename(first, modules.join("one")).unwrap();
    fs::rename(second, modules.join("two")).unwrap();

    let error = build_registry(&modules, &temp.path().join("registry.json")).unwrap_err();

    assert!(error.to_string().contains("duplicate module ID `calendar`"));
}

#[test]
fn missing_dependencies_are_rejected_before_output_is_written() {
    let temp = TestDirectory::new("missing");
    let calendar = temp.scaffold("calendar");
    add_dependency(&calendar, "messaging", "^1.0.0");
    let output = temp.path().join("registry.json");

    let error = build_registry(&temp.path().join("modules"), &output).unwrap_err();

    assert!(error.to_string().contains("missing dependency `messaging`"));
    assert!(!output.exists());
}

#[test]
fn dependency_cycles_report_the_complete_cycle() {
    let temp = TestDirectory::new("cycle");
    let alpha = temp.scaffold("alpha");
    let beta = temp.scaffold("beta");
    add_dependency(&alpha, "beta", "^0.1.0");
    add_dependency(&beta, "alpha", "^0.1.0");

    let error = build_registry(
        &temp.path().join("modules"),
        &temp.path().join("registry.json"),
    )
    .unwrap_err();

    let message = error.to_string();
    assert!(message.contains("dependency cycle"));
    assert!(message.contains("alpha"));
    assert!(message.contains("beta"));
}

#[test]
fn incompatible_dependency_versions_are_rejected() {
    let temp = TestDirectory::new("compatibility");
    let calendar = temp.scaffold("calendar");
    temp.scaffold("messaging");
    add_dependency(&calendar, "messaging", ">=2.0.0");

    let error = build_registry(
        &temp.path().join("modules"),
        &temp.path().join("registry.json"),
    )
    .unwrap_err();

    assert!(error.to_string().contains("does not satisfy `>=2.0.0`"));
}

#[test]
fn malformed_manifests_are_actionable_registry_errors() {
    let temp = TestDirectory::new("malformed");
    let module = temp.path().join("modules/broken");
    fs::create_dir_all(&module).unwrap();
    fs::write(module.join("belf.module.yaml"), "id: Broken_Module\n").unwrap();

    let error = build_registry(
        &temp.path().join("modules"),
        &temp.path().join("registry.json"),
    )
    .unwrap_err();

    assert!(error.to_string().contains("broken/belf.module.yaml"));
}

#[test]
fn registry_projects_sorted_installed_client_requirements() {
    let temp = TestDirectory::new("client-requirements");
    let module = temp.scaffold("employee-monitoring");
    let path = module.join("belf.module.yaml");
    let mut manifest = ModuleManifest::load(&path).unwrap();
    manifest.client_requirements = Some(ClientRequirementsManifest {
        required: true,
        version: ">=1.4.0, <2.0.0".to_owned(),
        capabilities: vec![
            "employee-monitoring.system-events".to_owned(),
            "employee-monitoring.screen-capture".to_owned(),
        ],
    });
    fs::write(path, serde_yaml::to_string(&manifest).unwrap()).unwrap();

    let registry = build_registry(
        &temp.path().join("modules"),
        &temp.path().join("registry.json"),
    )
    .unwrap();
    let requirements = registry.modules[0].client_requirements.as_ref().unwrap();

    assert!(requirements.required);
    assert_eq!(requirements.version, ">=1.4.0, <2.0.0");
    assert_eq!(
        requirements.capabilities,
        [
            "employee-monitoring.screen-capture",
            "employee-monitoring.system-events"
        ]
    );
}

#[test]
fn registry_rejects_architecturally_unsafe_modules_without_replacing_output() {
    let temp = TestDirectory::new("architectural-validation");
    let module = temp.scaffold("calendar");
    add_resource(&module, ResourceKind::Route, "list-events").unwrap();
    add_resource(&module, ResourceKind::Handler, "event-archived").unwrap();
    let path = module.join("belf.module.yaml");
    let mut manifest = ModuleManifest::load(&path).unwrap();
    manifest.routes[0].authorization.swap(0, 2);
    manifest.events.subscribes[0].idempotent = false;
    fs::write(path, serde_yaml::to_string(&manifest).unwrap()).unwrap();
    let output = temp.path().join("registry.json");
    fs::write(&output, "preserve-existing-registry\n").unwrap();

    let error = build_registry(&temp.path().join("modules"), &output).unwrap_err();
    let message = error.to_string();

    assert!(message.contains("BELF-AUTHORIZATION-ORDER"), "{message}");
    assert!(
        message.contains("BELF-EVENT-HANDLER-IDEMPOTENCY"),
        "{message}"
    );
    assert_eq!(
        fs::read_to_string(output).unwrap(),
        "preserve-existing-registry\n"
    );
}

#[test]
fn contract_manifest_mismatches_have_actionable_registry_diagnostics() {
    let temp = TestDirectory::new("contract-mismatch");
    let module = temp.scaffold("calendar");
    let path = module.join("contracts/module.contract.json");
    let mut contract = ModuleContract::load(&path).unwrap();
    contract.version = "0.2.0".to_owned();
    fs::write(path, serde_json::to_string_pretty(&contract).unwrap()).unwrap();

    let error = build_registry(
        &temp.path().join("modules"),
        &temp.path().join("registry.json"),
    )
    .unwrap_err();
    let message = error.to_string();

    assert!(
        message.contains("BELF-CONTRACT-MANIFEST-MISMATCH"),
        "{message}"
    );
    assert!(!message.contains("[]"), "{message}");
}

#[test]
fn registry_projects_core_and_protocol_compatibility() {
    let temp = TestDirectory::new("host-compatibility");
    temp.scaffold("calendar");
    let output = temp.path().join("registry.json");

    build_registry(&temp.path().join("modules"), &output).unwrap();
    let registry: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(output).unwrap()).unwrap();

    assert_eq!(
        registry["modules"][0]["compatibility"]["core"],
        ">=1.0.0, <2.0.0"
    );
    assert_eq!(registry["modules"][0]["compatibility"]["protocol"], 1);
}

fn add_dependency(root: &Path, dependency: &str, version: &str) {
    let path = root.join("belf.module.yaml");
    let mut manifest = ModuleManifest::load(&path).unwrap();
    manifest.depends_on.push(DependencyManifest {
        id: belf_sdk::ModuleId::parse(dependency).unwrap(),
        version: version.to_owned(),
    });
    fs::write(path, serde_yaml::to_string(&manifest).unwrap()).unwrap();
}

fn scaffold_outside(temp: &TestDirectory, label: &str, id: &str) -> PathBuf {
    scaffold_module(ScaffoldOptions {
        module_id: id.to_owned(),
        preset: Preset::Fullstack,
        language: None,
        destination: temp.path().join(label),
        in_place: false,
    })
    .unwrap()
    .root
}

#[test]
fn registry_normalizes_legacy_and_sorts_profiles_without_runtime() {
    let temp = TestDirectory::new("profiles");
    // A module written before execution profiles still declares `runtime`.
    let alpha = temp.scaffold("alpha").join("belf.module.yaml");
    let mut legacy: serde_json::Value =
        serde_yaml::from_str(&fs::read_to_string(&alpha).unwrap()).unwrap();
    let entrypoint = legacy["executionProfiles"][0]["entrypoint"].clone();
    legacy.as_object_mut().unwrap().remove("executionProfiles");
    legacy["runtime"] =
        serde_json::json!({"kind": "node", "language": "typescript", "entrypoint": entrypoint});
    fs::write(&alpha, serde_yaml::to_string(&legacy).unwrap()).unwrap();
    let path = temp.scaffold("beta").join("belf.module.yaml");
    let mut module: serde_json::Value =
        serde_yaml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    module["executionProfiles"] = serde_json::json!([
        {"id":"web","kind":"web-extension","transport":"https","language":"typescript","entrypoint":"frontend/index.jsx"},
        {"id":"desktop","kind":"native-sidecar","transport":"stdio","lifecycle":"child-process","language":"rust","entrypoint":"bin/beta"}
    ]);
    let generate = |module: &serde_json::Value| {
        fs::write(&path, serde_yaml::to_string(module).unwrap()).unwrap();
        let registry = build_registry(
            &temp.path().join("modules"),
            &temp.path().join("registry.json"),
        )
        .unwrap();
        serde_json::to_value(registry).unwrap()
    };
    let value = generate(&module);
    assert_eq!(value["schemaVersion"], 2);
    let modules = value["modules"].as_array().unwrap();
    assert!(modules.iter().all(|m| m.get("runtime").is_none()));
    assert_eq!(modules[0]["executionProfiles"][0]["kind"], "worker");
    assert_eq!(
        modules[0]["executionProfiles"][0]["legacyRuntimeKind"],
        "node"
    );
    assert_eq!(modules[1]["executionProfiles"][0]["id"], "desktop");
    module["executionProfiles"]
        .as_array_mut()
        .unwrap()
        .reverse();
    assert_eq!(value, generate(&module));
}

#[test]
fn published_profile_snapshot_matches_the_schema_and_example_registry() {
    use sha2::{Digest, Sha256};

    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let guide = fs::read_to_string(root.join("docs/execution-profiles.md")).unwrap();
    let temp = TestDirectory::new("profile-snapshot");
    let registry = temp.path().join("registry.json");
    build_registry(&root.join("examples/modules"), &registry).unwrap();
    for (label, path) in [
        (
            "Manifest schema",
            root.join("schemas/belf.module-v1.schema.json"),
        ),
        ("Example registry", registry),
    ] {
        let digest = Sha256::digest(fs::read(path).unwrap());
        let expected = format!("- {label} SHA-256 `{digest:x}`");
        assert!(
            guide.lines().any(|line| line == expected),
            "Review the SDK snapshot and refresh {label} after contract changes"
        );
    }
}
