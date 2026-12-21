use std::sync::LazyLock;

use regex::Regex;

use super::codegen::{
    header, pascal_identifier, snake, sorted_commands, sorted_dependencies, sorted_events,
};
use super::{
    Binding, ImportReference, LanguagePack, ResourceFiles, ResourceNames, ResourceTemplates,
    RuntimeTarget, SourceFile, Tool, kebab_stem,
};
use crate::contract::{ContractField, ContractType, ModuleContract};
use crate::manifest::ModuleManifest;
use crate::templates::TemplateAsset;

pub(super) static PACK: LanguagePack = LanguagePack {
    id: "go",
    source_extensions: &["go"],
    entrypoint_extensions: &["go"],
    build_cache_directories: &[],
    test_file_suffixes: &["_test.go"],
    toolchain: &[Tool {
        name: "go",
        version_arguments: &["version"],
        windows_alternatives: &[],
    }],
    binding: Some(Binding {
        file_name: "contracts.go",
        generate,
    }),
    scan_imports: Some(scan_imports),
    runtimes: &[RuntimeTarget {
        kind: "native",
        entrypoint: "bin/{{module_id}}",
        executable_entrypoint: true,
        test_commands: &[
            "go vet ./...",
            "go test ./...",
            "go build -o bin/{{module_id}} ./runtime",
            "go run ./runtime --self-test",
        ],
        service: TemplateAsset {
            path: "services/{{module_id}}-service.go",
            contents: include_str!(
                "../../../../templates/native-go/services/module-service.go.tmpl"
            ),
        },
        http_adapter: None,
        project: &[
            TemplateAsset {
                path: "go.mod",
                contents: include_str!("../../../../templates/native-go/go.mod.tmpl"),
            },
            TemplateAsset {
                path: "runtime/main.go",
                contents: include_str!("../../../../templates/native-go/runtime/main.go.tmpl"),
            },
            TemplateAsset {
                path: "runtime/protocol/protocol.go",
                contents: include_str!(
                    "../../../../templates/native-go/runtime/protocol/protocol.go.tmpl"
                ),
            },
            TemplateAsset {
                path: "tests/integration/runtime_test.go",
                contents: include_str!(
                    "../../../../templates/native-go/tests/integration/runtime_test.go.tmpl"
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

/// The Go module path of a BELF module; `go.mod` declares it.
fn module_path(module_id: &str) -> String {
    format!("github.com/BELF-uz/belf-modules/{module_id}")
}

fn route(names: &ResourceNames<'_>) -> ResourceFiles {
    let ResourceNames {
        module_id,
        name,
        type_name,
        ..
    } = names;
    let module = module_path(module_id);
    vec![
        SourceFile {
            path: format!("services/{module_id}-{name}-service.go"),
            contents: format!(
                "package services\n\nimport (\n\t\"context\"\n\n\tcontracts \"{module}/contracts/generated\"\n)\n\n// Execute{type_name} runs the {module_id}.{name} command.\nfunc Execute{type_name}(ctx context.Context, input contracts.{type_name}Input) (contracts.{type_name}Result, error) {{\n\t_ = ctx\n\t_ = input\n\treturn contracts.{type_name}Result{{EntityIDs: []string{{}}}}, nil\n}}\n"
            ),
        },
        SourceFile {
            path: format!("adapters/http/{module_id}-{name}-route.go"),
            contents: format!(
                "package httpadapter\n\nimport (\n\t\"context\"\n\n\tcontracts \"{module}/contracts/generated\"\n\t\"{module}/services\"\n)\n\n// {type_name}RouteContext is the authenticated caller of the {module_id}.{name} route.\ntype {type_name}RouteContext struct {{\n\tOrganizationID string\n\tActorID        string\n}}\n\n// {type_name}RouteGuards are the host checks, run in the required order:\n// organization, module, permission, contract.\ntype {type_name}RouteGuards interface {{\n\tOrganization(ctx context.Context, request any) ({type_name}RouteContext, error)\n\tModuleEnabled(ctx context.Context, organizationID, moduleID string) error\n\tPermission(ctx context.Context, organizationID, actorID, permission string) error\n\tContract(ctx context.Context, request any, contractName string) (contracts.{type_name}Input, error)\n}}\n\n// New{type_name}Route returns the handler of the {module_id}.{name} route.\nfunc New{type_name}Route(guards {type_name}RouteGuards) func(context.Context, any) (contracts.{type_name}Result, error) {{\n\treturn func(ctx context.Context, request any) (contracts.{type_name}Result, error) {{\n\t\tcaller, err := guards.Organization(ctx, request)\n\t\tif err != nil {{\n\t\t\treturn contracts.{type_name}Result{{}}, err\n\t\t}}\n\t\tif err := guards.ModuleEnabled(ctx, caller.OrganizationID, \"{module_id}\"); err != nil {{\n\t\t\treturn contracts.{type_name}Result{{}}, err\n\t\t}}\n\t\tif err := guards.Permission(ctx, caller.OrganizationID, caller.ActorID, \"{module_id}.{name}\"); err != nil {{\n\t\t\treturn contracts.{type_name}Result{{}}, err\n\t\t}}\n\t\tinput, err := guards.Contract(ctx, request, \"{type_name}Input\")\n\t\tif err != nil {{\n\t\t\treturn contracts.{type_name}Result{{}}, err\n\t\t}}\n\t\tinput.OrganizationID = caller.OrganizationID\n\t\treturn services.Execute{type_name}(ctx, input)\n\t}}\n}}\n"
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
        path: format!("services/{module_id}-{name}-publisher.go"),
        contents: format!(
            "package services\n\nimport \"context\"\n\n// {type_name}Event is one {module_id}.{name} event. Its payload carries only\n// the entity ID.\ntype {type_name}Event struct {{\n\tID             string\n\tName           string\n\tEntityID       string\n\tIdempotencyKey string\n}}\n\n// {type_name}Outbox stores events and delivers them after the transaction\n// commits.\ntype {type_name}Outbox interface {{\n\tPublishAfterCommit(ctx context.Context, event {type_name}Event) error\n}}\n\n// Publish{type_name} records the {module_id}.{name} event in the outbox.\nfunc Publish{type_name}(ctx context.Context, outbox {type_name}Outbox, eventID, entityID string) error {{\n\treturn outbox.PublishAfterCommit(ctx, {type_name}Event{{\n\t\tID:             eventID,\n\t\tName:           \"{module_id}.{name}\",\n\t\tEntityID:       entityID,\n\t\tIdempotencyKey: eventID,\n\t}})\n}}\n"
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
    let module = module_path(module_id);
    vec![
        SourceFile {
            path: format!("services/{module_id}-{name}-handler-service.go"),
            contents: format!(
                "package services\n\nimport \"context\"\n\n// {type_name}ProcessedEventStore remembers which deliveries were already\n// handled.\ntype {type_name}ProcessedEventStore interface {{\n\t// Claim records the idempotency key and reports false if it was already\n\t// claimed.\n\tClaim(ctx context.Context, idempotencyKey string) (bool, error)\n}}\n\n// {type_name}HandlerResult is the outcome of handling one delivery.\ntype {type_name}HandlerResult struct {{\n\tDuplicate bool\n\tEntityID  string\n}}\n\n// Handle{type_name} handles one delivery, at most once per idempotency key.\nfunc Handle{type_name}(ctx context.Context, store {type_name}ProcessedEventStore, idempotencyKey, entityID string) ({type_name}HandlerResult, error) {{\n\tclaimed, err := store.Claim(ctx, idempotencyKey)\n\tif err != nil {{\n\t\treturn {type_name}HandlerResult{{}}, err\n\t}}\n\treturn {type_name}HandlerResult{{Duplicate: !claimed, EntityID: entityID}}, nil\n}}\n"
            ),
        },
        SourceFile {
            path: format!("adapters/events/{module_id}-{name}-handler.go"),
            contents: format!(
                "package eventsadapter\n\nimport (\n\t\"context\"\n\n\t\"{module}/services\"\n)\n\n// Handle{type_name} is the host entrypoint for the subscribed event.\nfunc Handle{type_name}(ctx context.Context, store services.{type_name}ProcessedEventStore, idempotencyKey, entityID string) (services.{type_name}HandlerResult, error) {{\n\treturn services.Handle{type_name}(ctx, store, idempotencyKey, entityID)\n}}\n"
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
    let module = module_path(module_id);
    vec![
        SourceFile {
            path: format!("services/{module_id}-{name}-job-service.go"),
            contents: format!(
                "package services\n\nimport \"context\"\n\n// {type_name}JobResult is the outcome of one scheduled run.\ntype {type_name}JobResult struct {{\n\tModuleID       string\n\tOrganizationID string\n}}\n\n// Run{type_name}Job runs the scheduled job for one organization.\nfunc Run{type_name}Job(ctx context.Context, organizationID string) ({type_name}JobResult, error) {{\n\t_ = ctx\n\treturn {type_name}JobResult{{ModuleID: ModuleID, OrganizationID: organizationID}}, nil\n}}\n"
            ),
        },
        SourceFile {
            path: format!("adapters/jobs/{module_id}-{name}-job.go"),
            contents: format!(
                "package jobsadapter\n\nimport (\n\t\"context\"\n\n\t\"{module}/services\"\n)\n\n// Run{type_name}Job is the host entrypoint for the scheduled job.\nfunc Run{type_name}Job(ctx context.Context, organizationID string) (services.{type_name}JobResult, error) {{\n\treturn services.Run{type_name}Job(ctx, organizationID)\n}}\n"
            ),
        },
    ]
    .into()
}

fn scan_imports(source: &str, _modules: &[&str]) -> Vec<ImportReference> {
    static IMPORT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"github\.com/BELF-uz/belf-modules/(?P<module>[a-z][a-z0-9]*(?:-[a-z0-9]+)*)/(?P<path>[A-Za-z0-9_./-]+)"#,
        )
        .expect("Go module import regex is valid")
    });
    IMPORT
        .captures_iter(source)
        .map(|captures| ImportReference {
            owner: captures["module"].to_owned(),
            path: captures["path"].trim_end_matches('/').to_owned(),
        })
        .collect()
}

fn generate(manifest: &ModuleManifest, contract: &ModuleContract, source_hash: &str) -> String {
    let mut output = header(source_hash);
    output.push_str(&format!(
        "package {}contracts\n\n",
        snake(contract.module_id.as_str()).replace('_', "")
    ));
    let dependencies = sorted_dependencies(manifest);
    if !dependencies.is_empty() {
        output.push_str("import (\n");
        for dependency in &dependencies {
            output.push_str(&format!(
                "\t{}contracts \"github.com/BELF-uz/belf-modules/{}/contracts\"\n",
                snake(dependency).replace('_', ""),
                dependency
            ));
        }
        output.push_str(")\n\n");
        for dependency in &dependencies {
            output.push_str(&format!(
                "var _ = {}contracts.ModuleID\n",
                snake(dependency).replace('_', "")
            ));
        }
        output.push('\n');
    }
    output.push_str(&format!("const ModuleID = \"{}\"\n\n", contract.module_id));
    for (name, definition) in &contract.types {
        output.push_str(&format!("type {name} struct {{\n"));
        for (field_name, field) in &definition.fields {
            output.push_str(&format!(
                "\t{} {} `json:\"{}{}\"`\n",
                identifier(field_name),
                field_type(field),
                field_name,
                if field.required { "" } else { ",omitempty" }
            ));
        }
        output.push_str("}\n\n");
    }
    output.push_str("var Commands = map[string]struct {\n\tInput  string\n\tOutput string\n}{\n");
    for command in sorted_commands(contract) {
        output.push_str(&format!(
            "\t\"{}\": {{Input: \"{}\", Output: \"{}\"}},\n",
            command.id, command.input, command.output
        ));
    }
    output.push_str("}\n\nvar Events = map[string]string{\n");
    for event in sorted_events(contract) {
        output.push_str(&format!("\t\"{}\": \"{}\",\n", event.id, event.payload));
    }
    output.push_str("}\n");
    output
}

fn field_type(field: &ContractField) -> String {
    let base = match field.kind {
        ContractType::Id | ContractType::String | ContractType::Timestamp | ContractType::Bytes => {
            "string".to_owned()
        }
        ContractType::Boolean => "bool".to_owned(),
        ContractType::Integer => "int64".to_owned(),
        ContractType::Number => "float64".to_owned(),
        ContractType::Json => "any".to_owned(),
        ContractType::Reference => field.reference.clone().unwrap_or_else(|| "any".to_owned()),
        ContractType::Array => format!("[]{}", named_type(field.items.as_deref().unwrap_or("any"))),
        ContractType::Unsupported => "any".to_owned(),
    };
    if field.required {
        base
    } else {
        format!("*{base}")
    }
}

fn named_type(value: &str) -> String {
    match ContractType::parse(value) {
        ContractType::Id | ContractType::String | ContractType::Timestamp | ContractType::Bytes => {
            "string".to_owned()
        }
        ContractType::Boolean => "bool".to_owned(),
        ContractType::Integer => "int64".to_owned(),
        ContractType::Number => "float64".to_owned(),
        ContractType::Json => "any".to_owned(),
        _ => value.to_owned(),
    }
}

fn identifier(value: &str) -> String {
    let mut result = pascal_identifier(value);
    if result.ends_with("Ids") {
        result.truncate(result.len() - 3);
        result.push_str("IDs");
    } else if result.ends_with("Id") {
        result.truncate(result.len() - 2);
        result.push_str("ID");
    }
    result
}
