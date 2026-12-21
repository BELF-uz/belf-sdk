use std::sync::LazyLock;

use regex::Regex;

use super::codegen::{
    header, screaming_snake, snake, sorted_commands, sorted_dependencies, sorted_events,
    split_identifier,
};
use super::{Binding, ImportReference, LanguagePack, RuntimeTarget, Tool};
use crate::contract::{ContractField, ContractType, ModuleContract};
use crate::manifest::ModuleManifest;
use crate::templates::TemplateAsset;

pub(super) static PACK: LanguagePack = LanguagePack {
    id: "rust",
    source_extensions: &["rs"],
    entrypoint_extensions: &["rs"],
    build_cache_directories: &["target"],
    toolchain: &[
        Tool {
            name: "cargo",
            version_arguments: &["--version"],
        },
        Tool {
            name: "rustc",
            version_arguments: &["--version"],
        },
    ],
    binding: Some(Binding {
        file_name: "contracts.rs",
        generate,
    }),
    scan_imports: Some(scan_imports),
    runtimes: &[RuntimeTarget {
        kind: "wasm",
        entrypoint: "dist/{{module_id}}.wasm",
        test_commands: &["cargo test"],
        service: TemplateAsset {
            path: "services/{{module_id}}-service.rs",
            contents: "pub const MODULE_ID: &str = \"{{module_id}}\";\n",
        },
        http_adapter: None,
        project: &[],
    }],
    resources: None,
};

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
