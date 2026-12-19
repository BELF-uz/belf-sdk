use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use semver::Version;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{ModuleId, ValidationReport};

pub const CONTRACT_SCHEMA: &str = include_str!("../../../protocol/module-contract-v1.schema.json");

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModuleContract {
    pub schema_version: u32,
    pub module_id: ModuleId,
    pub version: String,
    pub types: BTreeMap<String, TypeDefinition>,
    pub commands: Vec<CommandContract>,
    pub events: Vec<ContractEvent>,
}

impl ModuleContract {
    pub fn load(path: &Path) -> Result<Self, ContractLoadError> {
        let contents = fs::read_to_string(path).map_err(|source| ContractLoadError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Self::parse(&contents, path, true)
    }

    pub(crate) fn load_without_schema(path: &Path) -> Result<Self, ContractLoadError> {
        let contents = fs::read_to_string(path).map_err(|source| ContractLoadError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Self::parse(&contents, path, false)
    }

    fn parse(
        contents: &str,
        path: &Path,
        validate_schema: bool,
    ) -> Result<Self, ContractLoadError> {
        if validate_schema {
            let raw: serde_json::Value =
                serde_json::from_str(contents).map_err(|source| ContractLoadError::Parse {
                    path: path.to_path_buf(),
                    source,
                })?;
            let violations = crate::schema_validation::validate(&Self::schema(), &raw);
            if !violations.is_empty() {
                return Err(ContractLoadError::Schema {
                    path: path.to_path_buf(),
                    violations: violations.join("; "),
                });
            }
        }
        serde_json::from_str(contents).map_err(|source| ContractLoadError::Parse {
            path: path.to_path_buf(),
            source,
        })
    }

    pub fn schema() -> serde_json::Value {
        serde_json::from_str(CONTRACT_SCHEMA).expect("bundled contract schema must be valid JSON")
    }

    pub fn validate(&self) -> ValidationReport {
        let mut report = ValidationReport::default();
        if self.schema_version != 1 {
            report.error(
                "BELF-CONTRACT-SCHEMA-VERSION",
                "schemaVersion",
                "schemaVersion must be 1",
            );
        }
        if Version::parse(&self.version).is_err() {
            report.error(
                "BELF-CONTRACT-VERSION",
                "version",
                "contract version must be a semantic version",
            );
        }

        for (type_name, definition) in &self.types {
            validate_type_name(type_name, &mut report);
            if is_reserved_generated_type(type_name) {
                report.error(
                    "BELF-CONTRACT-IDENTIFIER-COLLISION",
                    format!("types.{type_name}"),
                    format!("type `{type_name}` collides with a generated helper or language type"),
                );
            }
            let mut generated_field_names = HashSet::new();
            for (field_name, field) in &definition.fields {
                if !is_field_name(field_name) {
                    report.error(
                        "BELF-CONTRACT-FIELD-NAME",
                        format!("types.{type_name}.fields.{field_name}"),
                        "contract field names must be ASCII lowerCamelCase",
                    );
                }
                let generated = go_field_identifier(field_name);
                if !generated_field_names.insert(generated.clone()) {
                    report.error(
                        "BELF-CONTRACT-IDENTIFIER-COLLISION",
                        format!("types.{type_name}.fields.{field_name}"),
                        format!(
                            "field `{field_name}` collides with another field as generated identifier `{generated}`"
                        ),
                    );
                }
                validate_field(type_name, field_name, field, &self.types, &mut report);
            }
        }

        let mut command_ids = HashSet::new();
        for (index, command) in self.commands.iter().enumerate() {
            if !command_ids.insert(command.id.clone()) {
                report.error(
                    "BELF-CONTRACT-COMMAND",
                    format!("commands[{index}].id"),
                    format!("command `{}` must be unique", command.id),
                );
            }
            if !is_owned_contract_id(&self.module_id, &command.id) {
                report.error(
                    "BELF-CONTRACT-ID",
                    format!("commands[{index}].id"),
                    format!(
                        "command `{}` must be `<module-id>.<lowercase-kebab-name>`",
                        command.id
                    ),
                );
            }
            for (direction, type_name) in [
                ("input", command.input.as_str()),
                ("output", command.output.as_str()),
            ] {
                if !self.types.contains_key(type_name) {
                    report.error(
                        "BELF-CONTRACT-REFERENCE",
                        format!("commands[{index}].{direction}"),
                        format!("type `{type_name}` is not defined"),
                    );
                }
            }
        }

        let mut event_ids = HashSet::new();
        for (index, event) in self.events.iter().enumerate() {
            if !event_ids.insert(event.id.clone()) {
                report.error(
                    "BELF-CONTRACT-EVENT",
                    format!("events[{index}].id"),
                    format!("event `{}` must be unique", event.id),
                );
            }
            if !is_owned_contract_id(&self.module_id, &event.id) {
                report.error(
                    "BELF-CONTRACT-ID",
                    format!("events[{index}].id"),
                    format!(
                        "event `{}` must be `<module-id>.<lowercase-kebab-name>`",
                        event.id
                    ),
                );
            }
            if event.idempotency != "required" {
                report.error(
                    "BELF-CONTRACT-EVENT-IDEMPOTENCY",
                    format!("events[{index}].idempotency"),
                    "event idempotency must be required",
                );
            }
            match self.types.get(&event.payload) {
                Some(payload) => {
                    for (field_name, field) in &payload.fields {
                        let is_id = field.kind == ContractType::Id
                            && field.reference.is_none()
                            && field.items.is_none()
                            && field_name.ends_with("Id");
                        let is_id_array = field.kind == ContractType::Array
                            && field.items.as_deref() == Some("id")
                            && field_name.ends_with("Ids");
                        if (!is_id && !is_id_array) || !field.required {
                            report.error(
                                "BELF-CONTRACT-EVENT-ID-ONLY",
                                format!("types.{}.fields.{field_name}", event.payload),
                                "event payload fields must be required IDs or ID arrays",
                            );
                        }
                    }
                }
                None => report.error(
                    "BELF-CONTRACT-REFERENCE",
                    format!("events[{index}].payload"),
                    format!("type `{}` is not defined", event.payload),
                ),
            }
        }

        report
    }
}

fn is_field_name(value: &str) -> bool {
    value.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && value
            .bytes()
            .all(|character| character.is_ascii_alphanumeric())
}

fn is_reserved_generated_type(value: &str) -> bool {
    matches!(
        value,
        "Commands"
            | "Events"
            | "ModuleContract"
            | "ModuleID"
            | "String"
            | "Vec"
            | "Option"
            | "DateTimeOffset"
            | "IReadOnlyList"
    )
}

fn is_owned_contract_id(module_id: &ModuleId, value: &str) -> bool {
    value
        .strip_prefix(&format!("{}.", module_id.as_str()))
        .is_some_and(|local| ModuleId::parse(local).is_ok())
}

fn go_field_identifier(value: &str) -> String {
    let mut words = Vec::new();
    let mut current = String::new();
    for character in value.chars() {
        if character.is_ascii_uppercase() && !current.is_empty() {
            words.push(std::mem::take(&mut current));
            current.push(character.to_ascii_lowercase());
        } else {
            current.push(character);
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    let mut identifier = words
        .into_iter()
        .map(|word| {
            let mut characters = word.chars();
            characters.next().map_or_else(String::new, |first| {
                first.to_ascii_uppercase().to_string() + characters.as_str()
            })
        })
        .collect::<String>();
    if identifier.ends_with("Ids") {
        identifier.truncate(identifier.len() - 3);
        identifier.push_str("IDs");
    } else if identifier.ends_with("Id") {
        identifier.truncate(identifier.len() - 2);
        identifier.push_str("ID");
    }
    identifier
}

fn validate_type_name(type_name: &str, report: &mut ValidationReport) {
    let valid = type_name
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_uppercase)
        && type_name
            .bytes()
            .all(|character| character.is_ascii_alphanumeric());
    if !valid {
        report.error(
            "BELF-CONTRACT-TYPE-NAME",
            format!("types.{type_name}"),
            "contract type names must be ASCII PascalCase",
        );
    }
}

fn validate_field(
    type_name: &str,
    field_name: &str,
    field: &ContractField,
    types: &BTreeMap<String, TypeDefinition>,
    report: &mut ValidationReport,
) {
    let path = format!("types.{type_name}.fields.{field_name}");
    if field.kind == ContractType::Unsupported {
        report.error(
            "BELF-CONTRACT-TYPE-UNSUPPORTED",
            &path,
            format!("field type `{}` is not supported", field.raw_kind),
        );
        return;
    }
    match field.kind {
        ContractType::Reference => match field.reference.as_deref() {
            Some(reference) if types.contains_key(reference) => {}
            Some(reference) => report.error(
                "BELF-CONTRACT-REFERENCE",
                &path,
                format!("type `{reference}` is not defined"),
            ),
            None => report.error(
                "BELF-CONTRACT-REFERENCE",
                &path,
                "reference fields require a reference type",
            ),
        },
        ContractType::Array => match field.items.as_deref() {
            Some(item) if ContractType::parse(item) != ContractType::Unsupported => {}
            Some(item) if types.contains_key(item) => {}
            Some(item) => report.error(
                "BELF-CONTRACT-TYPE-UNSUPPORTED",
                &path,
                format!("array item type `{item}` is not supported"),
            ),
            None => report.error(
                "BELF-CONTRACT-TYPE-UNSUPPORTED",
                &path,
                "array fields require an items type",
            ),
        },
        _ => {
            if field.reference.is_some() || field.items.is_some() {
                report.error(
                    "BELF-CONTRACT-TYPE-OPTIONS",
                    &path,
                    "only reference and array fields accept type options",
                );
            }
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TypeDefinition {
    pub fields: BTreeMap<String, ContractField>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ContractField {
    #[serde(rename = "type")]
    pub raw_kind: String,
    #[serde(skip)]
    pub kind: ContractType,
    pub required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
}

impl<'de> Deserialize<'de> for ContractField {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct RawField {
            #[serde(rename = "type")]
            raw_kind: String,
            required: bool,
            items: Option<String>,
            reference: Option<String>,
        }

        let raw = RawField::deserialize(deserializer)?;
        Ok(Self {
            kind: ContractType::parse(&raw.raw_kind),
            raw_kind: raw.raw_kind,
            required: raw.required,
            items: raw.items,
            reference: raw.reference,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContractType {
    Id,
    String,
    Boolean,
    Integer,
    Number,
    Timestamp,
    Bytes,
    Json,
    Reference,
    Array,
    Unsupported,
}

impl ContractType {
    pub fn parse(value: &str) -> Self {
        match value {
            "id" => Self::Id,
            "string" => Self::String,
            "boolean" => Self::Boolean,
            "integer" => Self::Integer,
            "number" => Self::Number,
            "timestamp" => Self::Timestamp,
            "bytes" => Self::Bytes,
            "json" => Self::Json,
            "reference" => Self::Reference,
            "array" => Self::Array,
            _ => Self::Unsupported,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CommandContract {
    pub id: String,
    pub input: String,
    pub output: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ContractEvent {
    pub id: String,
    pub payload: String,
    pub idempotency: String,
}

#[derive(Debug, Error)]
pub enum ContractLoadError {
    #[error("failed to read contract `{path}`: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to parse contract `{path}`: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("contract `{path}` does not conform to Contract v1: {violations}")]
    Schema { path: PathBuf, violations: String },
}
