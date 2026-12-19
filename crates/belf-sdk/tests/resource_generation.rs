use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use belf_sdk::manifest::DependencyManifest;
use belf_sdk::{
    ModuleContract, ModuleManifest, Preset, ResourceKind, ScaffoldOptions, add_resource,
    scaffold_module,
};

static TEMP_SEQUENCE: AtomicUsize = AtomicUsize::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new(label: &str) -> Self {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "belf-sdk-resource-{label}-{}-{sequence}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn scaffold(&self, id: &str, preset: Preset) -> PathBuf {
        scaffold_module(ScaffoldOptions {
            module_id: id.to_owned(),
            preset,
            language: None,
            destination: self.0.clone(),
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
fn every_resource_kind_uses_module_derived_names_and_updates_sources_of_truth() {
    let temp = TestDirectory::new("all-kinds");
    let root = temp.scaffold("calendar", Preset::Fullstack);

    add_resource(&root, ResourceKind::Permission, "manage").unwrap();
    add_resource(&root, ResourceKind::Route, "list-events").unwrap();
    add_resource(&root, ResourceKind::Event, "event-created").unwrap();
    add_resource(&root, ResourceKind::Handler, "event-archived").unwrap();
    add_resource(&root, ResourceKind::Job, "daily-reminder").unwrap();
    add_resource(&root, ResourceKind::Migration, "create-events").unwrap();
    add_resource(&root, ResourceKind::Rpc, "get-events").unwrap();
    add_resource(&root, ResourceKind::Page, "overview").unwrap();
    add_resource(&root, ResourceKind::Translation, "empty-state").unwrap();

    for relative in [
        "services/calendar-list-events-service.ts",
        "adapters/http/calendar-list-events-route.ts",
        "services/calendar-event-created-publisher.ts",
        "services/calendar-event-archived-handler-service.ts",
        "adapters/events/calendar-event-archived-handler.ts",
        "services/calendar-daily-reminder-job-service.ts",
        "adapters/jobs/calendar-daily-reminder-job.ts",
        "db/migrations/0001_calendar_create_events.sql",
        "db/policies/calendar_events.sql",
        "db/tests/calendar_events_policy.sql",
        "db/functions/calendar_get_events.sql",
        "db/tests/calendar_get_events_denial.sql",
        "frontend/pages/calendar-overview.jsx",
    ] {
        assert!(root.join(relative).is_file(), "missing {relative}");
    }

    let manifest = ModuleManifest::load(&root.join("belf.module.yaml")).unwrap();
    assert!(manifest.validate().is_valid());
    assert!(
        manifest
            .permissions
            .iter()
            .any(|item| item.id == "calendar.manage")
    );
    assert!(
        manifest
            .routes
            .iter()
            .any(|item| item.id == "calendar.list-events"
                && item.permission == "calendar.list-events"
                && item.authorization == ["organization", "module", "permission", "contract"])
    );
    assert!(
        manifest
            .events
            .publishes
            .iter()
            .any(|item| item.id == "calendar.event-created" && item.delivery == "after-commit")
    );
    assert!(
        manifest
            .events
            .subscribes
            .iter()
            .any(|item| item.id == "calendar.event-archived" && item.idempotent)
    );
    assert!(
        manifest
            .jobs
            .iter()
            .any(|item| item.id == "calendar.daily-reminder")
    );
    assert!(
        manifest
            .data
            .tables
            .iter()
            .any(|table| table == "calendar_events")
    );
    assert!(
        manifest
            .rpcs
            .iter()
            .any(|item| item.id == "calendar.get-events" && item.function == "calendar_get_events")
    );
    assert!(
        manifest
            .frontend
            .unwrap()
            .routes
            .iter()
            .any(|item| item.id == "calendar.overview")
    );

    let contract = ModuleContract::load(&root.join("contracts/module.contract.json")).unwrap();
    assert!(contract.validate().is_valid());
    assert!(contract.types.contains_key("EventCreatedPayload"));
    assert!(
        contract
            .events
            .iter()
            .any(|event| event.id == "calendar.event-created")
    );

    let ru: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join("frontend/i18n/ru.json")).unwrap())
            .unwrap();
    let en: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join("frontend/i18n/en.json")).unwrap())
            .unwrap();
    assert!(ru.get("empty-state").is_some());
    assert!(en.get("empty-state").is_some());
    assert!(ru.get("pages.overview").is_some());
    assert!(en.get("pages.overview").is_some());
}

#[test]
fn generated_route_service_is_framework_independent() {
    let temp = TestDirectory::new("service-boundary");
    let root = temp.scaffold("calendar", Preset::Fullstack);

    add_resource(&root, ResourceKind::Route, "list-events").unwrap();

    let service =
        fs::read_to_string(root.join("services/calendar-list-events-service.ts")).unwrap();
    let adapter =
        fs::read_to_string(root.join("adapters/http/calendar-list-events-route.ts")).unwrap();
    assert!(!service.to_ascii_lowercase().contains("express"));
    assert!(!service.contains("Request"));
    assert!(adapter.contains("organization"));
    assert!(adapter.contains("moduleEnabled"));
    assert!(adapter.contains("permission"));
    assert!(adapter.contains("contract"));
}

