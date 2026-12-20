use chrono::DateTime;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MessageKind {
    Command,
    Result,
    Event,
    Error,
    Health,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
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

fn deserialize_optional_non_null<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    String::deserialize(deserializer).map(Some)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProtocolViolation {
    pub code: &'static str,
    pub path: &'static str,
    pub message: String,
}

impl ProtocolEnvelope {
    pub fn validate(&self) -> Result<(), Vec<ProtocolViolation>> {
        let mut violations = Vec::new();

        if self.protocol_version != 1 {
            violation(
                &mut violations,
                "BELF-PROTOCOL-VERSION-UNSUPPORTED",
                "protocolVersion",
                "protocolVersion must be 1",
            );
        }
        if !is_opaque_id(&self.message_id) {
            violation(
                &mut violations,
                "BELF-PROTOCOL-MESSAGE-ID",
                "messageId",
                "messageId must be a safe opaque identifier",
            );
        }
        if !is_canonical_module_id(&self.module_id) {
            violation(
                &mut violations,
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
            Some(value) if !is_opaque_id(value) => violation(
                &mut violations,
                "BELF-PROTOCOL-ORGANIZATION-ID",
                "organizationId",
                "organizationId must be a safe opaque identifier",
            ),
            None if organization_required => violation(
                &mut violations,
                "BELF-PROTOCOL-ORGANIZATION-ID",
                "organizationId",
                "organizationId is required for command, result, and event messages",
            ),
            _ => {}
        }

        if let Some(value) = self.device_id.as_deref()
            && !is_opaque_id(value)
        {
            violation(
                &mut violations,
                "BELF-PROTOCOL-DEVICE-ID",
                "deviceId",
                "deviceId must be a safe opaque identifier",
            );
        }

        if DateTime::parse_from_rfc3339(&self.timestamp).is_err() {
            violation(
                &mut violations,
                "BELF-PROTOCOL-TIMESTAMP",
                "timestamp",
                "timestamp must be RFC 3339",
            );
        }

        let idempotency_required = matches!(self.kind, MessageKind::Command | MessageKind::Event);
        match self.idempotency_key.as_deref() {
            Some(value) if !is_opaque_id(value) => violation(
                &mut violations,
                "BELF-PROTOCOL-IDEMPOTENCY",
                "idempotencyKey",
                "idempotencyKey must be a safe opaque identifier",
            ),
            None if idempotency_required => violation(
                &mut violations,
                "BELF-PROTOCOL-IDEMPOTENCY",
                "idempotencyKey",
                "idempotencyKey is required for command and event messages",
            ),
            _ => {}
        }

        if self.name.is_empty() {
            violation(
                &mut violations,
                "BELF-PROTOCOL-NAME",
                "name",
                "message name must not be empty",
            );
        } else if self.kind != MessageKind::Health {
            let expected_prefix = format!("{}.", self.module_id);
            if !self.name.starts_with(&expected_prefix) {
                violation(
                    &mut violations,
                    "BELF-PROTOCOL-NAME",
                    "name",
                    format!("message name must start with `{expected_prefix}`"),
                );
            }
        }

        if self.kind == MessageKind::Event && !is_id_only_event_payload(&self.payload) {
            violation(
                &mut violations,
                "BELF-PROTOCOL-EVENT-ID-ONLY",
                "payload",
                "event payload must contain only ID or ID-array fields",
            );
        }

        if violations.is_empty() {
            Ok(())
        } else {
            Err(violations)
        }
    }
}

fn violation(
    violations: &mut Vec<ProtocolViolation>,
    code: &'static str,
    path: &'static str,
    message: impl Into<String>,
) {
    violations.push(ProtocolViolation {
        code,
        path,
        message: message.into(),
    });
}

pub fn is_canonical_module_id(value: &str) -> bool {
    let mut segments = value.split('-');
    let Some(first) = segments.next() else {
        return false;
    };
    let valid_first = first.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && first
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
    let valid_rest = segments.all(|segment| {
        !segment.is_empty()
            && segment
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    });
    !value.is_empty() && valid_first && valid_rest
}

fn is_opaque_id(value: &str) -> bool {
    (1..=160).contains(&value.len())
        && value
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b':'))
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
