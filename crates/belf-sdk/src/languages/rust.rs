use std::sync::LazyLock;

use regex::Regex;

use super::codegen::{
    header, screaming_snake, snake, sorted_commands, sorted_dependencies, sorted_events,
    split_identifier,
};
use super::{
    Binding, ImportReference, LanguagePack, ResourceFiles, ResourceNames, ResourceTemplates,
    RuntimeTarget, SourceFile, Tool, kebab_stem,
};
use crate::contract::{ContractField, ContractType, ModuleContract};
use crate::manifest::ModuleManifest;
use crate::templates::TemplateAsset;

pub(super) static PACK: LanguagePack = LanguagePack {
    id: "rust",
    source_extensions: &["rs"],
    entrypoint_extensions: &["rs"],
    build_cache_directories: &["target"],
    test_file_suffixes: &["_test.rs"],
    toolchain: &[
        Tool {
            name: "cargo",
            version_arguments: &["--version"],
            windows_alternatives: &[],
        },
        Tool {
            name: "rustc",
            version_arguments: &["--version"],
            windows_alternatives: &[],
        },
    ],
    binding: Some(Binding {
        file_name: "contracts.rs",
        generate,
    }),
    scan_imports: Some(scan_imports),
    runtimes: &[
        RuntimeTarget {
            kind: "native",
            entrypoint: "bin/{{module_id}}",
            executable_entrypoint: true,
            test_commands: &[
                "cargo test --quiet",
                "cargo run --quiet -- --self-test",
                "cargo install --path . --root . --no-track --force --quiet",
            ],
            service: TemplateAsset {
                path: "services/{{module_id}}-service.rs",
                contents: include_str!(
                    "../../../../templates/native-rust/services/module-service.rs.tmpl"
                ),
            },
            http_adapter: None,
            project: &[
                TemplateAsset {
                    path: "Cargo.toml",
                    contents: include_str!("../../../../templates/native-rust/Cargo.toml.tmpl"),
                },
                TemplateAsset {
                    path: "runtime/lib.rs",
                    contents: include_str!("../../../../templates/native-rust/runtime/lib.rs.tmpl"),
                },
                TemplateAsset {
                    path: "runtime/protocol.rs",
                    contents: include_str!(
                        "../../../../templates/native-rust/runtime/protocol.rs.tmpl"
                    ),
                },
                TemplateAsset {
                    path: "runtime/main.rs",
                    contents: include_str!(
                        "../../../../templates/native-rust/runtime/main.rs.tmpl"
                    ),
                },
                TemplateAsset {
                    path: "tests/integration/main.rs",
                    contents: include_str!(
                        "../../../../templates/native-rust/tests/integration/main.rs.tmpl"
                    ),
                },
                TemplateAsset {
                    path: "tests/integration/runtime_test.rs",
                    contents: include_str!(
                        "../../../../templates/native-rust/tests/integration/runtime_test.rs.tmpl"
                    ),
                },
            ],
            resources: Some(ResourceTemplates {
                file_stem: kebab_stem,
                route,
                event,
                handler,
                job,
            }),
        },
        // The host-to-WASM interface is not defined yet, so a WASM module is a
        // minimal shell that `belf module add` does not extend.
        RuntimeTarget {
            kind: "wasm",
            entrypoint: "dist/{{module_id}}.wasm",
            executable_entrypoint: false,
            test_commands: &["cargo test"],
            service: TemplateAsset {
                path: "services/{{module_id}}-service.rs",
                contents: "pub const MODULE_ID: &str = \"{{module_id}}\";\n",
            },
            http_adapter: None,
            project: &[],
            resources: None,
        },
    ],
};

/// The crate root that declares every module source file.
const CRATE_ROOT: &str = "runtime/lib.rs";

