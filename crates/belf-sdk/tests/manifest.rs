use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use belf_sdk::ModuleManifest;

static FIXTURE_SEQUENCE: AtomicUsize = AtomicUsize::new(0);

struct ManifestFixture {
    root: PathBuf,
    path: PathBuf,
}

impl ManifestFixture {
    fn new(contents: &str) -> Self {
        let sequence = FIXTURE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "belf-sdk-manifest-{}-{sequence}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("belf.module.yaml");
        fs::write(&path, contents).unwrap();
        Self { root, path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for ManifestFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn full_manifest() -> String {
    r#"schemaVersion: 1
id: calendar
displayName:
  en: Calendar
  ru: Календарь
version: 0.1.0
compatibility:
  core: ">=1.0.0, <2.0.0"
  protocol: 1
runtime:
  kind: node
  language: typescript
  entrypoint: dist/index.js
dependsOn: []
permissions:
  - id: calendar.read
routes:
  - id: list-events
    method: GET
    path: /events
    permission: calendar.read
    handler: adapters/http/list-events
    authorization: [organization, module, permission, contract]
events:
  publishes:
    - id: calendar.event-created
      contract: EventCreated
      delivery: after-commit
  subscribes: []
jobs: []
data:
  tables: [calendar_events]
  storage: [modules/calendar/]
  migrations: forward-only
personalData: []
hooks: {}
frontend:
  entrypoint: frontend/index.jsx
  routes:
    - id: calendar
      path: /calendar
      component: CalendarPage
  menu:
    - id: calendar
      route: /calendar
      label: modules.calendar.menu
  translations: [ru, en]
tests:
  commands: ["npm test"]
"#
    .to_owned()
}

#[test]
fn rejects_missing_required_manifest_fields() {
    let fixture = ManifestFixture::new("schemaVersion: 1\nid: calendar\n");

    let error = ModuleManifest::load(fixture.path()).unwrap_err();

    assert!(error.to_string().contains("displayName"));
}

#[test]
fn tariffs_are_not_part_of_the_manifest_contract() {
    let yaml = format!("{}tariffs:\n  monthly: 10\n", full_manifest());
    let fixture = ManifestFixture::new(&yaml);

    let error = ModuleManifest::load(fixture.path()).unwrap_err();

    assert!(error.to_string().contains("tariffs"));
}

#[test]
fn reports_duplicate_routes_permissions_and_published_events() {
    let yaml = full_manifest()
        .replace(
            "permissions:\n  - id: calendar.read\n",
            "permissions:\n  - id: calendar.read\n  - id: calendar.read\n",
        )
        .replace(
            "    authorization: [organization, module, permission, contract]\n",
            "    authorization: [organization, module, permission, contract]\n  - id: list-events\n    method: GET\n    path: /other-events\n    permission: calendar.read\n    handler: adapters/http/list-other-events\n    authorization: [organization, module, permission, contract]\n",
        )
        .replace(
            "      delivery: after-commit\n  subscribes: []\n",
            "      delivery: after-commit\n    - id: calendar.event-created\n      contract: EventCreated\n      delivery: after-commit\n  subscribes: []\n",
        );
    let fixture = ManifestFixture::new(&yaml);
    let manifest = ModuleManifest::load(fixture.path()).unwrap();

    let report = manifest.validate();

    assert!(report.has_code("BELF-MANIFEST-DUPLICATE-ROUTE"));
    assert!(report.has_code("BELF-MANIFEST-DUPLICATE-PERMISSION"));
    assert!(report.has_code("BELF-MANIFEST-DUPLICATE-EVENT"));
}

#[test]
fn reports_cross_module_references_without_declared_dependency() {
    let yaml = full_manifest().replace(
        "  subscribes: []\n",
        r#"  subscribes:
    - id: messaging.message-created
      handler: adapters/events/on-message-created
      idempotent: true
"#,
    );
    let fixture = ManifestFixture::new(&yaml);
    let manifest = ModuleManifest::load(fixture.path()).unwrap();

    let report = manifest.validate();

    assert!(report.has_code("BELF-MANIFEST-DEPENDENCY-UNDECLARED"));
}

#[test]
fn reports_invalid_core_compatibility_ranges() {
    let yaml = full_manifest().replace(
        "  core: \">=1.0.0, <2.0.0\"\n",
        "  core: definitely-not-a-range\n",
    );
    let fixture = ManifestFixture::new(&yaml);
    let manifest = ModuleManifest::load(fixture.path()).unwrap();

    let report = manifest.validate();

    assert!(report.has_code("BELF-MANIFEST-COMPATIBILITY"));
}

#[test]
fn accepts_the_fullstack_calendar_example() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/manifests/calendar.yaml");
    let manifest = ModuleManifest::load(&path).expect("calendar manifest");

    assert!(manifest.validate().is_valid());
    assert_eq!(manifest.id.as_str(), "calendar");
}

#[test]
fn accepts_a_native_module_without_database_or_frontend() {
    let fixture = ManifestFixture::new(
        r#"schemaVersion: 1
id: proctoring
displayName:
  en: Employee Monitoring
  ru: Мониторинг сотрудников
version: 0.1.0
compatibility:
  core: "^1.0.0"
  protocol: 1
runtime:
  kind: native
  language: csharp
  entrypoint: Belf.Proctoring.Module.dll
dependsOn: []
permissions: []
routes: []
events:
  publishes: []
  subscribes: []
jobs: []
data:
  tables: []
  storage: []
  migrations: forward-only
personalData: []
hooks: {}
tests:
  commands: ["dotnet test"]
"#,
    );
    let manifest = ModuleManifest::load(fixture.path()).unwrap();

    assert!(manifest.validate().is_valid());
    assert!(manifest.frontend.is_none());
}

#[test]
fn installed_client_requirements_are_namespaced_and_versioned() {
    let valid = full_manifest().replace(
        "dependsOn: []\n",
        "dependsOn: []\nclientRequirements:\n  required: true\n  version: \">=1.4.0, <2.0.0\"\n  capabilities:\n    - calendar.native-notifications\n",
    );
    let fixture = ManifestFixture::new(&valid);
    let manifest = ModuleManifest::load(fixture.path()).unwrap();

    assert!(manifest.validate().is_valid());
    assert!(manifest.client_requirements.as_ref().unwrap().required);
    assert!(ModuleManifest::schema()["properties"]["clientRequirements"].is_object());

    let invalid = valid
        .replace(">=1.4.0, <2.0.0", "not-a-version-range")
        .replace(
            "calendar.native-notifications",
            "employee-monitoring.capture",
        );
    let fixture = ManifestFixture::new(&invalid);
    let manifest = ModuleManifest::load(fixture.path()).unwrap();
    let report = manifest.validate();

    assert!(report.has_code("BELF-MANIFEST-CLIENT-REQUIREMENTS"));
}

#[test]
fn absent_hooks_are_omitted_and_null_hooks_are_rejected_by_manifest_v1() {
    let fixture = ManifestFixture::new(&full_manifest());
    let manifest = ModuleManifest::load(fixture.path()).unwrap();
    let serialized = serde_yaml::to_string(&manifest).unwrap();

    assert!(!serialized.contains("onEnable: null"));
    assert!(!serialized.contains("onDisable: null"));
    assert!(!serialized.contains("exportPersonalData: null"));
    assert!(!serialized.contains("deletePersonalData: null"));

    let invalid = full_manifest().replace("hooks: {}", "hooks:\n  onEnable: null");
    let fixture = ManifestFixture::new(&invalid);
    let error = ModuleManifest::load(fixture.path()).unwrap_err();
    assert!(error.to_string().contains("hooks.onEnable"), "{error}");
}

#[test]
fn manifest_rejects_escaping_paths_storage_and_non_sql_identifiers() {
    let yaml = full_manifest()
        .replace(
            "  subscribes: []",
            "  subscribes:\n    - id: calendar.event-archived\n      handler: ../outside-handler\n      idempotent: true",
        )
        .replace(
            "  storage: [modules/calendar/]",
            "  storage: [modules/calendar/../other/]",
        )
        .replace("  tables: [calendar_events]", "  tables: [calendar_events;drop]")
        .replace("hooks: {}", "hooks:\n  onEnable: ../outside-hook");
    let fixture = ManifestFixture::new(&yaml);
    let manifest = ModuleManifest::load(fixture.path()).unwrap();

    let report = manifest.validate();

    assert!(report.has_code("BELF-MANIFEST-PATH"));
    assert!(report.has_code("BELF-MANIFEST-STORAGE-OWNERSHIP"));
    assert!(report.has_code("BELF-MANIFEST-DATA-OWNERSHIP"));
}
