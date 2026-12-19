use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use belf_sdk::contract::{ContractField, ContractType};
use belf_sdk::manifest::PersonalDataManifest;
use belf_sdk::{
    ModuleContract, ModuleManifest, Preset, ResourceKind, ScaffoldOptions, ValidationLevel,
    add_resource, generate_bindings, scaffold_module, validate_module,
};

static TEMP_SEQUENCE: AtomicUsize = AtomicUsize::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new(label: &str) -> Self {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "belf-sdk-validation-{label}-{}-{sequence}",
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
            destination: self.0.clone(),
            in_place: false,
        })
        .unwrap()
        .root;
        add_resource(&root, ResourceKind::Route, "list-events").unwrap();
        add_resource(&root, ResourceKind::Event, "event-created").unwrap();
        add_resource(&root, ResourceKind::Handler, "event-archived").unwrap();
        add_resource(&root, ResourceKind::Job, "daily-reminder").unwrap();
        add_resource(&root, ResourceKind::Migration, "create-events").unwrap();
        add_resource(&root, ResourceKind::Rpc, "get-events").unwrap();
        add_resource(&root, ResourceKind::Page, "overview").unwrap();
        write_required_tests(&root);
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
fn a_complete_generated_module_passes_strict_architecture_checks() {
    let temp = TestDirectory::new("valid");
    let root = temp.strict_module();

    let report = validate_module(&root, ValidationLevel::Check);

    assert!(report.is_valid(), "{:#?}", report.diagnostics);
}

#[test]
fn rejects_non_contract_and_undeclared_cross_module_imports() {
    let temp = TestDirectory::new("imports");
    let root = temp.strict_module();
    copy_fixture(
        "imports/non-contract.ts",
        &root.join("services/non-contract.ts"),
    );
    copy_fixture(
        "imports/undeclared-contract.ts",
        &root.join("services/undeclared-contract.ts"),
    );

    let report = validate_module(&root, ValidationLevel::Check);

    assert!(report.has_code("BELF-IMPORT-NON-CONTRACT"));
    assert!(report.has_code("BELF-IMPORT-UNDECLARED-DEPENDENCY"));
}

#[test]
fn rejects_cross_module_sql_joins_and_foreign_keys() {
    let temp = TestDirectory::new("sql");
    let root = temp.strict_module();
    copy_fixture(
        "sql/cross-module.sql",
        &root.join("db/functions/calendar_cross_module.sql"),
    );

    let report = validate_module(&root, ValidationLevel::Check);

    assert!(report.has_code("BELF-SQL-CROSS-MODULE-JOIN"));
    assert!(report.has_code("BELF-SQL-CROSS-MODULE-FOREIGN-KEY"));
}

#[test]
fn authorization_order_is_organization_module_permission_contract() {
    let temp = TestDirectory::new("authorization");
    let root = temp.strict_module();
    let path = root.join("belf.module.yaml");
    let mut manifest = ModuleManifest::load(&path).unwrap();
    manifest.routes[0].authorization.swap(0, 2);
    fs::write(path, serde_yaml::to_string(&manifest).unwrap()).unwrap();

    let report = validate_module(&root, ValidationLevel::Check);

    assert!(report.has_code("BELF-AUTHORIZATION-ORDER"));
}

#[test]
fn event_payloads_are_id_only_and_idempotency_is_required() {
    let temp = TestDirectory::new("events");
    let root = temp.strict_module();
    let path = root.join("contracts/module.contract.json");
    let mut contract = ModuleContract::load(&path).unwrap();
    contract
        .types
        .get_mut("EventCreatedPayload")
        .unwrap()
        .fields
        .insert(
            "title".to_owned(),
            ContractField {
                raw_kind: "string".to_owned(),
                kind: ContractType::String,
                required: true,
                items: None,
                reference: None,
            },
        );
    contract.events[0].idempotency = "optional".to_owned();
    fs::write(path, serde_json::to_string_pretty(&contract).unwrap()).unwrap();

    let report = validate_module(&root, ValidationLevel::Check);

    assert!(report.has_code("BELF-CONTRACT-EVENT-ID-ONLY"));
    assert!(report.has_code("BELF-CONTRACT-EVENT-IDEMPOTENCY"));
}

