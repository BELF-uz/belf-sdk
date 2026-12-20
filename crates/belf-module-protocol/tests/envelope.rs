use belf_module_protocol::{MessageKind, ProtocolEnvelope};
use serde_json::json;

fn valid_envelope() -> ProtocolEnvelope {
    ProtocolEnvelope {
        protocol_version: 1,
        message_id: "msg_123".to_owned(),
        module_id: "employee-monitoring".to_owned(),
        organization_id: Some("org_123".to_owned()),
        device_id: Some("device_123".to_owned()),
        kind: MessageKind::Command,
        name: "employee-monitoring.status".to_owned(),
        timestamp: "2026-12-20T10:15:30Z".to_owned(),
        idempotency_key: Some("idem_123".to_owned()),
        payload: json!({}),
    }
}

#[test]
fn accepts_a_valid_v1_command() {
    assert!(valid_envelope().validate().is_ok());
}

#[test]
fn rejects_unsupported_versions_and_unsafe_ids() {
    let mut envelope = valid_envelope();
    envelope.protocol_version = 2;
    envelope.message_id = "../message".to_owned();
    envelope.module_id = "Employee_Monitoring".to_owned();

    let violations = envelope.validate().unwrap_err();

    assert!(
        violations
            .iter()
            .any(|violation| violation.code == "BELF-PROTOCOL-VERSION-UNSUPPORTED")
    );
    assert!(
        violations
            .iter()
            .any(|violation| violation.code == "BELF-PROTOCOL-MESSAGE-ID")
    );
    assert!(
        violations
            .iter()
            .any(|violation| violation.code == "BELF-PROTOCOL-MODULE-ID")
    );
}

#[test]
fn commands_require_organization_and_idempotency() {
    let mut envelope = valid_envelope();
    envelope.organization_id = None;
    envelope.idempotency_key = None;

    let violations = envelope.validate().unwrap_err();

    assert!(
        violations
            .iter()
            .any(|violation| violation.path == "organizationId")
    );
    assert!(
        violations
            .iter()
            .any(|violation| violation.path == "idempotencyKey")
    );
}

#[test]
fn events_allow_only_id_fields() {
    let mut envelope = valid_envelope();
    envelope.kind = MessageKind::Event;
    envelope.name = "employee-monitoring.observation-available".to_owned();
    envelope.payload = json!({
        "observationId": "obs_123",
        "artifactIds": ["artifact_1", "artifact_2"]
    });
    assert!(envelope.validate().is_ok());

    envelope.payload = json!({
        "observationId": "obs_123",
        "screenshot": "base64-content"
    });
    let violations = envelope.validate().unwrap_err();
    assert!(
        violations
            .iter()
            .any(|violation| violation.code == "BELF-PROTOCOL-EVENT-ID-ONLY")
    );
}

#[test]
fn rejects_invalid_timestamp_and_wrong_name_prefix() {
    let mut envelope = valid_envelope();
    envelope.timestamp = "yesterday".to_owned();
    envelope.name = "proctoring.status".to_owned();

    let violations = envelope.validate().unwrap_err();

    assert!(
        violations
            .iter()
            .any(|violation| violation.path == "timestamp")
    );
    assert!(violations.iter().any(|violation| violation.path == "name"));
}

#[test]
fn rejects_an_unsafe_device_id() {
    let mut envelope = valid_envelope();
    envelope.device_id = Some("../../device".to_owned());

    let violations = envelope.validate().unwrap_err();

    assert!(
        violations
            .iter()
            .any(|violation| violation.path == "deviceId")
    );
}

#[test]
fn omits_absent_optional_fields_and_rejects_explicit_null() {
    let mut envelope = valid_envelope();
    envelope.kind = MessageKind::Health;
    envelope.name = "ready".to_owned();
    envelope.organization_id = None;
    envelope.device_id = None;
    envelope.idempotency_key = None;

    let encoded = serde_json::to_value(&envelope).unwrap();
    let object = encoded.as_object().unwrap();
    assert!(!object.contains_key("organizationId"));
    assert!(!object.contains_key("deviceId"));
    assert!(!object.contains_key("idempotencyKey"));

    let mut with_null = encoded;
    with_null["organizationId"] = serde_json::Value::Null;
    assert!(serde_json::from_value::<ProtocolEnvelope>(with_null).is_err());
}
