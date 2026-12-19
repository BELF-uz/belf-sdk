use chrono::DateTime;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{ModuleId, ValidationReport};

pub const PROTOCOL_SCHEMA: &str = include_str!("../../../protocol/module-protocol-v1.schema.json");

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MessageKind {
    Command,
    Result,
    Event,
    Error,
    Health,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProtocolEnvelope {
    pub protocol_version: u32,
    pub message_id: String,
    pub module_id: String,
    pub organization_id: Option<String>,
    pub kind: MessageKind,
    pub name: String,
    pub timestamp: String,
    pub idempotency_key: Option<String>,
    pub payload: Value,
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
