use std::path::Path;

use belf_sdk::{MessageKind, ModuleContract, ProtocolEnvelope};
use serde_json::json;

fn valid_envelope() -> ProtocolEnvelope {
    ProtocolEnvelope {
        protocol_version: 1,
        message_id: "msg_01JFM5QK9K7CX4S9KZ6F8X1W9A".to_owned(),
        module_id: "calendar".to_owned(),
        organization_id: Some("org_01JFM5R25R6G4Y8CJ0M2BXD11K".to_owned()),
        kind: MessageKind::Event,
        name: "calendar.event-created".to_owned(),
        timestamp: "2026-12-19T10:15:30Z".to_owned(),
        idempotency_key: Some("calendar:event-created:evt_123".to_owned()),
        payload: json!({
            "eventId": "evt_123",
            "employeeIds": ["employee_1", "employee_2"]
        }),
    }
}

#[test]
fn accepts_the_language_neutral_calendar_contract() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/contracts/calendar.contract.json");
    let contract = ModuleContract::load(&path).expect("calendar contract");

    assert!(contract.validate().is_valid());
    assert_eq!(contract.module_id.as_str(), "calendar");
}

#[test]
fn rejects_unsupported_contract_field_types() {
    let contract: ModuleContract = serde_json::from_value(json!({
        "schemaVersion": 1,
        "moduleId": "calendar",
        "version": "0.1.0",
        "types": {
            "CalendarEventRef": {
                "fields": {
                    "eventId": { "type": "uuid", "required": true }
                }
            }
        },
        "commands": [],
        "events": []
    }))
    .unwrap();

    assert!(
        contract
            .validate()
            .has_code("BELF-CONTRACT-TYPE-UNSUPPORTED")
    );
}

#[test]
fn rejects_event_contracts_that_copy_entity_content() {
    let contract: ModuleContract = serde_json::from_value(json!({
        "schemaVersion": 1,
        "moduleId": "calendar",
        "version": "0.1.0",
        "types": {
            "CalendarEventPayload": {
                "fields": {
                    "eventId": { "type": "id", "required": true },
                    "title": { "type": "string", "required": true }
                }
            }
        },
        "commands": [],
        "events": [{
            "id": "calendar.event-created",
            "payload": "CalendarEventPayload",
            "idempotency": "required"
        }]
    }))
    .unwrap();

    assert!(contract.validate().has_code("BELF-CONTRACT-EVENT-ID-ONLY"));
}

#[test]
fn rejects_protocol_versions_other_than_v1() {
    let mut envelope = valid_envelope();
    envelope.protocol_version = 2;

    assert!(
        envelope
            .validate()
            .has_code("BELF-PROTOCOL-VERSION-UNSUPPORTED")
    );
}

#[test]
fn validates_message_module_and_organization_ids() {
    let mut envelope = valid_envelope();
    envelope.message_id = "../message".to_owned();
    envelope.module_id = "Calendar_Module".to_owned();
    envelope.organization_id = Some("organization/../../other".to_owned());
    let report = envelope.validate();

    assert!(report.has_code("BELF-PROTOCOL-MESSAGE-ID"));
    assert!(report.has_code("BELF-PROTOCOL-MODULE-ID"));
    assert!(report.has_code("BELF-PROTOCOL-ORGANIZATION-ID"));
}

#[test]
fn rejects_non_rfc3339_timestamps() {
    let mut envelope = valid_envelope();
    envelope.timestamp = "19.12.2026 10:15".to_owned();

    assert!(envelope.validate().has_code("BELF-PROTOCOL-TIMESTAMP"));
}

#[test]
fn requires_idempotency_for_commands_and_events() {
    let mut envelope = valid_envelope();
    envelope.idempotency_key = None;

    assert!(envelope.validate().has_code("BELF-PROTOCOL-IDEMPOTENCY"));
}

#[test]
fn rejects_event_envelopes_with_non_id_payload_fields() {
    let mut envelope = valid_envelope();
    envelope.payload = json!({
        "eventId": "evt_123",
        "title": "Quarterly review"
    });

    assert!(envelope.validate().has_code("BELF-PROTOCOL-EVENT-ID-ONLY"));
}
