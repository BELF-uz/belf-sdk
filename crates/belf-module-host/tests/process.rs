use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use belf_module_host::{
    HealthState, HostLimits, InstallError, InstalledModule, LaunchOptions, ModuleHostError,
    ModuleProcess, RuntimeCompatibility, RuntimeDescriptor, RuntimeModule, SessionScope,
    ShutdownOutcome, TimeoutPhase,
};
use belf_module_protocol::{MessageKind, ProtocolEnvelope};
use serde_json::json;

static TEMP_SEQUENCE: AtomicUsize = AtomicUsize::new(0);

struct Fixture {
    root: PathBuf,
    descriptor: RuntimeModule,
}

impl Fixture {
    fn new(mode: &str) -> Self {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "belf-module-process-{mode}-{}-{sequence}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let executable_name = if cfg!(windows) {
            "employee-monitoring.exe"
        } else {
            "employee-monitoring"
        };
        let version_root = root.join("employee-monitoring/versions/0.1.0");
        fs::create_dir_all(version_root.join("bin")).unwrap();
        fs::write(
            root.join("employee-monitoring/current.json"),
            br#"{"moduleId":"employee-monitoring","version":"0.1.0"}"#,
        )
        .unwrap();
        fs::write(
            version_root.join("module.json"),
            br#"{"id":"employee-monitoring","version":"0.1.0"}"#,
        )
        .unwrap();
        fs::write(version_root.join("fixture-mode"), mode).unwrap();
        fs::copy(
            env!("CARGO_BIN_EXE_belf-module-fixture"),
            version_root.join("bin").join(executable_name),
        )
        .unwrap();
        Self {
            root,
            descriptor: RuntimeModule {
                id: "employee-monitoring".to_owned(),
                version: "0.1.0".to_owned(),
                directory: "employee-monitoring".to_owned(),
                manifest: PathBuf::from("belf.module.yaml"),
                contract: PathBuf::from("contracts/module.contract.json"),
                compatibility: RuntimeCompatibility {
                    core: ">=1.0.0, <2.0.0".to_owned(),
                    protocol: 1,
                },
                runtime: RuntimeDescriptor {
                    kind: "native".to_owned(),
                    language: "csharp".to_owned(),
                    entrypoint: PathBuf::from("bin").join(executable_name),
                },
                client_requirements: None,
            },
        }
    }

    fn module(&self) -> InstalledModule {
        InstalledModule::resolve(&self.root, &self.descriptor).unwrap()
    }

    fn module_root(&self) -> PathBuf {
        self.root.join("employee-monitoring")
    }

    fn version_root(&self) -> PathBuf {
        self.module_root().join("versions/0.1.0")
    }

    fn disable(&self) {
        fs::write(self.module_root().join("disabled.json"), b"{}").unwrap();
    }

    fn replace_executable(&self) {
        fs::write(
            self.version_root()
                .join(&self.descriptor.runtime.entrypoint),
            b"tampered executable",
        )
        .unwrap();
    }

    fn command_count(&self) -> usize {
        fs::read_to_string(self.version_root().join("command-count"))
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(0)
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
        max_pending_frames: 16,
        max_queued_events: 16,
        max_tracked_ids: 64,
        max_frames_per_poll: 16,
    }
}

fn scope() -> SessionScope {
    SessionScope::new("org_123", Some("device_123".to_owned()))
}

