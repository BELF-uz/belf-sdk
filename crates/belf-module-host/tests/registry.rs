use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use belf_module_host::{RegistryError, RuntimeRegistry, UnavailableReason};
use semver::Version;
use serde_json::{Value, json};

static TEMP_SEQUENCE: AtomicUsize = AtomicUsize::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new(label: &str) -> Self {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "belf-module-host-registry-{label}-{}-{sequence}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn registry(&self, value: &Value) -> PathBuf {
        let path = self.0.join("registry.json");
        fs::write(&path, serde_json::to_vec_pretty(value).unwrap()).unwrap();
        path
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn module(id: &str, core: &str, protocol: u32) -> Value {
    json!({
        "id": id,
        "version": "0.1.0",
        "directory": id,
        "manifest": "belf.module.yaml",
        "contract": "contracts/module.contract.json",
        "compatibility": { "core": core, "protocol": protocol },
        "runtime": {
            "kind": "native",
            "language": "csharp",
            "entrypoint": format!("bin/{id}")
        },
        "clientRequirements": {
            "required": true,
            "version": ">=1.0.0, <2.0.0",
            "capabilities": [format!("{id}.status")]
        },
        "dependencies": [],
        "permissions": [],
        "routes": [],
        "publishedEvents": [],
        "subscribedEvents": [],
        "jobs": [],
        "rpcs": [],
        "frontend": null
    })
}

fn registry(modules: Vec<Value>) -> Value {
    json!({
        "schemaVersion": 1,
        "generatorVersion": "0.1.0",
        "modules": modules
    })
}

fn current_core() -> Version {
    Version::parse("1.5.0").unwrap()
}

fn current_client() -> Version {
    Version::parse("1.2.0").unwrap()
}

#[test]
fn loads_a_sorted_compatible_native_registry() {
    let temp = TestDirectory::new("valid");
    let path = temp.registry(&registry(vec![
        module("calendar", ">=1.0.0, <2.0.0", 1),
        module("employee-monitoring", ">=1.0.0, <2.0.0", 1),
    ]));

    let loaded = RuntimeRegistry::load(&path, &current_core(), &current_client()).unwrap();

    assert_eq!(
        loaded
            .modules
            .iter()
            .map(|module| module.id.as_str())
            .collect::<Vec<_>>(),
        ["calendar", "employee-monitoring"]
    );
    assert_eq!(
        loaded.modules[1].runtime.entrypoint,
        Path::new("bin/employee-monitoring")
    );
}

#[test]
fn rejects_an_unsupported_registry_schema() {
    let temp = TestDirectory::new("compatibility");

    let mut unsupported_schema = registry(vec![]);
    unsupported_schema["schemaVersion"] = json!(2);
    let error = RuntimeRegistry::load(
        &temp.registry(&unsupported_schema),
        &current_core(),
        &current_client(),
    )
    .unwrap_err();
    assert!(matches!(error, RegistryError::UnsupportedSchema(2)));
}

#[test]
fn isolates_incompatible_modules_without_hiding_compatible_ones() {
    let temp = TestDirectory::new("per-module-compatibility");
    let loaded = RuntimeRegistry::load(
        &temp.registry(&registry(vec![
            module("calendar", ">=1.0.0, <2.0.0", 1),
            module("employee-monitoring", ">=1.0.0, <2.0.0", 2),
            module("zeta-monitoring", ">=2.0.0", 1),
        ])),
        &current_core(),
        &current_client(),
    )
    .unwrap();

    assert_eq!(
        loaded
            .modules
            .iter()
            .map(|module| module.id.as_str())
            .collect::<Vec<_>>(),
        ["calendar"]
    );
    assert_eq!(loaded.unavailable.len(), 2);
    assert!(matches!(
        &loaded.unavailable[0].reason,
        UnavailableReason::UnsupportedProtocol(2)
    ));
    assert!(matches!(
        &loaded.unavailable[1].reason,
        UnavailableReason::IncompatibleCore { requirement, .. }
            if requirement == ">=2.0.0"
    ));
}

#[test]
fn rejects_unsorted_duplicate_or_unsafe_module_entries() {
    let temp = TestDirectory::new("ordering");
    let unsorted = registry(vec![
        module("zeta", ">=1.0.0", 1),
        module("alpha", ">=1.0.0", 1),
    ]);
    assert!(matches!(
        RuntimeRegistry::load(
            &temp.registry(&unsorted),
            &current_core(),
            &current_client()
        ),
        Err(RegistryError::UnsortedModules)
    ));

    let duplicate = registry(vec![
        module("alpha", ">=1.0.0", 1),
        module("alpha", ">=1.0.0", 1),
    ]);
    assert!(matches!(
        RuntimeRegistry::load(&temp.registry(&duplicate), &current_core(), &current_client()),
        Err(RegistryError::DuplicateModule(id)) if id == "alpha"
    ));

    let unsafe_id = registry(vec![module("../monitoring", ">=1.0.0", 1)]);
    assert!(matches!(
        RuntimeRegistry::load(&temp.registry(&unsafe_id), &current_core(), &current_client()),
        Err(RegistryError::InvalidModuleId(id)) if id == "../monitoring"
    ));
}

#[test]
fn ignores_non_native_entries_but_rejects_unsafe_native_entrypoints() {
    let temp = TestDirectory::new("runtime");
    let mut non_native = module("calendar", ">=1.0.0", 1);
    non_native["runtime"]["kind"] = json!("node");
    let loaded = RuntimeRegistry::load(
        &temp.registry(&registry(vec![
            non_native,
            module("employee-monitoring", ">=1.0.0", 1),
        ])),
        &current_core(),
        &current_client(),
    )
    .unwrap();
    assert_eq!(loaded.modules.len(), 1);
    assert_eq!(loaded.modules[0].id, "employee-monitoring");

    let mut traversal = module("employee-monitoring", ">=1.0.0", 1);
    traversal["runtime"]["entrypoint"] = json!("../outside");
    assert!(matches!(
        RuntimeRegistry::load(&temp.registry(&registry(vec![traversal])), &current_core(), &current_client()),
        Err(RegistryError::UnsafeRegistryPath { field, .. }) if field == "runtime.entrypoint"
    ));
}

#[test]
fn marks_a_module_unavailable_for_an_incompatible_client() {
    let temp = TestDirectory::new("client-compatibility");
    let mut future_client = module("employee-monitoring", ">=1.0.0, <2.0.0", 1);
    future_client["clientRequirements"]["version"] = json!(">=2.0.0");
    let loaded = RuntimeRegistry::load(
        &temp.registry(&registry(vec![
            module("calendar", ">=1.0.0, <2.0.0", 1),
            future_client,
        ])),
        &current_core(),
        &current_client(),
    )
    .unwrap();

    assert_eq!(loaded.modules.len(), 1);
    assert_eq!(loaded.modules[0].id, "calendar");
    assert!(matches!(
        &loaded.unavailable[0].reason,
        UnavailableReason::IncompatibleClient { requirement, actual }
            if requirement == ">=2.0.0" && actual == &current_client()
    ));
}
