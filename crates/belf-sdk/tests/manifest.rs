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

const PROFILES: &str = r#"executionProfiles:
  - {id: windows, kind: native-sidecar, language: csharp, entrypoint: bin/service, lifecycle: system-service, transport: named-pipe}
  - {id: desktop, kind: native-sidecar, language: rust, platforms: {linux-x64: bin/linux-x64/agent, win-x64: bin/win-x64/agent.exe}, lifecycle: child-process, transport: stdio}
  - {id: api, kind: worker, language: typescript, entrypoint: dist/api.js, transport: https}
  - {id: jobs, kind: saas-service, language: typescript, entrypoint: dist/jobs.js, dockerfile: service/Dockerfile, transport: https}
  - {id: ui, kind: web-extension, language: javascript, entrypoint: dist/ui.js, transport: https}
"#;

fn portable_manifest() -> String {
    full_manifest().replace(
        "runtime:\n  kind: node\n  language: typescript\n  entrypoint: dist/index.js\n",
        PROFILES,
    )
}

#[test]
fn accepts_all_portable_profiles_and_service_transports() {
    for transport in ["named-pipe", "unix-socket"] {
        let fixture = ManifestFixture::new(&portable_manifest().replace("named-pipe", transport));
        let manifest = ModuleManifest::load(fixture.path()).unwrap();
        assert!(manifest.validate().is_valid());
    }
    let fixture =
        ManifestFixture::new(&portable_manifest().replace("dist/api.js", "dist/api.wasm"));
    assert!(
        ModuleManifest::load(fixture.path())
            .unwrap()
            .validate()
            .is_valid()
    );
}

#[test]
fn rejects_mixed_duplicate_or_unsafe_profiles() {
    for yaml in [
        format!("{}{PROFILES}", full_manifest()),
        portable_manifest().replace("id: ui,", "id: api,"),
        portable_manifest().replace("named-pipe", "stdio"),
        portable_manifest().replace("dist/ui.js", "../ui.js"),
        portable_manifest().replace("id: ui,", "id: ui, price: 10,"),
        // Deployment resources are assigned by BELF, never by the author.
        portable_manifest().replace(
            "entrypoint: dist/api.js,",
            "entrypoint: dist/api.js, image: 'registry.example.com/api@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',",
        ),
        portable_manifest().replace(
            "entrypoint: dist/ui.js,",
            "entrypoint: dist/ui.js, origin: 'https://calendar.modules.example.com',",
        ),
        // A worker runs a script or WebAssembly bundle, not a binary.
        portable_manifest().replace("dist/api.js", "bin/api"),
        portable_manifest().replace(" dockerfile: service/Dockerfile,", ""),
        portable_manifest().replace("dockerfile: service/Dockerfile", "dockerfile: ../Dockerfile"),
        portable_manifest().replace("win-x64:", "win-x86:"),
        portable_manifest().replace("platforms: {", "entrypoint: bin/agent, platforms: {"),
        portable_manifest().replace("platforms: {linux-x64: bin/linux-x64/agent, win-x64: bin/win-x64/agent.exe}", "platforms: {}"),
        portable_manifest().replace(
            "kind: worker, language: typescript,",
            "kind: worker, language: typescript, platforms: {win-x64: bin/api.exe},",
        ),
        portable_manifest().replace("dist/ui.js, transport: https", "dist/ui.js, transport: stdio"),
    ] {
        let fixture = ManifestFixture::new(&yaml);
        assert!(
            !ModuleManifest::load(fixture.path()).is_ok_and(|m| m.validate().is_valid()),
            "{yaml}"
        );
    }
}

#[test]
fn normalizes_every_legacy_kind_without_inventing_deployment_approval() {
    use belf_sdk::{ExecutionProfileKind, ExecutionTransport, ServiceLifecycle};
    for (kind, expected) in [
        ("native", ExecutionProfileKind::NativeSidecar),
        ("node", ExecutionProfileKind::Worker),
        ("remote", ExecutionProfileKind::SaasService),
        ("wasm", ExecutionProfileKind::Worker),
    ] {
        let fixture =
            ManifestFixture::new(&full_manifest().replace("kind: node", &format!("kind: {kind}")));
        let manifest = ModuleManifest::load(fixture.path()).unwrap();
        let profiles = manifest.normalized_execution_profiles().unwrap();
        assert_eq!(profiles.len(), 1);
        let profile = &profiles[0];
        assert_eq!(profile.kind, expected, "{kind}");
        assert_eq!(profile.entrypoint.as_deref(), Some("dist/index.js"));
        assert_eq!(profile.dockerfile, None);
        assert!(profile.platforms.is_empty());
        if kind == "native" {
            assert_eq!(profile.transport, ExecutionTransport::Stdio);
            assert_eq!(profile.lifecycle, Some(ServiceLifecycle::ChildProcess));
        } else {
            assert_eq!(profile.legacy_runtime_kind.as_deref(), Some(kind));
            assert_eq!(profile.lifecycle, None);
        }
    }
}

#[test]
fn profiles_are_checked_even_when_constructed_without_schema_validation() {
    let fixture = ManifestFixture::new(&portable_manifest());
    let mut manifest = ModuleManifest::load(fixture.path()).unwrap();
    let normalized = manifest.normalized_execution_profiles().unwrap();
    assert_eq!(normalized[0].id, "api");
    assert_eq!(
        manifest.execution_profiles.as_ref().unwrap()[0].id,
        "windows"
    );
    manifest.execution_profiles.as_mut().unwrap()[1].legacy_runtime_kind = Some("node".into());
    assert!(
        manifest
            .normalized_execution_profiles()
            .unwrap_err()
            .has_code("BELF-EXECUTION-PROFILE")
    );
    manifest.execution_profiles = Some(vec![]);
    assert!(manifest.normalized_execution_profiles().is_err());
    manifest.execution_profiles = None;
    assert!(manifest.normalized_execution_profiles().is_err());
    assert!(
        serde_yaml::from_str::<ModuleManifest>(&format!("{}runtime: null\n", portable_manifest()))
            .is_err()
    );
}

#[test]
fn rejects_ambiguous_child_profiles_before_registry_generation() {
    let yaml = portable_manifest().replace(
        "system-service, transport: named-pipe",
        "child-process, transport: stdio",
    );
    let fixture = ManifestFixture::new(&yaml);
    let mut manifest = ModuleManifest::load(fixture.path()).unwrap();
    let profiles = manifest.execution_profiles.as_mut().unwrap();
    let mut other = profiles[0].clone();
    other.id = "second-child".into();
    profiles.push(other);
    assert!(manifest.validate().has_code("BELF-EXECUTION-PROFILE"));
    assert!(manifest.normalized_execution_profiles().is_err());
}