/// Declares a source file in the crate root as module `name`.
fn register(path: &str, name: &str) -> SourceFile {
    SourceFile {
        path: CRATE_ROOT.to_owned(),
        contents: format!("\n#[path = \"../{path}\"]\npub mod {name};\n"),
    }
}

/// Declares the generated contract binding; registering it twice is harmless.
fn register_contracts() -> SourceFile {
    register("contracts/generated/contracts.rs", "contracts")
}

fn route(names: &ResourceNames<'_>) -> ResourceFiles {
    let ResourceNames {
        module_id,
        name,
        type_name,
        ..
    } = names;
    let rust_name = snake(name);
    let service = format!("services/{module_id}-{name}-service.rs");
    let adapter = format!("adapters/http/{module_id}-{name}-route.rs");
    ResourceFiles {
        register: vec![
            register_contracts(),
            register(&service, &format!("{rust_name}_service")),
            register(&adapter, &format!("{rust_name}_route")),
        ],
        create: vec![
            SourceFile {
                path: service,
                contents: format!(
                    "use crate::contracts::{{{type_name}Input, {type_name}Result}};\n\n/// Runs the `{module_id}.{name}` command.\npub fn execute(input: {type_name}Input) -> {type_name}Result {{\n    let _ = input;\n    {type_name}Result {{\n        entity_ids: Vec::new(),\n    }}\n}}\n"
                ),
            },
            SourceFile {
                path: adapter,
                contents: format!(
                    "use crate::contracts::{{{type_name}Input, {type_name}Result}};\nuse crate::{rust_name}_service;\n\n/// The authenticated caller of the route.\npub struct RouteContext {{\n    pub organization_id: String,\n    pub actor_id: String,\n}}\n\n/// Host checks, run in the required order: organization, module,\n/// permission, contract.\npub trait RouteGuards {{\n    type Request;\n    type Error;\n\n    fn organization(&self, request: &Self::Request) -> Result<RouteContext, Self::Error>;\n    fn module_enabled(&self, organization_id: &str, module_id: &str) -> Result<(), Self::Error>;\n    fn permission(\n        &self,\n        organization_id: &str,\n        actor_id: &str,\n        permission: &str,\n    ) -> Result<(), Self::Error>;\n    fn contract(\n        &self,\n        request: &Self::Request,\n        contract_name: &str,\n    ) -> Result<{type_name}Input, Self::Error>;\n}}\n\n/// Handles one `{module_id}.{name}` request.\npub fn invoke<G: RouteGuards>(guards: &G, request: &G::Request) -> Result<{type_name}Result, G::Error> {{\n    let context = guards.organization(request)?;\n    guards.module_enabled(&context.organization_id, \"{module_id}\")?;\n    guards.permission(\n        &context.organization_id,\n        &context.actor_id,\n        \"{module_id}.{name}\",\n    )?;\n    let mut input = guards.contract(request, \"{type_name}Input\")?;\n    input.organization_id = context.organization_id;\n    Ok({rust_name}_service::execute(input))\n}}\n"
                ),
            },
        ],
    }
}

fn event(names: &ResourceNames<'_>) -> ResourceFiles {
    let ResourceNames {
        module_id, name, ..
    } = names;
    let publisher = format!("services/{module_id}-{name}-publisher.rs");
    ResourceFiles {
        register: vec![register(&publisher, &format!("{}_publisher", snake(name)))],
        create: vec![SourceFile {
            path: publisher,
            contents: format!(
                "/// The event name.\npub const NAME: &str = \"{module_id}.{name}\";\n\n/// One `{module_id}.{name}` event. Its payload carries only the entity ID.\n#[derive(Clone, Debug, Eq, PartialEq)]\npub struct Event {{\n    pub id: String,\n    pub name: &'static str,\n    pub entity_id: String,\n    pub idempotency_key: String,\n}}\n\n/// Stores events and delivers them after the transaction commits.\npub trait EventOutbox {{\n    type Error;\n\n    fn publish_after_commit(&self, event: Event) -> Result<(), Self::Error>;\n}}\n\n/// Records the event in the outbox.\npub fn publish<O: EventOutbox>(outbox: &O, event_id: &str, entity_id: &str) -> Result<(), O::Error> {{\n    outbox.publish_after_commit(Event {{\n        id: event_id.to_owned(),\n        name: NAME,\n        entity_id: entity_id.to_owned(),\n        idempotency_key: event_id.to_owned(),\n    }})\n}}\n"
            ),
        }],
    }
}