fn command(message_id: &str) -> ProtocolEnvelope {
    ProtocolEnvelope {
        protocol_version: 1,
        message_id: message_id.to_owned(),
        module_id: "employee-monitoring".to_owned(),
        organization_id: Some("org_123".to_owned()),
        device_id: Some("device_123".to_owned()),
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
    let mut process = ModuleProcess::spawn(fixture.module(), scope(), limits()).unwrap();

    assert_eq!(process.health().state, HealthState::Ready);
    let result = process.invoke(command("msg_1")).unwrap();

    assert_eq!(result.kind, MessageKind::Result);
    assert_eq!(result.message_id, "msg_1");
    assert_eq!(result.payload, json!({ "healthy": true }));
}

#[test]
fn queues_an_unsolicited_id_only_event_while_waiting_for_a_result() {
    let fixture = Fixture::new("event");
    let mut process = ModuleProcess::spawn(fixture.module(), scope(), limits()).unwrap();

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

    let error = ModuleProcess::spawn(fixture.module(), scope(), limits()).unwrap_err();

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
    let mut process = ModuleProcess::spawn(fixture.module(), scope(), limits()).unwrap();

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
    let mut process = ModuleProcess::spawn(fixture.module(), scope(), limits()).unwrap();

    let error = process.invoke(command("msg_crash")).unwrap_err();

    assert!(matches!(error, ModuleHostError::Exited { code: Some(17) }));
    assert_eq!(process.health().state, HealthState::Exited);
}

#[test]
fn bounds_stderr_diagnostics_and_reports_truncation() {
    let fixture = Fixture::new("stderr");
    let process = ModuleProcess::spawn(fixture.module(), scope(), limits()).unwrap();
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
    let mut process = ModuleProcess::spawn(fixture.module(), scope(), limits()).unwrap();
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
    let mut graceful = ModuleProcess::spawn(graceful_fixture.module(), scope(), limits()).unwrap();
    assert_eq!(graceful.shutdown().unwrap(), ShutdownOutcome::Graceful);

    let forced_fixture = Fixture::new("force-shutdown");
    let mut forced = ModuleProcess::spawn(forced_fixture.module(), scope(), limits()).unwrap();
    assert_eq!(forced.shutdown().unwrap(), ShutdownOutcome::Forced);
}

#[test]
fn command_timeout_includes_a_blocked_stdin_write() {
    let fixture = Fixture::new("stalled-stdin");
    let mut process = ModuleProcess::spawn(fixture.module(), scope(), limits()).unwrap();
    let mut request = command("msg_blocked_write");
    request.payload = json!({ "content": "x".repeat(900 * 1024) });
    let started = Instant::now();

    let error = process.invoke(request).unwrap_err();

    assert!(matches!(
        error,
        ModuleHostError::Timeout {
            phase: TimeoutPhase::Command,
            ..
        }
    ));
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[cfg(unix)]
#[test]
fn closed_stdout_with_a_live_process_never_blocks_cleanup() {
    let fixture = Fixture::new("close-stdout");
    let mut process = ModuleProcess::spawn(fixture.module(), scope(), limits()).unwrap();
    let started = Instant::now();

    let error = process.invoke(command("msg_closed_stdout")).unwrap_err();

    assert!(matches!(error, ModuleHostError::Exited { .. }));
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[test]
fn inherited_protocol_pipes_do_not_make_cleanup_unbounded() {
    let fixture = Fixture::new("inherited-pipes");
    let mut process = ModuleProcess::spawn(fixture.module(), scope(), limits()).unwrap();
    let started = Instant::now();

    let _ = process.invoke(command("msg_inherited_pipes")).unwrap_err();

    assert!(started.elapsed() < Duration::from_secs(1));
}

#[test]
fn fatal_peer_identity_error_terminates_the_session() {
    let fixture = Fixture::new("wrong-module-result");
    let mut process = ModuleProcess::spawn(fixture.module(), scope(), limits()).unwrap();

    let error = process.invoke(command("msg_wrong_module")).unwrap_err();

    assert!(
        matches!(error, ModuleHostError::WrongModule { .. }),
        "unexpected error: {error:?}"
    );
    assert_eq!(process.health().state, HealthState::Unhealthy);
    assert_eq!(process.shutdown().unwrap(), ShutdownOutcome::Graceful);
}

#[test]
fn rejects_an_idle_response_before_writing_the_next_command() {
    let fixture = Fixture::new("orphan");
    let mut process = ModuleProcess::spawn(fixture.module(), scope(), limits()).unwrap();
    thread::sleep(Duration::from_millis(30));

    let error = process.invoke(command("future")).unwrap_err();

    assert!(matches!(
        error,
        ModuleHostError::OrphanResponse(message_id) if message_id == "future"
    ));
    assert_eq!(fixture.command_count(), 0);
}

#[test]
fn rejects_a_result_for_another_organization() {
    let fixture = Fixture::new("wrong-organization");
    let mut process = ModuleProcess::spawn(fixture.module(), scope(), limits()).unwrap();

    let error = process.invoke(command("msg_wrong_org")).unwrap_err();

    assert!(matches!(
        error,
        ModuleHostError::UnexpectedOrganization { expected, actual }
            if expected.as_deref() == Some("org_123") && actual.as_deref() == Some("org_other")
    ));
    assert_eq!(process.health().state, HealthState::Unhealthy);
}

#[test]
fn rejects_a_result_for_another_device() {
    let fixture = Fixture::new("wrong-device");
    let mut process = ModuleProcess::spawn(fixture.module(), scope(), limits()).unwrap();

    let error = process.invoke(command("msg_wrong_device")).unwrap_err();

    assert!(matches!(
        error,
        ModuleHostError::UnexpectedDevice { expected, actual }
            if expected.as_deref() == Some("device_123")
                && actual.as_deref() == Some("device_other")
    ));
    assert_eq!(process.health().state, HealthState::Unhealthy);
}

#[test]
fn rejects_a_queued_duplicate_before_writing_another_command() {
    let fixture = Fixture::new("duplicate");
    let mut process = ModuleProcess::spawn(fixture.module(), scope(), limits()).unwrap();
    process
        .invoke(command("msg_duplicate_before_next"))
        .unwrap();
    thread::sleep(Duration::from_millis(30));

    let error = process.invoke(command("msg_second")).unwrap_err();

    assert!(matches!(
        error,
        ModuleHostError::DuplicateResponse(message_id)
            if message_id == "msg_duplicate_before_next"
    ));
    assert_eq!(fixture.command_count(), 1);
}

#[test]
fn deduplicates_events_by_message_and_idempotency_id() {
    let fixture = Fixture::new("event");
    let mut process = ModuleProcess::spawn(fixture.module(), scope(), limits()).unwrap();
    process.invoke(command("msg_event_one")).unwrap();
    process.invoke(command("msg_event_two")).unwrap();

    let events = process.events().unwrap();

    assert_eq!(events.len(), 1);
    assert_eq!(events[0].message_id, "event_1");
}

#[test]
fn accepted_events_remain_drainable_after_process_exit() {
    let fixture = Fixture::new("event-then-exit");
    let mut process = ModuleProcess::spawn(fixture.module(), scope(), limits()).unwrap();
    let error = process.invoke(command("msg_event_exit")).unwrap_err();
    assert!(matches!(error, ModuleHostError::Exited { code: Some(19) }));

    let events = process.events().unwrap();

    assert_eq!(events.len(), 1);
    assert_eq!(events[0].message_id, "event_1");
}

#[test]
fn bounds_frames_queued_by_a_noisy_module() {
    let fixture = Fixture::new("flood");
    let mut constrained = limits();
    constrained.max_pending_frames = 2;
    constrained.max_queued_events = 2;
    constrained.max_frames_per_poll = 2;
    let mut process = ModuleProcess::spawn(fixture.module(), scope(), constrained).unwrap();

    // The module writes 100 events into a two-frame channel. Depending on
    // scheduling, the first polls may still return accepted events before the
    // overflow is observed, so poll until the bound is reported.
    let deadline = Instant::now() + Duration::from_secs(2);
    let error = loop {
        match process.events() {
            Err(error) => break error,
            Ok(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
            Ok(_) => panic!("queue overflow was not reported"),
        }
    };

    assert!(matches!(error, ModuleHostError::QueueOverflow));
    assert_eq!(process.health().state, HealthState::Unhealthy);
}

#[test]
fn idle_events_below_the_channel_bound_do_not_fail_the_next_command() {
    let fixture = Fixture::new("idle-events");
    let mut roomy = limits();
    roomy.max_pending_frames = 64;
    roomy.max_queued_events = 64;
    roomy.max_frames_per_poll = 4;
    let mut process = ModuleProcess::spawn(fixture.module(), scope(), roomy).unwrap();
    // Let the 20 events land in the channel before the command drains it.
    // The module writes them before its result, so the assertions below hold
    // whether or not they arrived in time.
    thread::sleep(Duration::from_millis(50));

    let result = process.invoke(command("msg_after_idle_events")).unwrap();

    assert_eq!(result.message_id, "msg_after_idle_events");
    assert_eq!(process.events().unwrap().len(), 20);
}

#[test]
fn an_error_response_carries_its_own_error_name() {
    let fixture = Fixture::new("error");
    let mut process = ModuleProcess::spawn(fixture.module(), scope(), limits()).unwrap();

    let error = process.invoke(command("msg_error")).unwrap();

    assert_eq!(error.kind, MessageKind::Error);
    assert_eq!(error.message_id, "msg_error");
    assert_eq!(error.name, "employee-monitoring.not-found");
    assert_eq!(process.health().state, HealthState::Ready);
}

#[test]
fn a_degraded_health_report_stops_command_dispatch() {
    let fixture = Fixture::new("degraded");
    let mut process = ModuleProcess::spawn(fixture.module(), scope(), limits()).unwrap();

    process.invoke(command("msg_degraded")).unwrap();

    assert_eq!(process.health().state, HealthState::Unhealthy);
    assert!(matches!(
        process.invoke(command("msg_after_degraded")),
        Err(ModuleHostError::NotReady)
    ));
}

#[test]
fn rejects_a_command_outside_the_session_scope_without_failing_the_session() {
    let fixture = Fixture::new("normal");
    let mut process = ModuleProcess::spawn(fixture.module(), scope(), limits()).unwrap();
    let mut other_organization = command("msg_other_org");
    other_organization.organization_id = Some("org_other".to_owned());
    let mut other_device = command("msg_other_device");
    other_device.device_id = None;

    assert!(matches!(
        process.invoke(other_organization),
        Err(ModuleHostError::OutOfScope {
            field: "organizationId",
            ..
        })
    ));
    assert!(matches!(
        process.invoke(other_device),
        Err(ModuleHostError::OutOfScope {
            field: "deviceId",
            ..
        })
    ));
    assert_eq!(fixture.command_count(), 0);
    process.invoke(command("msg_in_scope")).unwrap();
}

#[test]
fn an_event_for_another_organization_or_device_fails_the_session() {
    for (mode, field) in [
        ("event-other-organization", "organizationId"),
        ("event-other-device", "deviceId"),
    ] {
        let fixture = Fixture::new(mode);
        let mut process = ModuleProcess::spawn(fixture.module(), scope(), limits()).unwrap();

        let error = process.invoke(command("msg_scoped_event")).unwrap_err();

        assert!(
            matches!(&error, ModuleHostError::OutOfScope { field: actual, .. } if *actual == field),
            "{mode}: unexpected error {error:?}"
        );
        assert_eq!(process.health().state, HealthState::Unhealthy);
    }
}

#[test]
fn the_module_starts_with_a_cleared_allowlisted_environment() {
    assert!(
        std::env::var_os("CARGO_MANIFEST_DIR").is_some(),
        "cargo test sets CARGO_MANIFEST_DIR for the host process"
    );
    let fixture = Fixture::new("environment");
    let mut options = LaunchOptions::from(limits());
    options
        .environment
        .push(("BELF_FIXTURE_EXTRA".to_owned(), "granted".to_owned()));
    let mut process = ModuleProcess::spawn(fixture.module(), scope(), options).unwrap();

    let report = process.invoke(command("msg_environment")).unwrap();

    assert_eq!(
        report.payload,
        json!({ "path": true, "manifestDir": false, "extra": "granted" })
    );
}

#[cfg(target_os = "linux")]
#[test]
fn graceful_shutdown_stops_descendants_before_reaping_the_module() {
    let fixture = Fixture::new("graceful-with-helper");
    let mut process = ModuleProcess::spawn(fixture.module(), scope(), limits()).unwrap();
    let pid_file = fixture.version_root().join("helper-pid");
    let deadline = Instant::now() + Duration::from_secs(1);
    let helper: u32 = loop {
        // The module writes the file after its ready handshake.
        match fs::read_to_string(&pid_file)
            .ok()
            .and_then(|pid| pid.parse().ok())
        {
            Some(pid) => break pid,
            None if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
            None => panic!("fixture did not record its helper"),
        }
    };

    assert_eq!(process.shutdown().unwrap(), ShutdownOutcome::Graceful);

    let deadline = Instant::now() + Duration::from_secs(1);
    while process_is_running(helper) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(
        !process_is_running(helper),
        "helper {helper} outlived the module"
    );
}

#[cfg(target_os = "linux")]
fn process_is_running(process_id: u32) -> bool {
    fs::read_to_string(format!("/proc/{process_id}/stat")).is_ok_and(|stat| {
        stat.rsplit_once(") ")
            .and_then(|(_, rest)| rest.chars().next())
            .is_some_and(|state| state != 'Z' && state != 'X')
    })
}

#[test]
fn rechecks_disablement_and_executable_identity_at_launch() {
    let disabled_fixture = Fixture::new("normal");
    let disabled = disabled_fixture.module();
    disabled_fixture.disable();
    assert!(matches!(
        ModuleProcess::spawn(disabled, scope(), limits()),
        Err(ModuleHostError::Install(InstallError::Disabled(id)))
            if id == "employee-monitoring"
    ));

    let replaced_fixture = Fixture::new("normal");
    let replaced = replaced_fixture.module();
    replaced_fixture.replace_executable();
    assert!(matches!(
        ModuleProcess::spawn(replaced, scope(), limits()),
        Err(ModuleHostError::Install(InstallError::ExecutableChanged(_)))
    ));
}

#[test]
fn rejects_deadline_values_that_would_overflow_instant() {
    let fixture = Fixture::new("normal");
    let mut invalid = limits();
    invalid.startup_timeout = Duration::MAX;

    let error = ModuleProcess::spawn(fixture.module(), scope(), invalid).unwrap_err();

    assert!(matches!(error, ModuleHostError::InvalidLimits(_)));
}
