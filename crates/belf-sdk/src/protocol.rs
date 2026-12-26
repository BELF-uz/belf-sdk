use chrono::DateTime;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::{ContractField, ContractType, ModuleContract, ModuleId, ValidationReport};

pub use belf_module_protocol::MessageKind;

pub const PROTOCOL_SCHEMA: &str = include_str!("../../../protocol/module-protocol-v1.schema.json");

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProtocolEnvelope {
    pub protocol_version: u32,
    pub message_id: String,
    pub module_id: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_non_null"
    )]
    pub organization_id: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_non_null"
    )]
    pub device_id: Option<String>,
    pub kind: MessageKind,
    pub name: String,
    pub timestamp: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_non_null"
    )]
    pub idempotency_key: Option<String>,
    pub payload: Value,
}

/// Absent optional fields are omitted, never written as `null`: the protocol
/// schema and the native host reject `null` for these fields.
fn deserialize_optional_non_null<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    String::deserialize(deserializer).map(Some)
}

impl ProtocolEnvelope {
    pub fn schema() -> serde_json::Value {
        serde_json::from_str(PROTOCOL_SCHEMA).expect("bundled protocol schema must be valid JSON")
    }

    pub fn validate(&self) -> ValidationReport {
        let mut report = ValidationReport::default();

        if self.protocol_version != 1 {
            report.error(
                "BELF-PROTOCOL-VERSION-UNSUPPORTED",
                "protocolVersion",
                "protocolVersion must be 1",
            );
        }
        if !is_opaque_id(&self.message_id) {
            report.error(
                "BELF-PROTOCOL-MESSAGE-ID",
                "messageId",
                "messageId must be a safe opaque identifier",
            );
        }
        if ModuleId::parse(&self.module_id).is_err() {
            report.error(
                "BELF-PROTOCOL-MODULE-ID",
                "moduleId",
                "moduleId must be a canonical BELF module ID",
            );
        }

        let organization_required = matches!(
            self.kind,
            MessageKind::Command | MessageKind::Result | MessageKind::Event
        );
        match self.organization_id.as_deref() {
            Some(value) if !is_opaque_id(value) => report.error(
                "BELF-PROTOCOL-ORGANIZATION-ID",
                "organizationId",
                "organizationId must be a safe opaque identifier",
            ),
            None if organization_required => report.error(
                "BELF-PROTOCOL-ORGANIZATION-ID",
                "organizationId",
                "organizationId is required for command, result, and event messages",
            ),
            _ => {}
        }

        if let Some(value) = self.device_id.as_deref()
            && !is_opaque_id(value)
        {
            report.error(
                "BELF-PROTOCOL-DEVICE-ID",
                "deviceId",
                "deviceId must be a safe opaque identifier",
            );
        }

        if DateTime::parse_from_rfc3339(&self.timestamp).is_err() {
            report.error(
                "BELF-PROTOCOL-TIMESTAMP",
                "timestamp",
                "timestamp must be RFC 3339",
            );
        }

        let idempotency_required = matches!(self.kind, MessageKind::Command | MessageKind::Event);
        match self.idempotency_key.as_deref() {
            Some(value) if !is_opaque_id(value) => report.error(
                "BELF-PROTOCOL-IDEMPOTENCY",
                "idempotencyKey",
                "idempotencyKey must be a safe opaque identifier",
            ),
            None if idempotency_required => report.error(
                "BELF-PROTOCOL-IDEMPOTENCY",
                "idempotencyKey",
                "idempotencyKey is required for command and event messages",
            ),
            _ => {}
        }

        if self.kind != MessageKind::Health {
            let expected_prefix = format!("{}.", self.module_id);
            if !self.name.starts_with(&expected_prefix) {
                report.error(
                    "BELF-PROTOCOL-NAME",
                    "name",
                    format!("message name must start with `{expected_prefix}`"),
                );
            }
        }

        if self.kind == MessageKind::Event && !is_id_only_event_payload(&self.payload) {
            report.error(
                "BELF-PROTOCOL-EVENT-ID-ONLY",
                "payload",
                "event payload must contain only ID or ID-array fields",
            );
        }

        report
    }

