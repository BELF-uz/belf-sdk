//! Python modules run as a native process under the host's `python3`, like a
//! C# module under `dotnet`. Python imports modules by file name, so files are
//! named in snake case; the directories are namespace packages.

use std::sync::LazyLock;

use regex::Regex;

use super::codegen::{
    commented_header, snake, sorted_commands, sorted_dependencies, sorted_events, split_identifier,
};
use super::{
    Binding, ImportReference, LanguagePack, ResourceFiles, ResourceNames, ResourceTemplates,
    RuntimeTarget, SourceFile, Tool,
};
use crate::contract::{ContractField, ContractType, ModuleContract};
use crate::manifest::ModuleManifest;
use crate::templates::TemplateAsset;

pub(super) static PACK: LanguagePack = LanguagePack {
    id: "python",
    source_extensions: &["py"],
    entrypoint_extensions: &["py"],
    build_cache_directories: &["__pycache__", ".venv", ".pytest_cache", ".mypy_cache"],
    test_file_suffixes: &["_test.py"],
    toolchain: &[Tool {
        name: "python3",
        version_arguments: &["--version"],
        // The python.org installer provides `py` and `python`; `python3` is
        // often only the Microsoft Store stub there.
        windows_alternatives: &[&["py", "-3"], &["python"]],
    }],
    binding: Some(Binding {
        file_name: "contracts.py",
        generate,
    }),
    scan_imports: Some(scan_imports),
    runtimes: &[RuntimeTarget {
        kind: "native",
        entrypoint: "runtime/main.py",
        executable_entrypoint: false,
        test_commands: &[
            "python3 -m unittest discover --start-directory tests --top-level-directory . --pattern *_test.py",
            "python3 runtime/main.py --self-test",
        ],
        service: TemplateAsset {
            path: "services/{{snake_id}}_service.py",
            contents: include_str!(
                "../../../../templates/native-python/services/module_service.py.tmpl"
            ),
        },
        http_adapter: None,
        project: &[
            TemplateAsset {
                path: "pyproject.toml",
                contents: include_str!("../../../../templates/native-python/pyproject.toml.tmpl"),
            },
            TemplateAsset {
                path: "runtime/main.py",
                contents: include_str!("../../../../templates/native-python/runtime/main.py.tmpl"),
            },
            TemplateAsset {
                path: "runtime/protocol.py",
                contents: include_str!(
                    "../../../../templates/native-python/runtime/protocol.py.tmpl"
                ),
            },
            // unittest discovers only packages, so every test layer is one.
            TemplateAsset {
                path: "tests/__init__.py",
                contents: "",
            },
            TemplateAsset {
                path: "tests/contracts/__init__.py",
                contents: "",
            },
            TemplateAsset {
                path: "tests/permissions/__init__.py",
                contents: "",
            },
            TemplateAsset {
                path: "tests/events/__init__.py",
                contents: "",
            },
            TemplateAsset {
                path: "tests/integration/__init__.py",
                contents: "",
            },
            TemplateAsset {
                path: "tests/integration/runtime_test.py",
                contents: include_str!(
                    "../../../../templates/native-python/tests/integration/runtime_test.py.tmpl"
                ),
            },
        ],
        resources: Some(ResourceTemplates {
            file_stem,
            route,
            event,
            handler,
            job,
        }),
    }],
};

/// `billing-sync`, `list-invoices`, `route` → `billing_sync_list_invoices_route`.
fn file_stem(module_id: &str, name: &str, role: &str) -> String {
    snake(&format!("{module_id}-{name}-{role}"))
}