fn handler(names: &ResourceNames<'_>) -> ResourceFiles {
    let ResourceNames {
        module_id, name, ..
    } = names;
    let rust_name = snake(name);
    let service = format!("services/{module_id}-{name}-handler-service.rs");
    let adapter = format!("adapters/events/{module_id}-{name}-handler.rs");
    ResourceFiles {
        register: vec![
            register(&service, &format!("{rust_name}_handler_service")),
            register(&adapter, &format!("{rust_name}_handler")),
        ],
        create: vec![
            SourceFile {
                path: service,
                contents: "/// Remembers which deliveries were already handled.\npub trait ProcessedEventStore {\n    type Error;\n\n    /// Records the idempotency key; returns `false` if it was already claimed.\n    fn claim(&self, idempotency_key: &str) -> Result<bool, Self::Error>;\n}\n\n/// The outcome of handling one delivery.\n#[derive(Clone, Debug, Eq, PartialEq)]\npub struct HandlerResult {\n    pub duplicate: bool,\n    pub entity_id: String,\n}\n\n/// Handles one delivery, at most once per idempotency key.\npub fn handle<S: ProcessedEventStore>(\n    store: &S,\n    idempotency_key: &str,\n    entity_id: &str,\n) -> Result<HandlerResult, S::Error> {\n    let duplicate = !store.claim(idempotency_key)?;\n    Ok(HandlerResult {\n        duplicate,\n        entity_id: entity_id.to_owned(),\n    })\n}\n".to_owned(),
            },
            SourceFile {
                path: adapter,
                contents: format!(
                    "pub use crate::{rust_name}_handler_service::{{HandlerResult, ProcessedEventStore, handle}};\n"
                ),
            },
        ],
    }
}

fn job(names: &ResourceNames<'_>) -> ResourceFiles {
    let ResourceNames {
        module_id, name, ..
    } = names;
    let rust_name = snake(name);
    let service = format!("services/{module_id}-{name}-job-service.rs");
    let adapter = format!("adapters/jobs/{module_id}-{name}-job.rs");
    ResourceFiles {
        register: vec![
            register(&service, &format!("{rust_name}_job_service")),
            register(&adapter, &format!("{rust_name}_job")),
        ],
        create: vec![
            SourceFile {
                path: service,
                contents: format!(
                    "/// The outcome of one scheduled run.\n#[derive(Clone, Debug, Eq, PartialEq)]\npub struct JobResult {{\n    pub module_id: &'static str,\n    pub organization_id: String,\n}}\n\n/// Runs the scheduled job for one organization.\npub fn run(organization_id: &str) -> JobResult {{\n    JobResult {{\n        module_id: \"{module_id}\",\n        organization_id: organization_id.to_owned(),\n    }}\n}}\n"
                ),
            },
            SourceFile {
                path: adapter,
                contents: format!("pub use crate::{rust_name}_job_service::{{JobResult, run}};\n"),
            },
        ],
    }
}

/// Rust names a module's crate `belf_<module>_<part>`, with `-` written as `_`.
fn scan_imports(source: &str, _modules: &[&str]) -> Vec<ImportReference> {
    static CRATE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"\bbelf_(?P<module>[a-z][a-z0-9_]*?)_(?P<path>contracts|services|adapters|frontend|db)\b",
        )
        .expect("Rust module import regex is valid")
    });
    CRATE
        .captures_iter(source)
        .map(|captures| ImportReference {
            owner: captures["module"].replace('_', "-"),
            path: captures["path"].to_owned(),
        })
        .collect()
}

