//! Java modules run as a native process under the host's `java`, from a jar
//! that bundles their dependencies, like a C# module under `dotnet`. A public
//! Java class must be named like its file, so files are named in PascalCase.
//! Maven builds the module from the BELF layout instead of `src/main/java`.

use std::sync::LazyLock;

use regex::Regex;

use super::codegen::{commented_header, pascal, pascal_identifier, sorted_commands, sorted_events};
use super::{
    Binding, ImportReference, LanguagePack, ResourceFiles, ResourceNames, ResourceTemplates,
    RuntimeTarget, SourceFile, Tool,
};
use crate::contract::{ContractField, ContractType, ModuleContract};
use crate::manifest::ModuleManifest;
use crate::templates::TemplateAsset;

pub(super) static PACK: LanguagePack = LanguagePack {
    id: "java",
    source_extensions: &["java"],
    entrypoint_extensions: &["java"],
    build_cache_directories: &["target"],
    test_file_suffixes: &["Test.java", "Tests.java"],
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
        file_name: "Contracts.java",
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
            path: "services/{{pascal_id}}Service.java",
            contents: include_str!(
                "../../../../templates/native-java/services/ModuleService.java.tmpl"
            ),
        },
        http_adapter: None,
        project: &[
            TemplateAsset {
                path: "pom.xml",
                contents: include_str!("../../../../templates/native-java/pom.xml.tmpl"),
            },
            TemplateAsset {
                path: "runtime/Main.java",
                contents: include_str!("../../../../templates/native-java/runtime/Main.java.tmpl"),
            },
            TemplateAsset {
                path: "runtime/Protocol.java",
                contents: include_str!(
                    "../../../../templates/native-java/runtime/Protocol.java.tmpl"
                ),
            },
            TemplateAsset {
                path: "tests/integration/RuntimeTest.java",
                contents: include_str!(
                    "../../../../templates/native-java/tests/integration/RuntimeTest.java.tmpl"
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

/// `billing-sync`, `list-invoices`, `route` → `BillingSyncListInvoicesRoute`.
pub(super) fn file_stem(module_id: &str, name: &str, role: &str) -> String {
    format!("{}{}{}", pascal(module_id), pascal(name), pascal(role))
}

/// The Java package of a module: `uz.belf.modules.<id without '-'>`.
pub(super) fn package(module_id: &str) -> String {
    format!("uz.belf.modules.{}", module_id.replace('-', ""))
}

/// Java names a module by package, `uz.belf.modules.<id without '-'>`, so the
/// package is mapped back to a known module ID. A package that matches none
/// of them is reported as `unknown-java-module`.
pub(super) fn scan_imports(source: &str, modules: &[&str]) -> Vec<ImportReference> {
    static IMPORT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\buz\.belf\.modules\.(?P<module>[a-z][a-z0-9]*)\.(?P<path>[a-z][a-z0-9]*)")
            .expect("Java module import regex is valid")
    });
    IMPORT
        .captures_iter(source)
        .map(|captures| {
            let flat = &captures["module"];
            let owner = modules
                .iter()
                .rev()
                .find(|module| module.replace('-', "") == flat)
                .copied()
                .unwrap_or("unknown-java-module");
            ImportReference {
                owner: owner.to_owned(),
                path: captures["path"].to_owned(),
            }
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
    let package = package(module_id);
    let service = file_stem(module_id, name, "service");
    let route = file_stem(module_id, name, "route");
    vec![
        SourceFile {
            path: format!("services/{service}.java"),
            contents: format!(
                "package {package}.services;\n\nimport java.util.List;\nimport {package}.contracts.Contracts.{type_name}Input;\nimport {package}.contracts.Contracts.{type_name}Result;\n\n/** The {{@code {module_id}.{name}}} command. */\npublic final class {service} {{\n    private {service}() {{}}\n\n    /** Runs the command for the organization in {{@code input}}. */\n    public static {type_name}Result execute({type_name}Input input) {{\n        return new {type_name}Result(List.of());\n    }}\n}}\n"
            ),
        },
        SourceFile {
            path: format!("adapters/http/{route}.java"),
            contents: format!(
                "package {package}.adapters.http;\n\nimport {package}.contracts.Contracts.{type_name}Input;\nimport {package}.contracts.Contracts.{type_name}Result;\nimport {package}.services.{service};\n\n/** The HTTP route of the {{@code {module_id}.{name}}} command. */\npublic final class {route} {{\n    /** The authenticated caller of the route. */\n    public record Context(String organizationId, String actorId) {{}}\n\n    /**\n     * Host checks, run in the required order: organization, module, permission,\n     * contract.\n     */\n    public interface Guards<R> {{\n        Context organization(R request) throws Exception;\n\n        void moduleEnabled(String organizationId, String moduleId) throws Exception;\n\n        void permission(String organizationId, String actorId, String permission) throws Exception;\n\n        {type_name}Input contract(R request, String contractName) throws Exception;\n    }}\n\n    private {route}() {{}}\n\n    /** Handles one {{@code {module_id}.{name}}} request. */\n    public static <R> {type_name}Result invoke(Guards<R> guards, R request) throws Exception {{\n        Context context = guards.organization(request);\n        guards.moduleEnabled(context.organizationId(), \"{module_id}\");\n        guards.permission(context.organizationId(), context.actorId(), \"{module_id}.{name}\");\n        {type_name}Input input = guards.contract(request, \"{type_name}Input\")\n                .withOrganizationId(context.organizationId());\n        return {service}.execute(input);\n    }}\n}}\n"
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
        path: format!("services/{publisher}.java"),
        contents: format!(
            "package {package}.services;\n\n/** Publishes the {{@code {module_id}.{name}}} event. */\npublic final class {publisher} {{\n    public static final String NAME = \"{module_id}.{name}\";\n\n    /** One event. Its payload carries only the entity ID. */\n    public record Event(String id, String name, String entityId, String idempotencyKey) {{}}\n\n    /** Stores events and delivers them after the transaction commits. */\n    public interface Outbox {{\n        void publishAfterCommit(Event event) throws Exception;\n    }}\n\n    private {publisher}() {{}}\n\n    /** Records the event in the outbox. */\n    public static void publish(Outbox outbox, String eventId, String entityId) throws Exception {{\n        outbox.publishAfterCommit(new Event(eventId, NAME, entityId, eventId));\n    }}\n}}\n"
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
            path: format!("services/{service}.java"),
            contents: format!(
                "package {package}.services;\n\n/** Handles one subscribed event, at most once per idempotency key. */\npublic final class {service} {{\n    /** Remembers which deliveries were already handled. */\n    public interface ProcessedEventStore {{\n        /** Records the idempotency key; returns false if it was already claimed. */\n        boolean claim(String idempotencyKey) throws Exception;\n    }}\n\n    /** The outcome of handling one delivery. */\n    public record Result(boolean duplicate, String entityId) {{}}\n\n    private {service}() {{}}\n\n    public static Result handle(ProcessedEventStore store, String idempotencyKey, String entityId)\n            throws Exception {{\n        return new Result(!store.claim(idempotencyKey), entityId);\n    }}\n}}\n"
            ),
        },
        SourceFile {
            path: format!("adapters/events/{adapter}.java"),
            contents: format!(
                "package {package}.adapters.events;\n\nimport {package}.services.{service};\n\n/** The host entrypoint of the subscribed event. */\npublic final class {adapter} {{\n    private {adapter}() {{}}\n\n    public static {service}.Result handle(\n            {service}.ProcessedEventStore store, String idempotencyKey, String entityId)\n            throws Exception {{\n        return {service}.handle(store, idempotencyKey, entityId);\n    }}\n}}\n"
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
            path: format!("services/{service}.java"),
            contents: format!(
                "package {package}.services;\n\n/** The scheduled {{@code {module_id}.{name}}} job. */\npublic final class {service} {{\n    /** The outcome of one scheduled run. */\n    public record Result(String moduleId, String organizationId) {{}}\n\n    private {service}() {{}}\n\n    /** Runs the job for one organization. */\n    public static Result run(String organizationId) {{\n        return new Result(\"{module_id}\", organizationId);\n    }}\n}}\n"
            ),
        },
        SourceFile {
            path: format!("adapters/jobs/{adapter}.java"),
            contents: format!(
                "package {package}.adapters.jobs;\n\nimport {package}.services.{service};\n\n/** The host entrypoint of the scheduled job. */\npublic final class {adapter} {{\n    private {adapter}() {{}}\n\n    public static {service}.Result run(String organizationId) {{\n        return {service}.run(organizationId);\n    }}\n}}\n"
            ),
        },
    ]
    .into()
}

/// Records nested in a `Contracts` class. Components keep the contract's
/// camel-case names, so Jackson maps them without annotations; a component
/// renamed from a keyword is annotated with its JSON name. Each record also
/// gets a `withX` copy method per component.
fn generate(_manifest: &ModuleManifest, contract: &ModuleContract, source_hash: &str) -> String {
    let renamed = contract
        .types
        .values()
        .flat_map(|definition| definition.fields.keys())
        .any(|field_name| identifier(field_name) != *field_name);
    let annotation_import = if renamed {
        "import com.fasterxml.jackson.annotation.JsonProperty;\n"
    } else {
        ""
    };
    let mut output = commented_header("//", source_hash);
    output.push_str(&format!(
        "package {}.contracts;\n\n{annotation_import}import java.util.List;\nimport java.util.Map;\n\npublic final class Contracts {{\n    public static final String MODULE_ID = \"{}\";\n\n    private Contracts() {{}}\n",
        package(contract.module_id.as_str()),
        contract.module_id
    ));

    for (name, definition) in &contract.types {
        let components = definition
            .fields
            .iter()
            .map(|(field_name, field)| (identifier(field_name), field_type(field)))
            .collect::<Vec<_>>();
        let parameters = definition
            .fields
            .keys()
            .zip(&components)
            .map(|(field_name, (identifier, kind))| {
                if identifier == field_name {
                    format!("{kind} {identifier}")
                } else {
                    format!("@JsonProperty(\"{field_name}\") {kind} {identifier}")
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        if components.is_empty() {
            output.push_str(&format!("\n    public record {name}() {{}}\n"));
            continue;
        }
        output.push_str(&format!("\n    public record {name}({parameters}) {{\n"));
        for (index, (field_name, _)) in definition.fields.iter().enumerate() {
            let (component, kind) = &components[index];
            let arguments = components
                .iter()
                .map(|(other, _)| other.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            output.push_str(&format!(
                "        public {name} with{}({kind} {component}) {{\n            return new {name}({arguments});\n        }}\n",
                pascal_identifier(field_name)
            ));
            if index + 1 < components.len() {
                output.push('\n');
            }
        }
        output.push_str("    }\n");
    }

    output
        .push_str("\n    public static final Map<String, List<String>> COMMANDS = Map.ofEntries(");
    let commands = sorted_commands(contract)
        .into_iter()
        .map(|command| {
            format!(
                "\n            Map.entry(\"{}\", List.of(\"{}\", \"{}\"))",
                command.id, command.input, command.output
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    output.push_str(&commands);
    output.push_str(");\n\n    public static final Map<String, String> EVENTS = Map.ofEntries(");
    let events = sorted_events(contract)
        .into_iter()
        .map(|event| {
            format!(
                "\n            Map.entry(\"{}\", \"{}\")",
                event.id, event.payload
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    output.push_str(&events);
    output.push_str(");\n}\n");
    output
}

fn field_type(field: &ContractField) -> String {
    match field.kind {
        ContractType::Reference => field
            .reference
            .clone()
            .unwrap_or_else(|| "Object".to_owned()),
        ContractType::Array => format!(
            "List<{}>",
            named_type(field.items.as_deref().unwrap_or("Object"))
        ),
        ContractType::Boolean if field.required => "boolean".to_owned(),
        ContractType::Integer if field.required => "long".to_owned(),
        ContractType::Number if field.required => "double".to_owned(),
        kind => boxed_type(kind).to_owned(),
    }
}

fn named_type(value: &str) -> String {
    match ContractType::parse(value) {
        ContractType::Reference | ContractType::Array | ContractType::Unsupported => {
            value.to_owned()
        }
        kind => boxed_type(kind).to_owned(),
    }
}

fn boxed_type(kind: ContractType) -> &'static str {
    match kind {
        ContractType::Id | ContractType::String | ContractType::Timestamp | ContractType::Bytes => {
            "String"
        }
        ContractType::Boolean => "Boolean",
        ContractType::Integer => "Long",
        ContractType::Number => "Double",
        _ => "Object",
    }
}

/// A contract field name is already a Java identifier unless it is a
/// keyword; a keyword gets a trailing `_` and keeps its name in JSON through
/// `@JsonProperty`.
fn identifier(value: &str) -> String {
    if matches!(
        value,
        "abstract"
            | "assert"
            | "boolean"
            | "break"
            | "byte"
            | "case"
            | "catch"
            | "char"
            | "class"
            | "const"
            | "continue"
            | "default"
            | "do"
            | "double"
            | "else"
            | "enum"
            | "extends"
            | "final"
            | "finally"
            | "float"
            | "for"
            | "goto"
            | "if"
            | "implements"
            | "import"
            | "instanceof"
            | "int"
            | "interface"
            | "long"
            | "native"
            | "new"
            | "package"
            | "private"
            | "protected"
            | "public"
            | "return"
            | "short"
            | "static"
            | "strictfp"
            | "super"
            | "switch"
            | "synchronized"
            | "this"
            | "throw"
            | "throws"
            | "transient"
            | "try"
            | "void"
            | "volatile"
            | "while"
            | "true"
            | "false"
            | "null"
            | "record"
            | "yield"
            | "var"
    ) {
        format!("{value}_")
    } else {
        value.to_owned()
    }
}
