use std::sync::LazyLock;

use regex::Regex;

use super::codegen::{camel, header, pascal, sorted_commands, sorted_dependencies, sorted_events};
use super::{
    Binding, ImportReference, LanguagePack, ResourceFiles, ResourceNames, ResourceTemplates,
    RuntimeTarget, SourceFile, Tool, kebab_stem,
};
use crate::contract::{ContractField, ContractType, ModuleContract};
use crate::manifest::ModuleManifest;
use crate::templates::TemplateAsset;

pub(super) static PACK: LanguagePack = LanguagePack {
    id: "typescript",
    source_extensions: &["ts", "tsx", "js", "jsx", "mjs", "cjs"],
    entrypoint_extensions: &["ts", "js"],
    build_cache_directories: &["node_modules"],
    test_file_suffixes: &[],
    toolchain: &[
        Tool {
            name: "node",
            version_arguments: &["--version"],
            windows_alternatives: &[],
        },
        Tool {
            name: "npm",
            version_arguments: &["--version"],
            windows_alternatives: &[],
        },
    ],
    binding: Some(Binding {
        file_name: "contracts.ts",
        generate,
    }),
    scan_imports: Some(scan_imports),
    runtimes: &[RuntimeTarget {
        kind: "node",
        entrypoint: "runtime/index.js",
        executable_entrypoint: false,
        test_commands: &["npm test"],
        service: TemplateAsset {
            path: "services/{{module_id}}-service.ts",
            contents: include_str!(
                "../../../../templates/fullstack-typescript/services/module-service.ts.tmpl"
            ),
        },
        http_adapter: Some(TemplateAsset {
            path: "adapters/http/{{module_id}}-http.ts",
            contents: include_str!(
                "../../../../templates/fullstack-typescript/adapters/http/module-http.ts.tmpl"
            ),
        }),
        project: &[
            TemplateAsset {
                path: "package.json",
                contents: include_str!(
                    "../../../../templates/fullstack-typescript/package.json.tmpl"
                ),
            },
            TemplateAsset {
                path: "tsconfig.json",
                contents: include_str!(
                    "../../../../templates/fullstack-typescript/tsconfig.json.tmpl"
                ),
            },
            TemplateAsset {
                path: "runtime/index.js",
                contents: include_str!(
                    "../../../../templates/fullstack-typescript/runtime/index.js.tmpl"
                ),
            },
            TemplateAsset {
                path: "tests/integration/runtime.test.js",
                contents: include_str!(
                    "../../../../templates/fullstack-typescript/tests/integration/runtime.test.js.tmpl"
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
    }],
};

fn scan_imports(source: &str, _modules: &[&str]) -> Vec<ImportReference> {
    static IMPORT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"@belf-module/(?P<module>[a-z][a-z0-9]*(?:-[a-z0-9]+)*)/(?P<path>[A-Za-z0-9_./-]+)"#,
        )
        .expect("TypeScript module import regex is valid")
    });
    IMPORT
        .captures_iter(source)
        .map(|captures| ImportReference {
            owner: captures["module"].to_owned(),
            path: captures["path"].trim_end_matches(".js").to_owned(),
        })
        .collect()
}

fn route(names: &ResourceNames<'_>) -> ResourceFiles {
    let ResourceNames {
        module_id,
        name,
        type_name,
        ..
    } = names;
    vec![
        SourceFile {
            path: format!("services/{module_id}-{name}-service.ts"),
            contents: format!(
                "import type {{ {type_name}Input, {type_name}Result }} from \"../contracts/generated/contracts.js\";\n\nexport async function execute{type_name}(input: {type_name}Input): Promise<{type_name}Result> {{\n  void input;\n  return {{ entityIds: [] }};\n}}\n"
            ),
        },
        SourceFile {
            path: format!("adapters/http/{module_id}-{name}-route.ts"),
            contents: format!(
                "import type {{ {type_name}Input, {type_name}Result }} from \"../../contracts/generated/contracts.js\";\nimport {{ execute{type_name} }} from \"../../services/{module_id}-{name}-service.js\";\n\nexport interface {type_name}RouteContext {{\n  organizationId: string;\n  actorId: string;\n}}\n\nexport interface {type_name}RouteGuards {{\n  organization(request: unknown): Promise<{type_name}RouteContext>;\n  moduleEnabled(organizationId: string, moduleId: string): Promise<void>;\n  permission(organizationId: string, actorId: string, permission: string): Promise<void>;\n  contract(request: unknown, contractName: string): {type_name}Input;\n}}\n\nexport function create{type_name}Route(guards: {type_name}RouteGuards) {{\n  return async function {name_camel}Route(request: unknown): Promise<{type_name}Result> {{\n    const context = await guards.organization(request);\n    await guards.moduleEnabled(context.organizationId, \"{module_id}\");\n    await guards.permission(context.organizationId, context.actorId, \"{module_id}.{name}\");\n    const validated = guards.contract(request, \"{type_name}Input\");\n    const input: {type_name}Input = {{\n      ...validated,\n      organizationId: context.organizationId,\n    }};\n    return execute{type_name}(input);\n  }};\n}}\n",
                name_camel = camel(name)
            ),
        },
    ]
    .into()
}