#[test]
fn rpc_and_policy_tests_cover_all_three_denial_cases() {
    let temp = TestDirectory::new("denial-tests");
    let root = temp.strict_module();
    copy_fixture(
        "tests/missing-denial.sql",
        &root.join("db/tests/calendar_get_events_denial.sql"),
    );

    let report = validate_module(&root, ValidationLevel::Check);

    assert!(report.has_code("BELF-TEST-DENIAL-COVERAGE"));
}

#[test]
fn declared_personal_data_requires_export_and_deletion_hooks() {
    let temp = TestDirectory::new("pii");
    let root = temp.strict_module();
    let path = root.join("belf.module.yaml");
    let mut manifest = ModuleManifest::load(&path).unwrap();
    manifest.personal_data.push(PersonalDataManifest {
        category: "employee-activity".to_owned(),
        fields: vec!["employeeId".to_owned()],
        exportable: true,
        erasable: true,
    });
    fs::write(path, serde_yaml::to_string(&manifest).unwrap()).unwrap();

    let report = validate_module(&root, ValidationLevel::Check);

    assert!(report.has_code("BELF-PII-HOOKS"));
}

#[test]
fn frontend_network_calls_must_go_through_the_host_api_capability() {
    let temp = TestDirectory::new("frontend-network");
    let root = temp.strict_module();
    copy_fixture(
        "frontend/direct-network.jsx",
        &root.join("frontend/pages/calendar-broken.jsx"),
    );

    let report = validate_module(&root, ValidationLevel::Check);

    assert!(report.has_code("BELF-FRONTEND-DIRECT-NETWORK"));
}

#[test]
fn russian_and_english_translation_keys_must_match() {
    let temp = TestDirectory::new("translations");
    let root = temp.strict_module();
    let path = root.join("frontend/i18n/ru.json");
    let mut translations: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    translations.insert("only-in-ru".to_owned(), serde_json::json!("Только RU"));
    fs::write(path, serde_json::to_string_pretty(&translations).unwrap()).unwrap();

    let report = validate_module(&root, ValidationLevel::Check);

    assert!(report.has_code("BELF-FRONTEND-TRANSLATION-PARITY"));
}

#[test]
fn css_classes_must_use_the_module_namespace() {
    let temp = TestDirectory::new("css");
    let root = temp.strict_module();
    copy_fixture("frontend/bad.css", &root.join("frontend/styles/bad.css"));

    let report = validate_module(&root, ValidationLevel::Check);

    assert!(report.has_code("BELF-FRONTEND-CSS-NAMESPACE"));
}

#[test]
fn module_documentation_uses_the_uniform_required_sections() {
    let temp = TestDirectory::new("docs");
    let root = temp.strict_module();
    copy_fixture("docs/MODULE.md", &root.join("docs/MODULE.md"));

    let report = validate_module(&root, ValidationLevel::Check);

    assert!(report.has_code("BELF-DOCS-SECTIONS"));
}

#[test]
fn every_active_layer_requires_its_test_file() {
    let temp = TestDirectory::new("layer-tests");
    let root = temp.strict_module();
    fs::remove_file(root.join("tests/events/calendar-events.test.ts")).unwrap();

    let report = validate_module(&root, ValidationLevel::Check);

    assert!(report.has_code("BELF-TEST-LAYER-MISSING"));
}

#[test]
fn generated_binding_edits_are_detected_by_content_hash() {
    let temp = TestDirectory::new("generated-hash");
    let root = temp.strict_module();
    let path = root.join("contracts/generated/contracts.ts");
    let mut contents = fs::read_to_string(&path).unwrap();
    contents.push_str("export const manualEdit = true;\n");
    fs::write(path, contents).unwrap();

    let report = validate_module(&root, ValidationLevel::Check);

    assert!(report.has_code("BELF-GENERATED-HASH"));
}