    pub fn validate_against(&self, contract: &ModuleContract) -> ValidationReport {
        let mut report = self.validate();
        if self.module_id != contract.module_id.as_str() {
            report.error(
                "BELF-PROTOCOL-CONTRACT",
                "moduleId",
                format!(
                    "message module `{}` does not match contract module `{}`",
                    self.module_id, contract.module_id
                ),
            );
            return report;
        }

        let type_name = match self.kind {
            MessageKind::Command | MessageKind::Result => {
                match contract
                    .commands
                    .iter()
                    .find(|command| command.id == self.name)
                {
                    Some(command) if self.kind == MessageKind::Command => {
                        Some(command.input.as_str())
                    }
                    Some(command) => Some(command.output.as_str()),
                    None => {
                        report.error(
                            "BELF-PROTOCOL-CONTRACT",
                            "name",
                            format!(
                                "command `{}` is not declared by the module contract",
                                self.name
                            ),
                        );
                        None
                    }
                }
            }
            MessageKind::Event => {
                match contract.events.iter().find(|event| event.id == self.name) {
                    Some(event) => Some(event.payload.as_str()),
                    None => {
                        report.error(
                            "BELF-PROTOCOL-CONTRACT",
                            "name",
                            format!(
                                "event `{}` is not declared by the module contract",
                                self.name
                            ),
                        );
                        None
                    }
                }
            }
            MessageKind::Error | MessageKind::Health => None,
        };
        if let Some(type_name) = type_name {
            validate_named_payload(contract, type_name, &self.payload, "payload", &mut report);
        }
        report
    }
}

impl From<&ProtocolEnvelope> for belf_module_protocol::ProtocolEnvelope {
    fn from(envelope: &ProtocolEnvelope) -> Self {
        Self {
            protocol_version: envelope.protocol_version,
            message_id: envelope.message_id.clone(),
            module_id: envelope.module_id.clone(),
            organization_id: envelope.organization_id.clone(),
            device_id: envelope.device_id.clone(),
            kind: envelope.kind,
            name: envelope.name.clone(),
            timestamp: envelope.timestamp.clone(),
            idempotency_key: envelope.idempotency_key.clone(),
            payload: envelope.payload.clone(),
        }
    }
}

impl From<belf_module_protocol::ProtocolEnvelope> for ProtocolEnvelope {
    fn from(envelope: belf_module_protocol::ProtocolEnvelope) -> Self {
        Self {
            protocol_version: envelope.protocol_version,
            message_id: envelope.message_id,
            module_id: envelope.module_id,
            organization_id: envelope.organization_id,
            device_id: envelope.device_id,
            kind: envelope.kind,
            name: envelope.name,
            timestamp: envelope.timestamp,
            idempotency_key: envelope.idempotency_key,
            payload: envelope.payload,
        }
    }
}

fn validate_named_payload(
    contract: &ModuleContract,
    type_name: &str,
    value: &Value,
    path: &str,
    report: &mut ValidationReport,
) {
    let Some(definition) = contract.types.get(type_name) else {
        report.error(
            "BELF-PROTOCOL-CONTRACT",
            path,
            format!("payload type `{type_name}` is not declared"),
        );
        return;
    };
    let Some(object) = value.as_object() else {
        report.error(
            "BELF-PROTOCOL-CONTRACT",
            path,
            format!("payload for `{type_name}` must be an object"),
        );
        return;
    };
    for (field_name, field) in &definition.fields {
        let field_path = format!("{path}.{field_name}");
        match object.get(field_name) {
            Some(value) => validate_field_value(contract, field, value, &field_path, report),
            None if field.required => report.error(
                "BELF-PROTOCOL-CONTRACT",
                field_path,
                "required payload field is missing",
            ),
            None => {}
        }
    }
    for field_name in object.keys() {
        if !definition.fields.contains_key(field_name) {
            report.error(
                "BELF-PROTOCOL-CONTRACT",
                format!("{path}.{field_name}"),
                "payload field is not declared by the named contract type",
            );
        }
    }
}

