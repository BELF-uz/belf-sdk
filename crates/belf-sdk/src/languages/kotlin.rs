//! Kotlin modules run on the JVM like Java modules: the host's `java` starts
//! a jar that bundles the Kotlin runtime and the module's dependencies. Maven
//! downloads the Kotlin compiler, so only `java` and `mvn` are needed. Files
//! use the Java naming and package rules, so the import checks are shared.
//!
//! Generated contracts are `@Serializable` data classes for
//! kotlinx.serialization. They are top-level declarations, so they never
//! clash with the Java binding's `Contracts` class in the same package.

use super::codegen::{commented_header, sorted_commands, sorted_events};
use super::java::{file_stem, package, scan_imports};
use super::{
    Binding, LanguagePack, ResourceFiles, ResourceNames, ResourceTemplates, RuntimeTarget,
    SourceFile, Tool,
};
use crate::contract::{ContractField, ContractType, ModuleContract};
use crate::manifest::ModuleManifest;
use crate::templates::TemplateAsset;

pub(super) static PACK: LanguagePack = LanguagePack {
    id: "kotlin",
    source_extensions: &["kt"],
    entrypoint_extensions: &["kt"],
    build_cache_directories: &["target"],
    test_file_suffixes: &["Test.kt", "Tests.kt"],
    toolchain: &[
        Tool {
            name: "java",
            version_arguments: &["--version"],
            windows_alternatives: &[],
        },
        Tool {
            name: "mvn",
            version_arguments: &["--version"],
            windows_alternatives: &[],
        },
    ],
    binding: Some(Binding {
        file_name: "Contracts.kt",
        generate,
    }),
    scan_imports: Some(scan_imports),
    runtimes: &[RuntimeTarget {
        kind: "native",
        entrypoint: "bin/{{module_id}}.jar",
        executable_entrypoint: false,
        test_commands: &[
            "mvn --batch-mode --quiet verify",
            "java -jar bin/{{module_id}}.jar --self-test",
        ],
        service: TemplateAsset {
            path: "services/{{pascal_id}}Service.kt",
            contents: include_str!(
                "../../../../templates/native-kotlin/services/ModuleService.kt.tmpl"
            ),
        },
        http_adapter: None,
        project: &[
            TemplateAsset {
                path: "pom.xml",
                contents: include_str!("../../../../templates/native-kotlin/pom.xml.tmpl"),
            },
            TemplateAsset {
                path: "runtime/Main.kt",
                contents: include_str!("../../../../templates/native-kotlin/runtime/Main.kt.tmpl"),
            },
            TemplateAsset {
                path: "runtime/Protocol.kt",
                contents: include_str!(
                    "../../../../templates/native-kotlin/runtime/Protocol.kt.tmpl"
                ),
            },
            TemplateAsset {
                path: "tests/integration/RuntimeTest.kt",
                contents: include_str!(
                    "../../../../templates/native-kotlin/tests/integration/RuntimeTest.kt.tmpl"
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

fn route(names: &ResourceNames<'_>) -> ResourceFiles {
    let ResourceNames {
        module_id,
        name,
        type_name,
        ..
    } = names;
    let package = package(module_id);
    let service = file_stem(module_id, name, "service");
    let route = file_stem(module_id, name, "route");
    vec![
        SourceFile {
            path: format!("services/{service}.kt"),
            contents: format!(
                r#"package {package}.services

import {package}.contracts.{type_name}Input
import {package}.contracts.{type_name}Result

/** The `{module_id}.{name}` command. */
object {service} {{
    /** Runs the command for the organization in [input]. */
    fun execute(input: {type_name}Input): {type_name}Result = {type_name}Result(emptyList())
}}
"#
            ),
        },
        SourceFile {
            path: format!("adapters/http/{route}.kt"),
            contents: format!(
                r#"package {package}.adapters.http

import {package}.contracts.{type_name}Input
import {package}.contracts.{type_name}Result
import {package}.services.{service}

/** The HTTP route of the `{module_id}.{name}` command. */
object {route} {{
    /** The authenticated caller of the route. */
    data class Context(val organizationId: String, val actorId: String)

    /**
     * Host checks, run in the required order: organization, module, permission,
     * contract.
     */
    interface Guards<R> {{
        fun organization(request: R): Context

        fun moduleEnabled(organizationId: String, moduleId: String)

        fun permission(organizationId: String, actorId: String, permission: String)

        fun contract(request: R, contractName: String): {type_name}Input
    }}

    /** Handles one `{module_id}.{name}` request. */
    fun <R> invoke(guards: Guards<R>, request: R): {type_name}Result {{
        val context = guards.organization(request)
        guards.moduleEnabled(context.organizationId, "{module_id}")
        guards.permission(context.organizationId, context.actorId, "{module_id}.{name}")
        val input = guards
            .contract(request, "{type_name}Input")
            .copy(organizationId = context.organizationId)
        return {service}.execute(input)
    }}
}}
"#
            ),
        },
    ]
    .into()
}

fn event(names: &ResourceNames<'_>) -> ResourceFiles {
    let ResourceNames {
        module_id, name, ..
    } = names;
    let package = package(module_id);
    let publisher = file_stem(module_id, name, "publisher");
    vec![SourceFile {
        path: format!("services/{publisher}.kt"),
        contents: format!(
            r#"package {package}.services

/** Publishes the `{module_id}.{name}` event. */
object {publisher} {{
    const val NAME = "{module_id}.{name}"

    /** One event. Its payload carries only the entity ID. */
    data class Event(
        val id: String,
        val name: String,
        val entityId: String,
        val idempotencyKey: String,
    )

    /** Stores events and delivers them after the transaction commits. */
    fun interface Outbox {{
        fun publishAfterCommit(event: Event)
    }}

    /** Records the event in the outbox. */
    fun publish(outbox: Outbox, eventId: String, entityId: String) {{
        outbox.publishAfterCommit(Event(eventId, NAME, entityId, eventId))
    }}
}}
"#
        ),
    }]
    .into()
}

fn handler(names: &ResourceNames<'_>) -> ResourceFiles {
    let ResourceNames {
        module_id, name, ..
    } = names;
    let package = package(module_id);
    let service = file_stem(module_id, name, "handler-service");
    let adapter = file_stem(module_id, name, "handler");
    vec![
        SourceFile {
            path: format!("services/{service}.kt"),
            contents: format!(
                r#"package {package}.services

/** Handles one subscribed event, at most once per idempotency key. */
object {service} {{
    /** Remembers which deliveries were already handled. */
    fun interface ProcessedEventStore {{
        /** Records the idempotency key; returns false if it was already claimed. */
        fun claim(idempotencyKey: String): Boolean
    }}

    /** The outcome of handling one delivery. */
    data class Result(val duplicate: Boolean, val entityId: String)

    fun handle(store: ProcessedEventStore, idempotencyKey: String, entityId: String): Result =
        Result(duplicate = !store.claim(idempotencyKey), entityId = entityId)
}}
"#
            ),
        },
        SourceFile {
            path: format!("adapters/events/{adapter}.kt"),
            contents: format!(
                r#"package {package}.adapters.events

import {package}.services.{service}

/** The host entrypoint of the subscribed event. */
object {adapter} {{
    fun handle(
        store: {service}.ProcessedEventStore,
        idempotencyKey: String,
        entityId: String,
    ): {service}.Result = {service}.handle(store, idempotencyKey, entityId)
}}
"#
            ),
        },
    ]
    .into()
}

fn job(names: &ResourceNames<'_>) -> ResourceFiles {
    let ResourceNames {
        module_id, name, ..
    } = names;
    let package = package(module_id);
    let service = file_stem(module_id, name, "job-service");
    let adapter = file_stem(module_id, name, "job");
    vec![
        SourceFile {
            path: format!("services/{service}.kt"),
            contents: format!(
                r#"package {package}.services

/** The scheduled `{module_id}.{name}` job. */
object {service} {{
    /** The outcome of one scheduled run. */
    data class Result(val moduleId: String, val organizationId: String)

    /** Runs the job for one organization. */
    fun run(organizationId: String): Result = Result("{module_id}", organizationId)
}}
"#
            ),
        },
        SourceFile {
            path: format!("adapters/jobs/{adapter}.kt"),
            contents: format!(
                r#"package {package}.adapters.jobs

import {package}.services.{service}

/** The host entrypoint of the scheduled job. */
object {adapter} {{
    fun run(organizationId: String): {service}.Result = {service}.run(organizationId)
}}
"#
            ),
        },
    ]
    .into()
}

/// Top-level `@Serializable` data classes plus `MODULE_ID`, `COMMANDS` and
/// `EVENTS`. Properties keep the contract's names, a keyword in backticks, so
/// the JSON names need no annotations. Optional fields default to `null`; a
/// type without fields is a `data object`.
fn generate(_manifest: &ModuleManifest, contract: &ModuleContract, source_hash: &str) -> String {
    let untyped = contract
        .types
        .values()
        .flat_map(|definition| definition.fields.values())
        .any(|field| field_type(field).contains("JsonElement"));
    let mut output = commented_header("//", source_hash);
    output.push_str(&format!(
        "package {}.contracts\n\nimport kotlinx.serialization.Serializable\n",
        package(contract.module_id.as_str())
    ));
    if untyped {
        output.push_str("import kotlinx.serialization.json.JsonElement\n");
    }
    output.push_str(&format!(
        "\nconst val MODULE_ID: String = \"{}\"\n",
        contract.module_id
    ));

    for (name, definition) in &contract.types {
        if definition.fields.is_empty() {
            output.push_str(&format!("\n@Serializable\ndata object {name}\n"));
            continue;
        }
        output.push_str(&format!("\n@Serializable\ndata class {name}(\n"));
        for (field_name, field) in &definition.fields {
            let default = if field.required { "" } else { " = null" };
            output.push_str(&format!(
                "    val {}: {}{default},\n",
                identifier(field_name),
                field_type(field)
            ));
        }
        output.push_str(")\n");
    }

    output.push_str(
        "\n/** The input and output type names of each command. */\nval COMMANDS: Map<String, Pair<String, String>> = mapOf(",
    );
    for command in sorted_commands(contract) {
        output.push_str(&format!(
            "\n    \"{}\" to (\"{}\" to \"{}\"),",
            command.id, command.input, command.output
        ));
    }
    output.push_str(
        "\n)\n\n/** The payload type name of each event. */\nval EVENTS: Map<String, String> = mapOf(",
    );
    for event in sorted_events(contract) {
        output.push_str(&format!("\n    \"{}\" to \"{}\",", event.id, event.payload));
    }
    output.push_str("\n)\n");
    output
}

fn field_type(field: &ContractField) -> String {
    let kind = match field.kind {
        ContractType::Reference => field
            .reference
            .clone()
            .unwrap_or_else(|| "JsonElement".to_owned()),
        ContractType::Array => format!(
            "List<{}>",
            named_type(field.items.as_deref().unwrap_or("JsonElement"))
        ),
        kind => scalar_type(kind).to_owned(),
    };
    if field.required {
        kind
    } else {
        format!("{kind}?")
    }
}

fn named_type(value: &str) -> String {
    match ContractType::parse(value) {
        ContractType::Reference | ContractType::Array | ContractType::Unsupported => {
            value.to_owned()
        }
        kind => scalar_type(kind).to_owned(),
    }
}

fn scalar_type(kind: ContractType) -> &'static str {
    match kind {
        ContractType::Id | ContractType::String | ContractType::Timestamp | ContractType::Bytes => {
            "String"
        }
        ContractType::Boolean => "Boolean",
        ContractType::Integer => "Long",
        ContractType::Number => "Double",
        _ => "JsonElement",
    }
}

/// A Kotlin hard keyword is quoted in backticks, which keeps its name.
fn identifier(value: &str) -> String {
    if matches!(
        value,
        "as" | "break"
            | "class"
            | "continue"
            | "do"
            | "else"
            | "false"
            | "for"
            | "fun"
            | "if"
            | "in"
            | "interface"
            | "is"
            | "null"
            | "object"
            | "package"
            | "return"
            | "super"
            | "this"
            | "throw"
            | "true"
            | "try"
            | "typealias"
            | "typeof"
            | "val"
            | "var"
            | "when"
            | "while"
    ) {
        format!("`{value}`")
    } else {
        value.to_owned()
    }
}
