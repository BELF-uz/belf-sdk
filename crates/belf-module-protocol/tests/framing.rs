use std::io::{BufReader, Cursor};

use belf_module_protocol::{FrameError, FrameReader, MessageKind, ProtocolEnvelope, write_frame};
use serde_json::json;

fn envelope_with_payload(payload: serde_json::Value) -> ProtocolEnvelope {
    ProtocolEnvelope {
        protocol_version: 1,
        message_id: "msg_123".to_owned(),
        module_id: "employee-monitoring".to_owned(),
        organization_id: Some("org_123".to_owned()),
        device_id: Some("device_123".to_owned()),
        kind: MessageKind::Result,
        name: "employee-monitoring.status".to_owned(),
        timestamp: "2026-12-20T10:15:30Z".to_owned(),
        idempotency_key: None,
        payload,
    }
}

#[test]
fn reads_partial_input_and_multiple_frames() {
    let first = serde_json::to_vec(&envelope_with_payload(json!({ "healthy": true }))).unwrap();
    let second = serde_json::to_vec(&envelope_with_payload(json!({ "healthy": false }))).unwrap();
    let bytes = [first.as_slice(), b"\n", second.as_slice(), b"\n"].concat();
    let chunked = BufReader::with_capacity(7, Cursor::new(bytes));
    let mut reader = FrameReader::new(chunked, 1024);

    assert_eq!(
        reader.read_frame().unwrap().unwrap().payload,
        json!({ "healthy": true })
    );
    assert_eq!(
        reader.read_frame().unwrap().unwrap().payload,
        json!({ "healthy": false })
    );
    assert!(reader.read_frame().unwrap().is_none());
}

#[test]
fn rejects_malformed_json_and_invalid_utf8() {
    let mut malformed = FrameReader::new(BufReader::new(Cursor::new(b"{bad}\n")), 1024);
    assert!(matches!(
        malformed.read_frame(),
        Err(FrameError::InvalidJson(_))
    ));

    let bytes = vec![0xff, b'\n'];
    let mut invalid_utf8 = FrameReader::new(BufReader::new(Cursor::new(bytes)), 1024);
    assert!(matches!(
        invalid_utf8.read_frame(),
        Err(FrameError::InvalidUtf8)
    ));
}

#[test]
fn rejects_eof_in_the_middle_of_a_frame() {
    let bytes = serde_json::to_vec(&envelope_with_payload(json!({}))).unwrap();
    let mut reader = FrameReader::new(BufReader::new(Cursor::new(bytes)), 1024);

    assert!(matches!(
        reader.read_frame(),
        Err(FrameError::UnexpectedEof)
    ));
}

#[test]
fn enforces_the_exact_frame_size_boundary() {
    let envelope = envelope_with_payload(json!({ "value": "x" }));
    let encoded = serde_json::to_vec(&envelope).unwrap();

    let mut output = Vec::new();
    write_frame(&mut output, &envelope, encoded.len()).unwrap();
    assert_eq!(output.last(), Some(&b'\n'));

    let error = write_frame(&mut Vec::new(), &envelope, encoded.len() - 1).unwrap_err();
    assert!(matches!(
        error,
        FrameError::FrameTooLarge {
            limit,
            observed
        } if limit == encoded.len() - 1 && observed == encoded.len()
    ));

    let mut reader = FrameReader::new(BufReader::new(Cursor::new(output)), encoded.len() - 1);
    assert!(matches!(
        reader.read_frame(),
        Err(FrameError::FrameTooLarge { .. })
    ));
}

#[test]
fn supports_the_one_mebibyte_limit_without_overreading() {
    const LIMIT: usize = 1024 * 1024;
    let bytes = vec![b'x'; LIMIT + 1];
    let mut framed = bytes;
    framed.push(b'\n');
    let mut reader = FrameReader::new(BufReader::new(Cursor::new(framed)), LIMIT);

    assert!(matches!(
        reader.read_frame(),
        Err(FrameError::FrameTooLarge {
            limit: LIMIT,
            observed
        }) if observed == LIMIT + 1
    ));
}
