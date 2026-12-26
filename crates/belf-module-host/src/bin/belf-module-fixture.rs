use std::fs;
use std::io::{self, BufReader, Write};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use belf_module_protocol::{FrameReader, MessageKind, ProtocolEnvelope, write_frame};
use serde_json::json;

const LIMIT: usize = 1024 * 1024;

fn main() {
    if std::env::args().any(|argument| argument == "--pipe-holder") {
        thread::sleep(Duration::from_secs(5));
        return;
    }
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

    match mode.as_str() {
        "stalled-stdin" => {
            thread::sleep(Duration::from_secs(5));
            return;
        }
        "close-stdout" => {
            close_stdout();
            thread::sleep(Duration::from_secs(5));
            return;
        }
        "inherited-pipes" => {
            // The host must kill this deliberately orphaned descendant and
            // close its inherited stdout/stderr handles during cleanup.
            #[allow(clippy::zombie_processes)]
            let _helper = Command::new(std::env::current_exe().expect("fixture executable"))
                .arg("--pipe-holder")
                .stdin(Stdio::null())
                .spawn()
                .expect("pipe holder");
            return;
        }
        "orphan" => write(&result(&fixture_command("future", "org_123"))),
        "idle-events" => {
            for index in 0..20 {
                write(&flood_event(index));
            }
        }
        "graceful-with-helper" => {
            #[allow(clippy::zombie_processes)]
            let helper = Command::new(std::env::current_exe().expect("fixture executable"))
                .arg("--pipe-holder")
                .stdin(Stdio::null())
                .spawn()
                .expect("pipe holder");
            fs::write("helper-pid", helper.id().to_string()).expect("helper pid");
        }
        "flood" => {
            for index in 0..100 {
                write(&flood_event(index));
            }
            thread::sleep(Duration::from_secs(5));
            return;
        }
        _ => {}
    }

    let stdin = io::stdin();
    let mut reader = FrameReader::new(BufReader::new(stdin.lock()), LIMIT);
    while let Some(command) = reader.read_frame().expect("fixture command frame") {
        record_command();
        match mode.as_str() {
            "crash" => std::process::exit(17),
            "timeout" => thread::sleep(Duration::from_secs(5)),
            "event" => write(&event(&command)),
            "event-other-organization" => {
                let mut event = event(&command);
                event.organization_id = Some("org_other".to_owned());
                write(&event);
            }
            "event-other-device" => {
                let mut event = event(&command);
                event.device_id = Some("device_other".to_owned());
                write(&event);
            }
            "degraded" => {
                let mut report = health("employee-monitoring");
                report.message_id = "health_degraded".to_owned();
                report.name = "status".to_owned();
                report.payload = json!({ "status": "degraded" });
                write(&report);
            }
            "error" => {
                let mut error = result(&command);
                error.kind = MessageKind::Error;
                error.name = "employee-monitoring.not-found".to_owned();
                error.payload = json!({ "code": "not-found" });
                write(&error);
                continue;
            }
            "environment" => {
                let mut report = result(&command);
                report.payload = json!({
                    "path": std::env::var_os("PATH").is_some(),
                    "manifestDir": std::env::var_os("CARGO_MANIFEST_DIR").is_some(),
                    "extra": std::env::var("BELF_FIXTURE_EXTRA").ok(),
                });
                write(&report);
                continue;
            }
            "event-then-exit" => {
                write(&event(&command));
                std::process::exit(19);
            }
            _ => {}
        }
        let mut result = result(&command);
        if mode == "wrong-module-result" {
            result.module_id = "calendar".to_owned();
            result.name = "calendar.status".to_owned();
        }
        if mode == "wrong-organization" {
            result.organization_id = Some("org_other".to_owned());
        }
        if mode == "wrong-device" {
            result.device_id = Some("device_other".to_owned());
        }
        write(&result);
        if mode == "duplicate" {
            write(&result);
        }
        if matches!(
            mode.as_str(),
            "wrong-module-result" | "wrong-organization" | "wrong-device"
        ) {
            thread::sleep(Duration::from_secs(5));
            return;
        }
    }
    if mode == "force-shutdown" {
        thread::sleep(Duration::from_secs(5));
    }
}

fn fixture_command(message_id: &str, organization_id: &str) -> ProtocolEnvelope {
    ProtocolEnvelope {
        protocol_version: 1,
        message_id: message_id.to_owned(),
        module_id: "employee-monitoring".to_owned(),
        organization_id: Some(organization_id.to_owned()),
        device_id: Some("device_123".to_owned()),
        kind: MessageKind::Command,
        name: "employee-monitoring.status".to_owned(),
        timestamp: "2026-12-20T10:15:30Z".to_owned(),
        idempotency_key: Some(format!("idem_{message_id}")),
        payload: json!({}),
    }
}

fn flood_event(index: usize) -> ProtocolEnvelope {
    ProtocolEnvelope {
        protocol_version: 1,
        message_id: format!("flood_event_{index}"),
        module_id: "employee-monitoring".to_owned(),
        organization_id: Some("org_123".to_owned()),
        device_id: Some("device_123".to_owned()),
        kind: MessageKind::Event,
        name: "employee-monitoring.observation-available".to_owned(),
        timestamp: "2026-12-20T10:15:31Z".to_owned(),
        idempotency_key: Some(format!("flood_idem_{index}")),
        payload: json!({ "observationId": format!("observation_{index}") }),
    }
}

fn record_command() {
    let count = fs::read_to_string("command-count")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    fs::write("command-count", (count + 1).to_string()).expect("command count");
}

#[cfg(unix)]
fn close_stdout() {
    // SAFETY: the fixture intentionally simulates a broken module that closes
    // its protocol stream while keeping stderr and the process alive.
    unsafe {
        libc::close(libc::STDOUT_FILENO);
    }
}

#[cfg(not(unix))]
fn close_stdout() {
    thread::sleep(Duration::from_secs(5));
}

fn health(module_id: &str) -> ProtocolEnvelope {
    ProtocolEnvelope {
        protocol_version: 1,
        message_id: "health_ready".to_owned(),
        module_id: module_id.to_owned(),
        organization_id: None,
        device_id: None,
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
        device_id: command.device_id.clone(),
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
        device_id: command.device_id.clone(),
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