#[test]
fn generated_binding_inventory_cannot_hide_missing_bindings() {
    let temp = TestDirectory::new("generated-inventory");
    let root = temp.strict_module();
    let metadata_path = root.join("contracts/generated/generation.json");
    let mut metadata: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&metadata_path).unwrap()).unwrap();
    metadata["files"] = serde_json::json!({});
    fs::write(
        &metadata_path,
        serde_json::to_string_pretty(&metadata).unwrap(),
    )
    .unwrap();
    for file in [
        "contracts.ts",
        "Contracts.cs",
        "contracts.rs",
        "contracts.go",
    ] {
        fs::remove_file(root.join("contracts/generated").join(file)).unwrap();
    }

    let report = validate_module(&root, ValidationLevel::Check);

    assert!(report.has_code("BELF-GENERATED-MISSING"));
}

#[test]
fn isolation_checks_cover_relative_and_generated_cross_language_imports() {
    let temp = TestDirectory::new("cross-language-imports");
    let root = temp.strict_module();
    fs::write(
        root.join("services/cross-module.ts"),
        "import x from '../../../messaging/services/x.js';\nvoid x;\n",
    )
    .unwrap();
    fs::write(
        root.join("services/cross-module.cs"),
        "using Foreign = Belf.Modules.Messaging.Services;\n",
    )
    .unwrap();
    fs::write(
        root.join("services/cross-module.rs"),
        "use belf_messaging_services::MessageService;\n",
    )
    .unwrap();
    fs::write(
        root.join("services/cross-module.go"),
        "package calendar\nimport _ \"github.com/BELF-uz/belf-modules/messaging/services\"\n",
    )
    .unwrap();

    let report = validate_module(&root, ValidationLevel::Check);

    assert!(report.has_code("BELF-IMPORT-NON-CONTRACT"));
    assert!(report.has_code("BELF-IMPORT-UNDECLARED-DEPENDENCY"));
}

#[test]
fn sql_checks_cover_quoted_relations_core_only_foreign_keys_and_exact_migration_names() {
    let temp = TestDirectory::new("sql-edge-cases");
    let root = temp.strict_module();
    fs::write(
        root.join("db/functions/calendar_quoted_relations.sql"),
        r#"select * from public.calendar_events e join "public"."messaging_threads" m on true;
create table public.calendar_links (
  event_id uuid references "public"."calendar_events"(id)
);
security invoker;
revoke all on function public.calendar_quoted_relations() from public;
"#,
    )
    .unwrap();
    fs::rename(
        root.join("db/migrations/0001_calendar_create_events.sql"),
        root.join("db/migrations/0001_other_calendar_create_events.sql"),
    )
    .unwrap();

    let report = validate_module(&root, ValidationLevel::Check);

    assert!(report.has_code("BELF-SQL-CROSS-MODULE-JOIN"));
    assert!(report.has_code("BELF-SQL-CROSS-MODULE-FOREIGN-KEY"));
    assert!(report.has_code("BELF-MIGRATION-NAMESPACE"));
}

#[test]
fn reverse_or_destructive_migrations_are_rejected() {
    let temp = TestDirectory::new("forward-only");
    let root = temp.strict_module();
    let path = root.join("db/migrations/0001_calendar_create_events.sql");
    let mut contents = fs::read_to_string(&path).unwrap();
    contents.push_str("drop table public.calendar_events;\n");
    fs::write(path, contents).unwrap();

    let report = validate_module(&root, ValidationLevel::Check);

    assert!(report.has_code("BELF-MIGRATION-FORWARD-ONLY"));
}

#[cfg(unix)]
#[test]
fn symlinks_inside_modules_are_rejected() {
    use std::os::unix::fs::symlink;

    let temp = TestDirectory::new("symlink");
    let root = temp.strict_module();
    symlink("/etc/passwd", root.join("services/calendar-secret.ts")).unwrap();

    let report = validate_module(&root, ValidationLevel::Check);

    assert!(report.has_code("BELF-FS-SYMLINK"));
}

fn write_required_tests(root: &Path) {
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
            format!(
                "import assert from \"node:assert/strict\";\nimport test from \"node:test\";\ntest(\"{layer} boundary\", () => assert.equal(true, true));\n"
            ),
        )
        .unwrap();
    }
}

fn copy_fixture(relative: &str, destination: &Path) {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/invalid")
        .join(relative);
    fs::copy(source, destination).unwrap();
}