fn event(names: &ResourceNames<'_>) -> ResourceFiles {
    let ResourceNames {
        module_id,
        name,
        type_name,
        ..
    } = names;
    vec![SourceFile {
        path: format!("services/{module_id}-{name}-publisher.ts"),
        contents: format!(
            "export interface EventOutbox {{\n  publishAfterCommit(event: {{ id: string; name: string; payload: {{ entityId: string }}; idempotencyKey: string }}): Promise<void>;\n}}\n\nexport async function publish{type_name}(outbox: EventOutbox, eventId: string, entityId: string) {{\n  await outbox.publishAfterCommit({{ id: eventId, name: \"{module_id}.{name}\", payload: {{ entityId }}, idempotencyKey: eventId }});\n}}\n"
        ),
    }]
    .into()
}

fn handler(names: &ResourceNames<'_>) -> ResourceFiles {
    let ResourceNames {
        module_id,
        name,
        type_name,
        ..
    } = names;
    vec![
        SourceFile {
            path: format!("services/{module_id}-{name}-handler-service.ts"),
            contents: format!(
                "export interface ProcessedEventStore {{\n  claim(idempotencyKey: string): Promise<boolean>;\n}}\n\nexport async function handle{type_name}(store: ProcessedEventStore, idempotencyKey: string, entityId: string) {{\n  if (!(await store.claim(idempotencyKey))) return {{ duplicate: true }};\n  return {{ duplicate: false, entityId }};\n}}\n"
            ),
        },
        SourceFile {
            path: format!("adapters/events/{module_id}-{name}-handler.ts"),
            contents: format!(
                "export {{ handle{type_name} }} from \"../../services/{module_id}-{name}-handler-service.js\";\n"
            ),
        },
    ]
    .into()
}

fn job(names: &ResourceNames<'_>) -> ResourceFiles {
    let ResourceNames {
        module_id,
        name,
        type_name,
        ..
    } = names;
    vec![
        SourceFile {
            path: format!("services/{module_id}-{name}-job-service.ts"),
            contents: format!(
                "export async function run{type_name}Job(organizationId: string) {{\n  return {{ moduleId: \"{module_id}\", organizationId }};\n}}\n"
            ),
        },
        SourceFile {
            path: format!("adapters/jobs/{module_id}-{name}-job.ts"),
            contents: format!(
                "export {{ run{type_name}Job }} from \"../../services/{module_id}-{name}-job-service.js\";\n"
            ),
        },
    ]
    .into()
}

fn generate(manifest: &ModuleManifest, contract: &ModuleContract, source_hash: &str) -> String {
    let mut output = header(source_hash);
    let dependencies = sorted_dependencies(manifest);
    for dependency in &dependencies {
        output.push_str(&format!(
            "import type * as {}Contracts from \"@belf-module/{}/contracts\";\n",
            pascal(dependency),
            dependency
        ));
    }
    if !dependencies.is_empty() {
        output.push('\n');
    }
    output.push_str(&format!(
        "export const MODULE_ID = \"{}\" as const;\n\n",
        contract.module_id
    ));
    for (name, definition) in &contract.types {
        output.push_str(&format!("export interface {name} {{\n"));
        for (field_name, field) in &definition.fields {
            let optional = if field.required { "" } else { "?" };
            output.push_str(&format!(
                "  {field_name}{optional}: {};\n",
                field_type(field)
            ));
        }
        output.push_str("}\n\n");
    }
    output.push_str("export const COMMANDS = {\n");
    for command in sorted_commands(contract) {
        output.push_str(&format!(
            "  \"{}\": {{ input: \"{}\", output: \"{}\" }},\n",
            command.id, command.input, command.output
        ));
    }
    output.push_str("} as const;\n\nexport const EVENTS = {\n");
    for event in sorted_events(contract) {
        output.push_str(&format!("  \"{}\": \"{}\",\n", event.id, event.payload));
    }
    output.push_str("} as const;\n");
    output
}

fn field_type(field: &ContractField) -> String {
    match field.kind {
        ContractType::Id | ContractType::String | ContractType::Timestamp | ContractType::Bytes => {
            "string".to_owned()
        }
        ContractType::Boolean => "boolean".to_owned(),
        ContractType::Integer | ContractType::Number => "number".to_owned(),
        ContractType::Json => "unknown".to_owned(),
        ContractType::Reference => field
            .reference
            .clone()
            .unwrap_or_else(|| "never".to_owned()),
        ContractType::Array => format!(
            "{}[]",
            named_type(field.items.as_deref().unwrap_or("never"))
        ),
        ContractType::Unsupported => "never".to_owned(),
    }
}

fn named_type(value: &str) -> String {
    match ContractType::parse(value) {
        ContractType::Id | ContractType::String | ContractType::Timestamp | ContractType::Bytes => {
            "string".to_owned()
        }
        ContractType::Boolean => "boolean".to_owned(),
        ContractType::Integer | ContractType::Number => "number".to_owned(),
        ContractType::Json => "unknown".to_owned(),
        _ => value.to_owned(),
    }
}
