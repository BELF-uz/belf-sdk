//! Go has contract bindings and import checks; it cannot be scaffolded yet.

use std::sync::LazyLock;

use regex::Regex;

use super::codegen::{
    header, pascal_identifier, snake, sorted_commands, sorted_dependencies, sorted_events,
};
use super::{Binding, ImportReference, LanguagePack, Tool};
use crate::contract::{ContractField, ContractType, ModuleContract};
use crate::manifest::ModuleManifest;

pub(super) static PACK: LanguagePack = LanguagePack {
    id: "go",
    source_extensions: &["go"],
    entrypoint_extensions: &["go"],
    build_cache_directories: &[],
    toolchain: &[Tool {
        name: "go",
        version_arguments: &["version"],
    }],
    binding: Some(Binding {
        file_name: "contracts.go",
        generate,
    }),
    scan_imports: Some(scan_imports),
    runtimes: &[],
    resources: None,
};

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
