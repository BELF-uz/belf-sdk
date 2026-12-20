use std::fs;
use std::io::{self, BufReader, Write};
use std::thread;
use std::time::Duration;

use belf_module_protocol::{FrameReader, MessageKind, ProtocolEnvelope, write_frame};
use serde_json::json;

const LIMIT: usize = 1024 * 1024;

fn main() {
    let mode = fs::read_to_string("fixture-mode")
        .unwrap_or_else(|_| "normal".to_owned())
        .trim()
        .to_owned();
    if mode == "hang-startup" {
        thread::sleep(Duration::from_secs(5));
        return;
    }
    if mode == "stderr" {
        let _ = writeln!(io::stderr(), "fixture:{}", "x".repeat(4096));
    }

    let module_id = if mode == "wrong-module" {
        "calendar"
    } else {
        "employee-monitoring"
    };
    write(&health(module_id));

    let stdin = io::stdin();
    let mut reader = FrameReader::new(BufReader::new(stdin.lock()), LIMIT);
    while let Some(command) = reader.read_frame().expect("fixture command frame") {
        match mode.as_str() {
            "crash" => std::process::exit(17),
            "timeout" => thread::sleep(Duration::from_secs(5)),
            "event" => write(&event(&command)),
            _ => {}
        }
        let result = result(&command);
        write(&result);
        if mode == "duplicate" {
            write(&result);
        }
    }
    if mode == "force-shutdown" {
        thread::sleep(Duration::from_secs(5));
    }
}

fn health(module_id: &str) -> ProtocolEnvelope {
    ProtocolEnvelope {
        protocol_version: 1,
        message_id: "health_ready".to_owned(),
        module_id: module_id.to_owned(),
        organization_id: None,
        kind: MessageKind::Health,
        name: "ready".to_owned(),
        timestamp: "2026-12-20T10:15:30Z".to_owned(),
        idempotency_key: None,
        payload: json!({ "status": "ready" }),
    }
}

fn event(command: &ProtocolEnvelope) -> ProtocolEnvelope {
    ProtocolEnvelope {
        protocol_version: 1,
        message_id: "event_1".to_owned(),
        module_id: command.module_id.clone(),
        organization_id: command.organization_id.clone(),
        kind: MessageKind::Event,
        name: "employee-monitoring.observation-available".to_owned(),
        timestamp: "2026-12-20T10:15:31Z".to_owned(),
        idempotency_key: Some("event_idem_1".to_owned()),
        payload: json!({ "observationId": "observation_1" }),
    }
}

fn result(command: &ProtocolEnvelope) -> ProtocolEnvelope {
    ProtocolEnvelope {
        protocol_version: 1,
        message_id: command.message_id.clone(),
        module_id: command.module_id.clone(),
        organization_id: command.organization_id.clone(),
        kind: MessageKind::Result,
        name: command.name.clone(),
        timestamp: "2026-12-20T10:15:32Z".to_owned(),
        idempotency_key: None,
        payload: json!({ "healthy": true }),
    }
}

fn write(envelope: &ProtocolEnvelope) {
    let stdout = io::stdout();
    write_frame(&mut stdout.lock(), envelope, LIMIT).expect("fixture response frame");
}
