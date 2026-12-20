use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use belf_module_host::{
    HealthState, HostLimits, InstalledModule, ModuleHostError, ModuleProcess, ShutdownOutcome,
    TimeoutPhase,
};
use belf_module_protocol::{MessageKind, ProtocolEnvelope};
use serde_json::json;

static TEMP_SEQUENCE: AtomicUsize = AtomicUsize::new(0);

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(mode: &str) -> Self {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "belf-module-process-{mode}-{}-{sequence}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("fixture-mode"), mode).unwrap();
        Self { root }
    }

    fn module(&self) -> InstalledModule {
        InstalledModule {
            module_id: "employee-monitoring".to_owned(),
            version: "0.1.0".to_owned(),
            version_root: self.root.clone(),
            executable: PathBuf::from(env!("CARGO_BIN_EXE_belf-module-fixture")),
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn limits() -> HostLimits {
    HostLimits {
        max_frame_bytes: 1024 * 1024,
        startup_timeout: Duration::from_secs(1),
        command_timeout: Duration::from_millis(150),
        shutdown_timeout: Duration::from_millis(150),
        max_stderr_bytes: 128,
    }
}

fn command(message_id: &str) -> ProtocolEnvelope {
    ProtocolEnvelope {
        protocol_version: 1,
        message_id: message_id.to_owned(),
        module_id: "employee-monitoring".to_owned(),
        organization_id: Some("org_123".to_owned()),
        kind: MessageKind::Command,
        name: "employee-monitoring.status".to_owned(),
        timestamp: "2026-12-20T10:15:30Z".to_owned(),
        idempotency_key: Some(format!("idem_{message_id}")),
        payload: json!({}),
    }
}

#[test]
fn waits_for_health_and_correlates_a_result() {
    let fixture = Fixture::new("normal");
    let mut process = ModuleProcess::spawn(fixture.module(), limits()).unwrap();

    assert_eq!(process.health().state, HealthState::Ready);
    let result = process.invoke(command("msg_1")).unwrap();

    assert_eq!(result.kind, MessageKind::Result);
    assert_eq!(result.message_id, "msg_1");
    assert_eq!(result.payload, json!({ "healthy": true }));
}

#[test]
fn queues_an_unsolicited_id_only_event_while_waiting_for_a_result() {
    let fixture = Fixture::new("event");
    let mut process = ModuleProcess::spawn(fixture.module(), limits()).unwrap();

    process.invoke(command("msg_event")).unwrap();
    let events = process.events().unwrap();

    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, MessageKind::Event);
    assert_eq!(
        events[0].payload,
        json!({ "observationId": "observation_1" })
    );
}

#[test]
fn rejects_a_handshake_from_the_wrong_module() {
    let fixture = Fixture::new("wrong-module");

    let error = ModuleProcess::spawn(fixture.module(), limits()).unwrap_err();

    assert!(matches!(
        error,
        ModuleHostError::WrongModule {
            expected,
            actual
        } if expected == "employee-monitoring" && actual == "calendar"
    ));
}

#[test]
fn times_out_a_command_and_marks_the_session_unhealthy() {
    let fixture = Fixture::new("timeout");
    let mut process = ModuleProcess::spawn(fixture.module(), limits()).unwrap();

    let error = process.invoke(command("msg_timeout")).unwrap_err();

    assert!(matches!(
        error,
        ModuleHostError::Timeout {
            phase: TimeoutPhase::Command,
            ..
        }
    ));
    assert_eq!(process.health().state, HealthState::Unhealthy);
}

#[test]
fn reports_a_module_crash_without_hanging_the_host() {
    let fixture = Fixture::new("crash");
    let mut process = ModuleProcess::spawn(fixture.module(), limits()).unwrap();

    let error = process.invoke(command("msg_crash")).unwrap_err();

    assert!(matches!(error, ModuleHostError::Exited { code: Some(17) }));
    assert_eq!(process.health().state, HealthState::Exited);
}

#[test]
fn bounds_stderr_diagnostics_and_reports_truncation() {
    let fixture = Fixture::new("stderr");
    let process = ModuleProcess::spawn(fixture.module(), limits()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);

    let diagnostics = loop {
        let diagnostics = process.diagnostics();
        if diagnostics.truncated || Instant::now() >= deadline {
            break diagnostics;
        }
        thread::sleep(Duration::from_millis(10));
    };

    assert!(diagnostics.truncated);
    assert_eq!(diagnostics.stderr.len(), 128);
    assert!(diagnostics.stderr.starts_with(b"fixture:"));
}

#[test]
fn detects_a_duplicate_terminal_response() {
    let fixture = Fixture::new("duplicate");
    let mut process = ModuleProcess::spawn(fixture.module(), limits()).unwrap();
    process.invoke(command("msg_duplicate")).unwrap();

    let deadline = Instant::now() + Duration::from_secs(1);
    let error = loop {
        match process.events() {
            Err(error) => break error,
            Ok(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            Ok(_) => panic!("duplicate response was not observed"),
        }
    };

    assert!(matches!(
        error,
        ModuleHostError::DuplicateResponse(message_id) if message_id == "msg_duplicate"
    ));
}

#[test]
fn distinguishes_graceful_and_forced_shutdown() {
    let graceful_fixture = Fixture::new("normal");
    let mut graceful = ModuleProcess::spawn(graceful_fixture.module(), limits()).unwrap();
    assert_eq!(graceful.shutdown().unwrap(), ShutdownOutcome::Graceful);

    let forced_fixture = Fixture::new("force-shutdown");
    let mut forced = ModuleProcess::spawn(forced_fixture.module(), limits()).unwrap();
    assert_eq!(forced.shutdown().unwrap(), ShutdownOutcome::Forced);
}