#[test]
fn duplicate_resource_is_refused_without_changing_the_manifest() {
    let temp = TestDirectory::new("duplicate");
    let root = temp.scaffold("calendar", Preset::Fullstack);
    add_resource(&root, ResourceKind::Permission, "manage").unwrap();
    let before = fs::read(root.join("belf.module.yaml")).unwrap();

    let error = add_resource(&root, ResourceKind::Permission, "manage").unwrap_err();

    assert!(error.to_string().contains("already exists"));
    assert_eq!(fs::read(root.join("belf.module.yaml")).unwrap(), before);
}

#[test]
fn unsafe_resource_name_is_rejected_before_any_write() {
    let temp = TestDirectory::new("unsafe");
    let root = temp.scaffold("calendar", Preset::Fullstack);
    let before = snapshot(&root);

    let error = add_resource(&root, ResourceKind::Route, "../admin").unwrap_err();

    assert!(error.to_string().contains("invalid resource name"));
    assert_eq!(snapshot(&root), before);
}

#[test]
fn adding_a_resource_never_overwrites_existing_user_owned_service_code() {
    let temp = TestDirectory::new("preserve-service");
    let root = temp.scaffold("calendar", Preset::Fullstack);
    let owned_path = root.join("services/calendar-service.ts");
    let owned_before = fs::read(&owned_path).unwrap();

    add_resource(&root, ResourceKind::Route, "list-events").unwrap();

    assert_eq!(fs::read(owned_path).unwrap(), owned_before);
}

#[test]
fn forward_only_migrations_receive_monotonic_module_owned_names() {
    let temp = TestDirectory::new("migrations");
    let root = temp.scaffold("calendar", Preset::Fullstack);

    add_resource(&root, ResourceKind::Migration, "create-events").unwrap();
    add_resource(&root, ResourceKind::Migration, "add-event-index").unwrap();

    assert!(
        root.join("db/migrations/0001_calendar_create_events.sql")
            .is_file()
    );
    assert!(
        root.join("db/migrations/0002_calendar_add_event_index.sql")
            .is_file()
    );
}

#[test]
fn native_csharp_resources_follow_the_same_manifest_and_service_boundaries() {
    let temp = TestDirectory::new("native");
    let root = temp.scaffold("proctoring", Preset::Native);

    add_resource(&root, ResourceKind::Job, "capture-snapshot").unwrap();

    assert!(
        root.join("services/proctoring-capture-snapshot-job-service.cs")
            .is_file()
    );
    assert!(
        root.join("adapters/jobs/proctoring-capture-snapshot-job.cs")
            .is_file()
    );
    assert!(
        ModuleManifest::load(&root.join("belf.module.yaml"))
            .unwrap()
            .validate()
            .is_valid()
    );
}

#[test]
fn handler_can_subscribe_to_an_event_from_a_declared_dependency() {
    let temp = TestDirectory::new("dependency-handler");
    let root = temp.scaffold("calendar", Preset::Fullstack);
    let manifest_path = root.join("belf.module.yaml");
    let mut manifest = ModuleManifest::load(&manifest_path).unwrap();
    manifest.depends_on.push(DependencyManifest {
        id: belf_sdk::ModuleId::parse("messaging").unwrap(),
        version: "^1.0.0".to_owned(),
    });
    fs::write(&manifest_path, serde_yaml::to_string(&manifest).unwrap()).unwrap();

    let result = add_resource(&root, ResourceKind::Handler, "messaging.message-created").unwrap();

    assert_eq!(result.logical_id, "messaging.message-created");
    assert!(
        root.join("adapters/events/calendar-messaging-message-created-handler.ts")
            .is_file()
    );
    let manifest = ModuleManifest::load(&manifest_path).unwrap();
    assert!(manifest.validate().is_valid());
    assert!(
        manifest
            .events
            .subscribes
            .iter()
            .any(|event| event.id == "messaging.message-created")
    );
}

#[test]
fn duplicate_generic_migration_name_is_refused() {
    let temp = TestDirectory::new("duplicate-migration");
    let root = temp.scaffold("calendar", Preset::Fullstack);
    add_resource(&root, ResourceKind::Migration, "add-event-index").unwrap();
    let before = snapshot(&root);

    let error = add_resource(&root, ResourceKind::Migration, "add-event-index").unwrap_err();

    assert!(error.to_string().contains("already exists"));
    assert_eq!(snapshot(&root), before);
}

fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn visit(root: &Path, current: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
        let mut entries = fs::read_dir(current)
            .unwrap()
            .map(|entry| entry.unwrap())
            .collect::<Vec<_>>();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            if path.is_dir() {
                visit(root, &path, files);
            } else {
                files.insert(
                    path.strip_prefix(root).unwrap().to_path_buf(),
                    fs::read(path).unwrap(),
                );
            }
        }
    }

    let mut files = BTreeMap::new();
    visit(root, root, &mut files);
    files
}
