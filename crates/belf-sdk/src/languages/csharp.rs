use std::sync::LazyLock;

use regex::Regex;

use super::codegen::{
    header, pascal, pascal_identifier, sorted_commands, sorted_dependencies, sorted_events,
};
use super::{
    Binding, ImportReference, LanguagePack, ResourceFiles, ResourceNames, ResourceTemplates,
    RuntimeTarget, SourceFile, Tool, kebab_stem,
};
use crate::contract::{ContractField, ContractType, ModuleContract};
use crate::manifest::ModuleManifest;
use crate::templates::TemplateAsset;

pub(super) static PACK: LanguagePack = LanguagePack {
    id: "csharp",
    source_extensions: &["cs"],
    entrypoint_extensions: &["cs"],
    build_cache_directories: &["obj"],
    test_file_suffixes: &[],
    toolchain: &[Tool {
        name: "dotnet",
        version_arguments: &["--version"],
        windows_alternatives: &[],
    }],
    binding: Some(Binding {
        file_name: "Contracts.cs",
        generate,
    }),
    scan_imports: Some(scan_imports),
    runtimes: &[RuntimeTarget {
        kind: "native",
        entrypoint: "bin/Belf.{{pascal_id}}.Module.dll",
        executable_entrypoint: false,
        test_commands: &[
            "dotnet build --nologo",
            "dotnet run --no-build -- --self-test",
        ],
        service: TemplateAsset {
            path: "services/{{module_id}}-service.cs",
            contents: include_str!(
                "../../../../templates/native-csharp/services/ModuleService.cs.tmpl"
            ),
        },
        http_adapter: None,
        project: &[
            TemplateAsset {
                path: "Belf.{{pascal_id}}.Module.csproj",
                contents: include_str!("../../../../templates/native-csharp/Module.csproj.tmpl"),
            },
            TemplateAsset {
                path: "Program.cs",
                contents: include_str!("../../../../templates/native-csharp/Program.cs.tmpl"),
            },
            TemplateAsset {
                path: "tests/integration/ModuleRuntime.test.cs",
                contents: include_str!(
                    "../../../../templates/native-csharp/tests/integration/ModuleRuntime.test.cs.tmpl"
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

/// C# names modules by namespace (`Belf.Modules.Calendar.Contracts`), so the
/// namespace is mapped back to a known module ID. A namespace that matches
/// none of them is reported as `unknown-csharp-module`.
fn scan_imports(source: &str, modules: &[&str]) -> Vec<ImportReference> {
    static NAMESPACE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"\bBelf\.Modules\.(?P<namespace>[A-Z][A-Za-z0-9]*)\.(?P<path>[A-Z][A-Za-z0-9.]*)",
        )
        .expect("C# module namespace regex is valid")
    });
    NAMESPACE
        .captures_iter(source)
        .map(|captures| {
            let namespace = &captures["namespace"];
            let owner = modules
                .iter()
                .rev()
                .find(|module| pascal(module) == namespace)
                .copied()
                .unwrap_or("unknown-csharp-module");
            let path = captures["path"]
                .split('.')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();
            ImportReference {
                owner: owner.to_owned(),
                path,
            }
        })
        .collect()
}

fn route(names: &ResourceNames<'_>) -> ResourceFiles {
    let ResourceNames {
        module_id,
        name,
        type_name,
        module_pascal,
    } = names;
    vec![
        SourceFile {
            path: format!("services/{module_id}-{name}-service.cs"),
            contents: format!(
                "using Belf.Modules.{module_pascal}.Contracts;\n\nnamespace Belf.Modules.{module_pascal}.Services;\n\npublic sealed class {type_name}Service\n{{\n    public Task<{type_name}Result> ExecuteAsync({type_name}Input input, CancellationToken cancellationToken = default)\n    {{\n        cancellationToken.ThrowIfCancellationRequested();\n        return Task.FromResult(new {type_name}Result(Array.Empty<string>()));\n    }}\n}}\n"
            ),
        },
        SourceFile {
            path: format!("adapters/http/{module_id}-{name}-route.cs"),
            contents: format!(
                "using Belf.Modules.{module_pascal}.Contracts;\nusing Belf.Modules.{module_pascal}.Services;\n\nnamespace Belf.Modules.{module_pascal}.Adapters.Http;\n\npublic sealed record {type_name}RouteContext(string OrganizationId, string ActorId);\n\npublic interface I{type_name}RouteGuards\n{{\n    Task<{type_name}RouteContext> OrganizationAsync(object request, CancellationToken cancellationToken);\n    Task ModuleEnabledAsync(string organizationId, string moduleId, CancellationToken cancellationToken);\n    Task PermissionAsync(string organizationId, string actorId, string permission, CancellationToken cancellationToken);\n    Task<{type_name}Input> ContractAsync(object request, string contractName, CancellationToken cancellationToken);\n}}\n\npublic sealed class {type_name}Route({type_name}Service service, I{type_name}RouteGuards guards)\n{{\n    public async Task<{type_name}Result> InvokeAsync(object request, CancellationToken cancellationToken = default)\n    {{\n        var context = await guards.OrganizationAsync(request, cancellationToken);\n        await guards.ModuleEnabledAsync(context.OrganizationId, \"{module_id}\", cancellationToken);\n        await guards.PermissionAsync(context.OrganizationId, context.ActorId, \"{module_id}.{name}\", cancellationToken);\n        var validated = await guards.ContractAsync(request, \"{type_name}Input\", cancellationToken);\n        var input = validated with {{ OrganizationId = context.OrganizationId }};\n        return await service.ExecuteAsync(input, cancellationToken);\n    }}\n}}\n"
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
        module_pascal,
    } = names;
    vec![SourceFile {
        path: format!("services/{module_id}-{name}-publisher.cs"),
        contents: format!(
            "namespace Belf.Modules.{module_pascal}.Services;\n\npublic sealed record {type_name}Event(string Id, string Name, string EntityId, string IdempotencyKey);\n\npublic interface I{type_name}EventOutbox\n{{\n    Task PublishAfterCommitAsync({type_name}Event moduleEvent, CancellationToken cancellationToken);\n}}\n\npublic sealed class {type_name}Publisher(I{type_name}EventOutbox outbox)\n{{\n    public Task PublishAsync(string eventId, string entityId, CancellationToken cancellationToken = default) =>\n        outbox.PublishAfterCommitAsync(\n            new {type_name}Event(eventId, \"{module_id}.{name}\", entityId, eventId),\n            cancellationToken);\n}}\n"
        ),
    }]
    .into()
}

fn handler(names: &ResourceNames<'_>) -> ResourceFiles {
    let ResourceNames {
        module_id,
        name,
        type_name,
        module_pascal,
    } = names;
    vec![
        SourceFile {
            path: format!("services/{module_id}-{name}-handler-service.cs"),
            contents: format!(
                "namespace Belf.Modules.{module_pascal}.Services;\n\npublic interface I{type_name}ProcessedEventStore\n{{\n    Task<bool> ClaimAsync(string idempotencyKey, CancellationToken cancellationToken);\n}}\n\npublic sealed record {type_name}HandlerResult(bool Duplicate, string EntityId);\n\npublic sealed class {type_name}HandlerService(I{type_name}ProcessedEventStore store)\n{{\n    public async Task<{type_name}HandlerResult> HandleAsync(string idempotencyKey, string entityId, CancellationToken cancellationToken = default)\n    {{\n        if (!await store.ClaimAsync(idempotencyKey, cancellationToken))\n        {{\n            return new {type_name}HandlerResult(true, entityId);\n        }}\n\n        return new {type_name}HandlerResult(false, entityId);\n    }}\n}}\n"
            ),
        },
        SourceFile {
            path: format!("adapters/events/{module_id}-{name}-handler.cs"),
            contents: format!(
                "using Belf.Modules.{module_pascal}.Services;\n\nnamespace Belf.Modules.{module_pascal}.Adapters.Events;\n\npublic sealed class {type_name}Handler({type_name}HandlerService service)\n{{\n    public Task<{type_name}HandlerResult> HandleAsync(string idempotencyKey, string entityId, CancellationToken cancellationToken = default) =>\n        service.HandleAsync(idempotencyKey, entityId, cancellationToken);\n}}\n"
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
        module_pascal,
    } = names;
    vec![
        SourceFile {
            path: format!("services/{module_id}-{name}-job-service.cs"),
            contents: format!(
                "namespace Belf.Modules.{module_pascal}.Services;\n\npublic sealed record {type_name}JobResult(string ModuleId, string OrganizationId);\n\npublic sealed class {type_name}JobService\n{{\n    public Task<{type_name}JobResult> RunAsync(string organizationId, CancellationToken cancellationToken = default) =>\n        Task.FromResult(new {type_name}JobResult(\"{module_id}\", organizationId));\n}}\n"
            ),
        },
        SourceFile {
            path: format!("adapters/jobs/{module_id}-{name}-job.cs"),
            contents: format!(
                "using Belf.Modules.{module_pascal}.Services;\n\nnamespace Belf.Modules.{module_pascal}.Adapters.Jobs;\n\npublic sealed class {type_name}Job({type_name}JobService service)\n{{\n    public Task<{type_name}JobResult> RunAsync(string organizationId, CancellationToken cancellationToken = default) =>\n        service.RunAsync(organizationId, cancellationToken);\n}}\n"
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
            "using {}Contracts = Belf.Modules.{}.Contracts;\n",
            pascal(dependency),
            pascal(dependency)
        ));
    }
    if !dependencies.is_empty() {
        output.push('\n');
    }
    output.push_str(&format!(
        "namespace Belf.Modules.{}.Contracts;\n\npublic static class ModuleContract\n{{\n    public const string ModuleId = \"{}\";\n}}\n\n",
        pascal(contract.module_id.as_str()),
        contract.module_id
    ));
    for (name, definition) in &contract.types {
        if definition.fields.is_empty() {
            output.push_str(&format!("public sealed record {name};\n\n"));
            continue;
        }
        let fields = definition
            .fields
            .iter()
            .map(|(field_name, field)| {
                format!("{} {}", field_type(field), pascal_identifier(field_name))
            })
            .collect::<Vec<_>>()
            .join(", ");
        output.push_str(&format!("public sealed record {name}({fields});\n\n"));
    }
    output.push_str("public static class Commands\n{\n");
    for command in sorted_commands(contract) {
        output.push_str(&format!(
            "    public const string {} = \"{}\";\n",
            pascal_identifier(&command.id),
            command.id
        ));
    }
    output.push_str("}\n\npublic static class Events\n{\n");
    for event in sorted_events(contract) {
        output.push_str(&format!(
            "    public const string {} = \"{}\";\n",
            pascal_identifier(&event.id),
            event.id
        ));
    }
    output.push_str("}\n");
    output
}

fn field_type(field: &ContractField) -> String {
    let base = match field.kind {
        ContractType::Id | ContractType::String | ContractType::Bytes => "string".to_owned(),
        ContractType::Boolean => "bool".to_owned(),
        ContractType::Integer => "long".to_owned(),
        ContractType::Number => "double".to_owned(),
        ContractType::Timestamp => "DateTimeOffset".to_owned(),
        ContractType::Json => "System.Text.Json.JsonElement".to_owned(),
        ContractType::Reference => field
            .reference
            .clone()
            .unwrap_or_else(|| "object".to_owned()),
        ContractType::Array => format!(
            "IReadOnlyList<{}>",
            named_type(field.items.as_deref().unwrap_or("object"))
        ),
        ContractType::Unsupported => "object".to_owned(),
    };
    if field.required {
        base
    } else {
        format!("{base}?")
    }
}

fn named_type(value: &str) -> String {
    match ContractType::parse(value) {
        ContractType::Id | ContractType::String | ContractType::Bytes => "string".to_owned(),
        ContractType::Boolean => "bool".to_owned(),
        ContractType::Integer => "long".to_owned(),
        ContractType::Number => "double".to_owned(),
        ContractType::Timestamp => "DateTimeOffset".to_owned(),
        ContractType::Json => "System.Text.Json.JsonElement".to_owned(),
        _ => value.to_owned(),
    }
}