/// Another module's contracts are imported as `belf_modules.<module>.contracts`,
/// with `-` written as `_`.
fn scan_imports(source: &str, _modules: &[&str]) -> Vec<ImportReference> {
    static IMPORT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\bbelf_modules\.(?P<module>[a-z][a-z0-9_]*)\.(?P<path>[A-Za-z_][A-Za-z0-9_]*)")
            .expect("Python module import regex is valid")
    });
    IMPORT
        .captures_iter(source)
        .map(|captures| ImportReference {
            owner: captures["module"].replace('_', "-"),
            path: captures["path"].to_owned(),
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
    let service = file_stem(module_id, name, "service");
    vec![
        SourceFile {
            path: format!("services/{service}.py"),
            contents: format!(
                "\"\"\"The `{module_id}.{name}` command.\"\"\"\n\nfrom contracts.generated.contracts import {type_name}Input, {type_name}Result\n\n\ndef execute(command: {type_name}Input) -> {type_name}Result:\n    \"\"\"Runs the command for the organization in `command`.\"\"\"\n    del command\n    return {type_name}Result(entity_ids=[])\n"
            ),
        },
        SourceFile {
            path: format!("adapters/http/{}.py", file_stem(module_id, name, "route")),
            contents: format!(
                "\"\"\"The HTTP route of the `{module_id}.{name}` command.\"\"\"\n\nfrom __future__ import annotations\n\nimport dataclasses\nfrom dataclasses import dataclass\nfrom typing import Any, Protocol\n\nfrom contracts.generated.contracts import {type_name}Input, {type_name}Result\nfrom services import {service}\n\n\n@dataclass(frozen=True)\nclass RouteContext:\n    \"\"\"The authenticated caller of the route.\"\"\"\n\n    organization_id: str\n    actor_id: str\n\n\nclass RouteGuards(Protocol):\n    \"\"\"Host checks, run in the required order: organization, module,\n    permission, contract.\"\"\"\n\n    def organization(self, request: Any) -> RouteContext: ...\n\n    def module_enabled(self, organization_id: str, module_id: str) -> None: ...\n\n    def permission(self, organization_id: str, actor_id: str, permission: str) -> None: ...\n\n    def contract(self, request: Any, contract_name: str) -> {type_name}Input: ...\n\n\ndef invoke(guards: RouteGuards, request: Any) -> {type_name}Result:\n    \"\"\"Handles one `{module_id}.{name}` request.\"\"\"\n    context = guards.organization(request)\n    guards.module_enabled(context.organization_id, \"{module_id}\")\n    guards.permission(context.organization_id, context.actor_id, \"{module_id}.{name}\")\n    command = guards.contract(request, \"{type_name}Input\")\n    command = dataclasses.replace(command, organization_id=context.organization_id)\n    return {service}.execute(command)\n"
            ),
        },
    ]
    .into()
}

fn event(names: &ResourceNames<'_>) -> ResourceFiles {
    let ResourceNames {
        module_id, name, ..
    } = names;
    vec![SourceFile {
        path: format!("services/{}.py", file_stem(module_id, name, "publisher")),
        contents: format!(
            "\"\"\"Publishes the `{module_id}.{name}` event.\"\"\"\n\nfrom __future__ import annotations\n\nfrom dataclasses import dataclass\nfrom typing import Protocol\n\nNAME = \"{module_id}.{name}\"\n\n\n@dataclass(frozen=True)\nclass Event:\n    \"\"\"One event. Its payload carries only the entity ID.\"\"\"\n\n    id: str\n    name: str\n    entity_id: str\n    idempotency_key: str\n\n\nclass EventOutbox(Protocol):\n    \"\"\"Stores events and delivers them after the transaction commits.\"\"\"\n\n    def publish_after_commit(self, event: Event) -> None: ...\n\n\ndef publish(outbox: EventOutbox, event_id: str, entity_id: str) -> None:\n    \"\"\"Records the event in the outbox.\"\"\"\n    outbox.publish_after_commit(\n        Event(id=event_id, name=NAME, entity_id=entity_id, idempotency_key=event_id)\n    )\n"
        ),
    }]
    .into()
}

fn handler(names: &ResourceNames<'_>) -> ResourceFiles {
    let ResourceNames {
        module_id, name, ..
    } = names;
    let service = file_stem(module_id, name, "handler-service");
    vec![
        SourceFile {
            path: format!("services/{service}.py"),
            contents: "\"\"\"Handles one subscribed event, at most once per idempotency key.\"\"\"\n\nfrom __future__ import annotations\n\nfrom dataclasses import dataclass\nfrom typing import Protocol\n\n\nclass ProcessedEventStore(Protocol):\n    \"\"\"Remembers which deliveries were already handled.\"\"\"\n\n    def claim(self, idempotency_key: str) -> bool:\n        \"\"\"Records the key; returns False if it was already claimed.\"\"\"\n        ...\n\n\n@dataclass(frozen=True)\nclass HandlerResult:\n    \"\"\"The outcome of handling one delivery.\"\"\"\n\n    duplicate: bool\n    entity_id: str\n\n\ndef handle(store: ProcessedEventStore, idempotency_key: str, entity_id: str) -> HandlerResult:\n    \"\"\"Handles one delivery.\"\"\"\n    return HandlerResult(duplicate=not store.claim(idempotency_key), entity_id=entity_id)\n".to_owned(),
        },
        SourceFile {
            path: format!("adapters/events/{}.py", file_stem(module_id, name, "handler")),
            contents: format!(
                "\"\"\"The host entrypoint of the subscribed event.\"\"\"\n\nfrom services.{service} import HandlerResult, ProcessedEventStore, handle\n\n__all__ = [\"HandlerResult\", \"ProcessedEventStore\", \"handle\"]\n"
            ),
        },
    ]
    .into()
}

fn job(names: &ResourceNames<'_>) -> ResourceFiles {
    let ResourceNames {
        module_id, name, ..
    } = names;
    let service = file_stem(module_id, name, "job-service");
    vec![
        SourceFile {
            path: format!("services/{service}.py"),
            contents: format!(
                "\"\"\"The scheduled `{module_id}.{name}` job.\"\"\"\n\nfrom __future__ import annotations\n\nfrom dataclasses import dataclass\n\n\n@dataclass(frozen=True)\nclass JobResult:\n    \"\"\"The outcome of one scheduled run.\"\"\"\n\n    module_id: str\n    organization_id: str\n\n\ndef run(organization_id: str) -> JobResult:\n    \"\"\"Runs the job for one organization.\"\"\"\n    return JobResult(module_id=\"{module_id}\", organization_id=organization_id)\n"
            ),
        },
        SourceFile {
            path: format!("adapters/jobs/{}.py", file_stem(module_id, name, "job")),
            contents: format!(
                "\"\"\"The host entrypoint of the scheduled job.\"\"\"\n\nfrom services.{service} import JobResult, run\n\n__all__ = [\"JobResult\", \"run\"]\n"
            ),
        },
    ]
    .into()
}

/// Dataclasses with snake-case attributes, plus `from_json` and `to_json`
/// that use the contract's camel-case field names.
fn generate(manifest: &ModuleManifest, contract: &ModuleContract, source_hash: &str) -> String {
    let mut output = commented_header("#", source_hash);
    output.push_str("from __future__ import annotations\n");
    let dependencies = sorted_dependencies(manifest);
    let has_optional = contract
        .types
        .values()
        .any(|definition| definition.fields.values().any(|field| !field.required));
    let mut typing = Vec::new();
    if !dependencies.is_empty() {
        typing.push("TYPE_CHECKING");
    }
    if !contract.types.is_empty() {
        output.push_str("\nfrom dataclasses import dataclass\n");
        typing.push("Any");
    }
    if has_optional {
        typing.push("Optional");
    }
    if !typing.is_empty() {
        if contract.types.is_empty() {
            output.push('\n');
        }
        output.push_str(&format!("from typing import {}\n", typing.join(", ")));
    }
    if !dependencies.is_empty() {
        output.push_str("\nif TYPE_CHECKING:\n");
        for dependency in &dependencies {
            output.push_str(&format!(
                "    import belf_modules.{0}.contracts as {0}_contracts  # noqa: F401\n",
                snake(dependency)
            ));
        }
    }
    output.push_str(&format!("\nMODULE_ID = \"{}\"\n", contract.module_id));

    for (name, definition) in &contract.types {
        // Dataclass fields with defaults must follow those without.
        let mut fields = definition.fields.iter().collect::<Vec<_>>();
        fields.sort_by_key(|(_, field)| !field.required);

        output.push_str(&format!("\n\n@dataclass(frozen=True)\nclass {name}:\n"));
        if fields.is_empty() {
            output.push_str("    pass\n");
        }
        for (field_name, field) in &fields {
            let attribute = identifier(field_name);
            if field.required {
                output.push_str(&format!("    {attribute}: {}\n", field_type(field)));
            } else {
                output.push_str(&format!(
                    "    {attribute}: Optional[{}] = None\n",
                    field_type(field)
                ));
            }
        }

        output.push_str(&format!(
            "\n    @classmethod\n    def from_json(cls, data: dict[str, Any]) -> {name}:\n        return cls(\n"
        ));
        for (field_name, field) in &fields {
            let value = if field.required {
                format!("data[\"{field_name}\"]")
            } else {
                format!("data.get(\"{field_name}\")")
            };
            output.push_str(&format!(
                "            {}={},\n",
                identifier(field_name),
                decode(field, &value)
            ));
        }
        output
            .push_str("        )\n\n    def to_json(self) -> dict[str, Any]:\n        return {\n");
        for (field_name, field) in &fields {
            let value = format!("self.{}", identifier(field_name));
            output.push_str(&format!(
                "            \"{field_name}\": {},\n",
                encode(field, &value)
            ));
        }
        output.push_str("        }\n");
    }

    output.push_str("\n\nCOMMANDS: dict[str, tuple[str, str]] = {\n");
    for command in sorted_commands(contract) {
        output.push_str(&format!(
            "    \"{}\": (\"{}\", \"{}\"),\n",
            command.id, command.input, command.output
        ));
    }
    output.push_str("}\n\nEVENTS: dict[str, str] = {\n");
    for event in sorted_events(contract) {
        output.push_str(&format!("    \"{}\": \"{}\",\n", event.id, event.payload));
    }
    output.push_str("}\n");
    output
}

/// The contract type a field refers to, if it is not a primitive.
fn referenced_type(field: &ContractField) -> Option<&str> {
    match field.kind {
        ContractType::Reference => field.reference.as_deref(),
        ContractType::Array => field.items.as_deref().filter(|item| !is_primitive(item)),
        _ => None,
    }
}

fn is_primitive(value: &str) -> bool {
    !matches!(
        ContractType::parse(value),
        ContractType::Reference | ContractType::Array | ContractType::Unsupported
    )
}

fn decode(field: &ContractField, value: &str) -> String {
    let converted = match (field.kind, referenced_type(field)) {
        (ContractType::Reference, Some(reference)) => format!("{reference}.from_json({value})"),
        (ContractType::Array, Some(item)) => {
            format!("[{item}.from_json(item) for item in {value}]")
        }
        _ => return value.to_owned(),
    };
    if field.required {
        converted
    } else {
        format!("None if {value} is None else {converted}")
    }
}

fn encode(field: &ContractField, value: &str) -> String {
    let converted = match (field.kind, referenced_type(field)) {
        (ContractType::Reference, Some(_)) => format!("{value}.to_json()"),
        (ContractType::Array, Some(_)) => format!("[item.to_json() for item in {value}]"),
        _ => return value.to_owned(),
    };
    if field.required {
        converted
    } else {
        format!("None if {value} is None else {converted}")
    }
}

fn field_type(field: &ContractField) -> String {
    match field.kind {
        ContractType::Reference => field.reference.clone().unwrap_or_else(|| "Any".to_owned()),
        ContractType::Array => format!(
            "list[{}]",
            named_type(field.items.as_deref().unwrap_or("Any"))
        ),
        kind => primitive_type(kind).to_owned(),
    }
}

fn named_type(value: &str) -> String {
    if is_primitive(value) {
        primitive_type(ContractType::parse(value)).to_owned()
    } else {
        value.to_owned()
    }
}

fn primitive_type(kind: ContractType) -> &'static str {
    match kind {
        ContractType::Id | ContractType::String | ContractType::Timestamp | ContractType::Bytes => {
            "str"
        }
        ContractType::Boolean => "bool",
        ContractType::Integer => "int",
        ContractType::Number => "float",
        _ => "Any",
    }
}

/// `entityIds` → `entity_ids`; a Python keyword gets a trailing `_`.
fn identifier(value: &str) -> String {
    let identifier = split_identifier(value).join("_").to_ascii_lowercase();
    if matches!(
        identifier.as_str(),
        "and"
            | "as"
            | "assert"
            | "async"
            | "await"
            | "break"
            | "class"
            | "continue"
            | "def"
            | "del"
            | "elif"
            | "else"
            | "except"
            | "finally"
            | "for"
            | "from"
            | "global"
            | "if"
            | "import"
            | "in"
            | "is"
            | "lambda"
            | "nonlocal"
            | "not"
            | "or"
            | "pass"
            | "raise"
            | "return"
            | "try"
            | "while"
            | "with"
            | "yield"
            | "none"
            | "true"
            | "false"
    ) {
        format!("{identifier}_")
    } else {
        identifier
    }
}