fn generate(manifest: &ModuleManifest, contract: &ModuleContract, source_hash: &str) -> String {
    let mut output = header(source_hash);
    for dependency in sorted_dependencies(manifest) {
        output.push_str(&format!(
            "pub use belf_{}_contracts as {}_contracts;\n",
            snake(&dependency),
            snake(&dependency)
        ));
    }
    if !manifest.depends_on.is_empty() {
        output.push('\n');
    }
    output.push_str(&format!(
        "use serde::{{Deserialize, Serialize}};\n\npub const MODULE_ID: &str = \"{}\";\n\n",
        contract.module_id
    ));
    for (name, definition) in &contract.types {
        output.push_str("#[derive(Clone, Debug, Deserialize, Serialize)]\n");
        output.push_str(&format!("pub struct {name} {{\n"));
        for (field_name, field) in &definition.fields {
            output.push_str(&format!(
                "    #[serde(rename = \"{field_name}\")]\n    pub {}: {},\n",
                identifier(field_name),
                field_type(field)
            ));
        }
        output.push_str("}\n\n");
    }
    output.push_str("pub mod commands {\n");
    for command in sorted_commands(contract) {
        output.push_str(&format!(
            "    pub const {}: &str = \"{}\";\n",
            screaming_snake(&command.id),
            command.id
        ));
    }
    output.push_str("}\n\npub mod events {\n");
    for event in sorted_events(contract) {
        output.push_str(&format!(
            "    pub const {}: &str = \"{}\";\n",
            screaming_snake(&event.id),
            event.id
        ));
    }
    output.push_str("}\n");
    output
}

fn field_type(field: &ContractField) -> String {
    let base = match field.kind {
        ContractType::Id | ContractType::String | ContractType::Timestamp | ContractType::Bytes => {
            "String".to_owned()
        }
        ContractType::Boolean => "bool".to_owned(),
        ContractType::Integer => "i64".to_owned(),
        ContractType::Number => "f64".to_owned(),
        ContractType::Json => "serde_json::Value".to_owned(),
        ContractType::Reference => field.reference.clone().unwrap_or_else(|| "()".to_owned()),
        ContractType::Array => format!(
            "Vec<{}>",
            named_type(field.items.as_deref().unwrap_or("()"))
        ),
        ContractType::Unsupported => "()".to_owned(),
    };
    if field.required {
        base
    } else {
        format!("Option<{base}>")
    }
}

fn named_type(value: &str) -> String {
    match ContractType::parse(value) {
        ContractType::Id | ContractType::String | ContractType::Timestamp | ContractType::Bytes => {
            "String".to_owned()
        }
        ContractType::Boolean => "bool".to_owned(),
        ContractType::Integer => "i64".to_owned(),
        ContractType::Number => "f64".to_owned(),
        ContractType::Json => "serde_json::Value".to_owned(),
        _ => value.to_owned(),
    }
}

fn identifier(value: &str) -> String {
    let identifier = split_identifier(value).join("_").to_ascii_lowercase();
    if matches!(
        identifier.as_str(),
        "as" | "break"
            | "const"
            | "continue"
            | "crate"
            | "else"
            | "enum"
            | "extern"
            | "false"
            | "fn"
            | "for"
            | "if"
            | "impl"
            | "in"
            | "let"
            | "loop"
            | "match"
            | "mod"
            | "move"
            | "mut"
            | "pub"
            | "ref"
            | "return"
            | "self"
            | "Self"
            | "static"
            | "struct"
            | "super"
            | "trait"
            | "true"
            | "type"
            | "unsafe"
            | "use"
            | "where"
            | "while"
            | "async"
            | "await"
            | "dyn"
    ) {
        format!("r#{identifier}")
    } else {
        identifier
    }
}