fn validate_field_value(
    contract: &ModuleContract,
    field: &ContractField,
    value: &Value,
    path: &str,
    report: &mut ValidationReport,
) {
    let valid = match field.kind {
        ContractType::Id => value.as_str().is_some_and(is_opaque_id),
        ContractType::String | ContractType::Bytes => value.is_string(),
        ContractType::Boolean => value.is_boolean(),
        ContractType::Integer => value.as_i64().is_some() || value.as_u64().is_some(),
        ContractType::Number => value.is_number(),
        ContractType::Timestamp => value
            .as_str()
            .is_some_and(|timestamp| DateTime::parse_from_rfc3339(timestamp).is_ok()),
        ContractType::Json => true,
        ContractType::Reference => {
            if let Some(reference) = field.reference.as_deref() {
                validate_named_payload(contract, reference, value, path, report);
                return;
            }
            false
        }
        ContractType::Array => {
            let Some(items) = value.as_array() else {
                report.error(
                    "BELF-PROTOCOL-CONTRACT",
                    path,
                    "payload field must be an array",
                );
                return;
            };
            let Some(item_type) = field.items.as_deref() else {
                return;
            };
            for (index, item) in items.iter().enumerate() {
                validate_array_item(
                    contract,
                    item_type,
                    item,
                    &format!("{path}[{index}]"),
                    report,
                );
            }
            return;
        }
        ContractType::Unsupported => false,
    };
    if !valid {
        report.error(
            "BELF-PROTOCOL-CONTRACT",
            path,
            format!(
                "payload value does not match contract type `{}`",
                field.raw_kind
            ),
        );
    }
}

fn validate_array_item(
    contract: &ModuleContract,
    item_type: &str,
    value: &Value,
    path: &str,
    report: &mut ValidationReport,
) {
    let valid = match ContractType::parse(item_type) {
        ContractType::Id => value.as_str().is_some_and(is_opaque_id),
        ContractType::String | ContractType::Bytes => value.is_string(),
        ContractType::Boolean => value.is_boolean(),
        ContractType::Integer => value.as_i64().is_some() || value.as_u64().is_some(),
        ContractType::Number => value.is_number(),
        ContractType::Timestamp => value
            .as_str()
            .is_some_and(|timestamp| DateTime::parse_from_rfc3339(timestamp).is_ok()),
        ContractType::Json => true,
        ContractType::Reference | ContractType::Array | ContractType::Unsupported => {
            if contract.types.contains_key(item_type) {
                validate_named_payload(contract, item_type, value, path, report);
                return;
            }
            false
        }
    };
    if !valid {
        report.error(
            "BELF-PROTOCOL-CONTRACT",
            path,
            format!("array item does not match contract type `{item_type}`"),
        );
    }
}

fn is_opaque_id(value: &str) -> bool {
    (1..=160).contains(&value.len())
        && value
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && value.bytes().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, b'_' | b'-' | b'.' | b':')
        })
}

fn is_id_only_event_payload(payload: &Value) -> bool {
    let Some(fields) = payload.as_object() else {
        return false;
    };
    fields.iter().all(|(name, value)| {
        if name.ends_with("Id") {
            value.as_str().is_some_and(is_opaque_id)
        } else if name.ends_with("Ids") {
            value.as_array().is_some_and(|items| {
                items
                    .iter()
                    .all(|item| item.as_str().is_some_and(is_opaque_id))
            })
        } else {
            false
        }
    })
}
