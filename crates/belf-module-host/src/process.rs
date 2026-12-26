use std::collections::{HashSet, VecDeque};
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::{BufReader, Read};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use belf_module_protocol::{FrameError, FrameReader, MessageKind, ProtocolEnvelope, write_frame};
use serde_json::Value;

use crate::{InstalledModule, ModuleHostError, TimeoutPhase};

const MAX_TIMEOUT: Duration = Duration::from_secs(60 * 60);
const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;
const MAX_STDERR_BYTES: usize = 16 * 1024 * 1024;
const MAX_QUEUE_ITEMS: usize = 4096;
const MAX_TRACKED_IDS: usize = 65_536;

#[derive(Clone, Debug)]
pub struct HostLimits {
    pub max_frame_bytes: usize,
    pub startup_timeout: Duration,
    pub command_timeout: Duration,
    pub shutdown_timeout: Duration,
    pub max_stderr_bytes: usize,
    pub max_pending_frames: usize,
    pub max_queued_events: usize,
    pub max_tracked_ids: usize,
    pub max_frames_per_poll: usize,
}

impl Default for HostLimits {
    fn default() -> Self {
        Self {
            max_frame_bytes: 1024 * 1024,
            startup_timeout: Duration::from_secs(10),
            command_timeout: Duration::from_secs(30),
            shutdown_timeout: Duration::from_secs(2),
            max_stderr_bytes: 64 * 1024,
            max_pending_frames: 64,
            max_queued_events: 256,
            max_tracked_ids: 4096,
            max_frames_per_poll: 64,
        }
    }
}

impl HostLimits {
    fn validate(&self) -> Result<(), ModuleHostError> {
        if !(1..=MAX_FRAME_BYTES).contains(&self.max_frame_bytes) {
            return Err(ModuleHostError::InvalidLimits("max_frame_bytes"));
        }
        if self.max_stderr_bytes > MAX_STDERR_BYTES {
            return Err(ModuleHostError::InvalidLimits("max_stderr_bytes"));
        }
        for (name, timeout) in [
            ("startup_timeout", self.startup_timeout),
            ("command_timeout", self.command_timeout),
            ("shutdown_timeout", self.shutdown_timeout),
        ] {
            if timeout.is_zero() || timeout > MAX_TIMEOUT {
                return Err(ModuleHostError::InvalidLimits(name));
            }
        }
        for (name, value, maximum) in [
            (
                "max_pending_frames",
                self.max_pending_frames,
                MAX_QUEUE_ITEMS,
            ),
            ("max_queued_events", self.max_queued_events, MAX_QUEUE_ITEMS),
            ("max_tracked_ids", self.max_tracked_ids, MAX_TRACKED_IDS),
            (
                "max_frames_per_poll",
                self.max_frames_per_poll,
                MAX_QUEUE_ITEMS,
            ),
        ] {
            if value == 0 || value > maximum {
                return Err(ModuleHostError::InvalidLimits(name));
            }
        }
        Ok(())
    }
}

/// Host environment variables a module process inherits by default.
///
/// The module starts from an empty environment, so host credentials and
/// session tokens held in environment variables never reach module code. The
/// list keeps what language runtimes need to start: the executable search
/// path, home and temporary directories, locale, time zone, Windows system
/// directories, and the .NET and Java installation roots.
pub const DEFAULT_INHERITED_ENVIRONMENT: &[&str] = &[
    "PATH",
    "HOME",
    "USERPROFILE",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TZ",
    "TMPDIR",
    "TEMP",
    "TMP",
    "SystemRoot",
    "SystemDrive",
    "windir",
    "PATHEXT",
    "ComSpec",
    "LOCALAPPDATA",
    "APPDATA",
    "ProgramData",
    "ProgramFiles",
    "DOTNET_ROOT",
    "JAVA_HOME",
];

/// Organization and device a module session acts for.
///
/// Every command passed to [`ModuleProcess::invoke`] must carry exactly this
/// context, and every event the module emits must belong to this organization
/// and, when it names a device, to this device.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionScope {
    pub organization_id: String,
    pub device_id: Option<String>,
}

impl SessionScope {
    pub fn new(organization_id: impl Into<String>, device_id: Option<String>) -> Self {
        Self {
            organization_id: organization_id.into(),
            device_id,
        }
    }
}

/// How the host starts a module process.
#[derive(Clone, Debug)]
pub struct LaunchOptions {
    pub limits: HostLimits,
    /// Names of host environment variables copied into the module process.
    /// Every other variable is removed.
    pub inherited_environment: Vec<String>,
    /// Variables set for the module after the inherited ones.
    pub environment: Vec<(String, String)>,
}

impl Default for LaunchOptions {
    fn default() -> Self {
        Self {
            limits: HostLimits::default(),
            inherited_environment: DEFAULT_INHERITED_ENVIRONMENT
                .iter()
                .map(|name| (*name).to_owned())
                .collect(),
            environment: Vec::new(),
        }
    }
}

impl From<HostLimits> for LaunchOptions {
    fn from(limits: HostLimits) -> Self {
        Self {
            limits,
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HealthState {
    Starting,
    Ready,
    Unhealthy,
    Exited,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModuleHealth {
    pub state: HealthState,
    pub last_message: Option<ProtocolEnvelope>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleDiagnostics {
    pub stderr: Vec<u8>,
    pub truncated: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShutdownOutcome {
    Graceful,
    Forced,
}

enum ReaderMessage {
    Envelope(ProtocolEnvelope),
    Frame(FrameError),
    InvalidEnvelope(Vec<belf_module_protocol::ProtocolViolation>),
    Eof,
}

enum WriterRequest {
    Frame {
        envelope: Box<ProtocolEnvelope>,
        completed: SyncSender<Result<(), FrameError>>,
    },
    Close,
}

#[derive(Default)]
struct StderrCapture {
    bytes: Vec<u8>,
    truncated: bool,
}

struct Worker {
    handle: Option<JoinHandle<()>>,
    done: Receiver<()>,
}

impl Worker {
    fn spawn(task: impl FnOnce() + Send + 'static) -> Self {
        let (done_sender, done) = mpsc::sync_channel(1);
        let handle = thread::spawn(move || {
            task();
            let _ = done_sender.send(());
        });
        Self {
            handle: Some(handle),
            done,
        }
    }

    fn finish_until(&mut self, deadline: Instant) {
        let Some(handle) = self.handle.take() else {
            return;
        };
        let finished = handle.is_finished()
            || deadline
                .checked_duration_since(Instant::now())
                .is_some_and(|remaining| self.done.recv_timeout(remaining).is_ok());
        if finished {
            let _ = handle.join();
        }
    }
}

#[derive(Clone)]
struct PendingCommand {
    message_id: String,
    name: String,
    organization_id: Option<String>,
    device_id: Option<String>,
}

struct RecentIds {
    capacity: usize,
    order: VecDeque<String>,
    values: HashSet<String>,
}

impl RecentIds {
    fn new(capacity: usize) -> Self {
        Self {
            capacity,
            order: VecDeque::with_capacity(capacity.min(1024)),
            values: HashSet::with_capacity(capacity.min(1024)),
        }
    }

    fn contains(&self, value: &str) -> bool {
        self.values.contains(value)
    }

    fn insert(&mut self, value: String) -> bool {
        if self.values.contains(&value) {
            return false;
        }
        if self.order.len() == self.capacity
            && let Some(expired) = self.order.pop_front()
        {
            self.values.remove(&expired);
        }
        self.values.insert(value.clone());
        self.order.push_back(value);
        true
    }
}

pub struct ModuleProcess {
    installed: InstalledModule,
    scope: SessionScope,
    limits: HostLimits,
    child: Child,
    tree: ProcessTree,
    exit_status: Option<ExitStatus>,
    writer: Option<SyncSender<WriterRequest>>,
    incoming: Receiver<ReaderMessage>,
    incoming_overflow: Arc<AtomicBool>,
    workers: Vec<Worker>,
    stderr: Arc<Mutex<StderrCapture>>,
    health: ModuleHealth,
    pending: Option<PendingCommand>,
    queued_events: Vec<ProtocolEnvelope>,
    deferred_error: Option<ModuleHostError>,
    completed: RecentIds,
    event_message_ids: RecentIds,
    event_idempotency_keys: RecentIds,
    cleaned: bool,
}

impl fmt::Debug for ModuleProcess {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ModuleProcess")
            .field("module_id", &self.installed.module_id())
            .field("version", &self.installed.version())
            .field("health", &self.health)
            .finish_non_exhaustive()
    }
}

impl ModuleProcess {
    pub fn spawn(
        installed: InstalledModule,
        scope: SessionScope,
        options: impl Into<LaunchOptions>,
    ) -> Result<Self, ModuleHostError> {
        let options = options.into();
        let limits = options.limits.clone();
        limits.validate()?;
        let installed = installed.revalidate_for_launch()?;
        let mut child = launch(&installed, &options)?;
        let tree = match ProcessTree::attach(&child) {
            Ok(tree) => tree,
            Err(source) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(ModuleHostError::ProcessIo(source));
            }
        };
        let stdin = child
            .stdin
            .take()
            .ok_or(ModuleHostError::MissingPipe("stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or(ModuleHostError::MissingPipe("stdout"))?;
        let stderr_pipe = child
            .stderr
            .take()
            .ok_or(ModuleHostError::MissingPipe("stderr"))?;

        let (writer_sender, writer_receiver) = mpsc::sync_channel(1);
        let frame_limit = limits.max_frame_bytes;
        let writer_worker = Worker::spawn(move || writer_loop(stdin, writer_receiver, frame_limit));

        let (incoming_sender, incoming) = mpsc::sync_channel(limits.max_pending_frames);
        let incoming_overflow = Arc::new(AtomicBool::new(false));
        let reader_overflow = Arc::clone(&incoming_overflow);
        let reader_worker = Worker::spawn(move || {
            let mut reader = FrameReader::new(BufReader::new(stdout), frame_limit);
            loop {
                let message = match reader.read_frame() {
                    Ok(Some(envelope)) => match envelope.validate() {
                        Ok(()) => ReaderMessage::Envelope(envelope),
                        Err(violations) => ReaderMessage::InvalidEnvelope(violations),
                    },
                    Ok(None) => ReaderMessage::Eof,
                    Err(error) => ReaderMessage::Frame(error),
                };
                let terminal = !matches!(message, ReaderMessage::Envelope(_));
                match incoming_sender.try_send(message) {
                    Ok(()) if terminal => break,
                    Ok(()) => {}
                    Err(TrySendError::Full(_)) => {
                        reader_overflow.store(true, Ordering::Release);
                        break;
                    }
                    Err(TrySendError::Disconnected(_)) => break,
                }
            }
        });

        let stderr = Arc::new(Mutex::new(StderrCapture::default()));
        let stderr_capture = Arc::clone(&stderr);
        let stderr_limit = limits.max_stderr_bytes;
        let stderr_worker = Worker::spawn(move || {
            let mut input = stderr_pipe;
            let mut chunk = [0_u8; 4096];
            loop {
                let count = match input.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => count,
                };
                let mut capture = stderr_capture
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let remaining = stderr_limit.saturating_sub(capture.bytes.len());
                let retained = remaining.min(count);
                capture.bytes.extend_from_slice(&chunk[..retained]);
                if retained < count {
                    capture.truncated = true;
                }
            }
        });

        let tracked = limits.max_tracked_ids;
        let mut process = Self {
            installed,
            scope,
            limits,
            child,
            tree,
            exit_status: None,
            writer: Some(writer_sender),
            incoming,
            incoming_overflow,
            workers: vec![writer_worker, reader_worker, stderr_worker],
            stderr,
            health: ModuleHealth {
                state: HealthState::Starting,
                last_message: None,
            },
            pending: None,
            queued_events: Vec::new(),
            deferred_error: None,
            completed: RecentIds::new(tracked),
            event_message_ids: RecentIds::new(tracked),
            event_idempotency_keys: RecentIds::new(tracked),
            cleaned: false,
        };
        if let Err(error) = process.wait_for_ready() {
            process.health.state = HealthState::Unhealthy;
            process.terminate_now();
            return Err(error);
        }
        Ok(process)
    }

    pub fn health(&self) -> &ModuleHealth {
        &self.health
    }

    pub fn diagnostics(&self) -> ModuleDiagnostics {
        let capture = self
            .stderr
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        ModuleDiagnostics {
            stderr: capture.bytes.clone(),
            truncated: capture.truncated,
        }
    }

    pub fn invoke(
        &mut self,
        command: ProtocolEnvelope,
    ) -> Result<ProtocolEnvelope, ModuleHostError> {
        if self.health.state != HealthState::Ready || self.cleaned {
            return Err(ModuleHostError::NotReady);
        }
        if command.kind != MessageKind::Command {
            return Err(ModuleHostError::InvalidCommandKind);
        }
        self.validate_module(&command)?;
        if let Err(violations) = command.validate() {
            return Err(ModuleHostError::InvalidEnvelope(violations));
        }
        self.validate_command_scope(&command)?;
        if self.completed.contains(&command.message_id) {
            return Err(ModuleHostError::MessageIdReused(command.message_id));
        }

        let deadline = checked_deadline(self.limits.command_timeout)?;
        if let Err(error) = self.drain_idle_before_command() {
            return Err(self.fail(error));
        }
        let pending = PendingCommand {
            message_id: command.message_id.clone(),
            name: command.name.clone(),
            organization_id: command.organization_id.clone(),
            device_id: command.device_id.clone(),
        };
        self.pending = Some(pending.clone());
        if let Err(error) = self.dispatch(command, deadline) {
            self.pending = None;
            return Err(self.fail(error));
        }

        loop {
            let incoming = match self.recv_until(deadline, TimeoutPhase::Command) {
                Ok(incoming) => incoming,
                Err(error) => {
                    self.pending = None;
                    return Err(self.fail(error));
                }
            };
            match self.handle_pending_message(incoming, &pending) {
                Ok(Some(result)) => {
                    self.pending = None;
                    self.completed.insert(result.message_id.clone());
                    return Ok(result);
                }
                Ok(None) => {}
                Err(error) => {
                    self.pending = None;
                    return Err(self.fail(error));
                }
            }
        }
    }

    pub fn events(&mut self) -> Result<Vec<ProtocolEnvelope>, ModuleHostError> {
        if !self.queued_events.is_empty() {
            return Ok(std::mem::take(&mut self.queued_events));
        }
        if let Some(error) = self.deferred_error.take() {
            return Err(error);
        }
        if self.cleaned {
            return Ok(Vec::new());
        }
        if self.incoming_overflow.swap(false, Ordering::AcqRel) {
            return Err(self.fail(ModuleHostError::QueueOverflow));
        }

        for _ in 0..self.limits.max_frames_per_poll {
            let message = match self.incoming.try_recv() {
                Ok(message) => message,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    let error = self.handle_eof();
                    if self.queued_events.is_empty() {
                        return Err(error);
                    }
                    self.deferred_error = Some(error);
                    break;
                }
            };
            if let Err(error) = self.handle_idle_message(message) {
                let error = self.fail(error);
                if self.queued_events.is_empty() {
                    return Err(error);
                }
                self.deferred_error = Some(error);
                break;
            }
        }

        if self.incoming_overflow.swap(false, Ordering::AcqRel) {
            let error = self.fail(ModuleHostError::QueueOverflow);
            if self.queued_events.is_empty() {
                return Err(error);
            }
            self.deferred_error = Some(error);
        }
        if !self.queued_events.is_empty() {
            return Ok(std::mem::take(&mut self.queued_events));
        }
        if let Some(error) = self.deferred_error.take() {
            return Err(error);
        }
        Ok(Vec::new())
    }

    pub fn shutdown(&mut self) -> Result<ShutdownOutcome, ModuleHostError> {
        if self.cleaned {
            return Ok(ShutdownOutcome::Graceful);
        }
        self.close_writer();
        let graceful_deadline = checked_deadline(self.limits.shutdown_timeout)?;
        let graceful = self.wait_for_exit_until(graceful_deadline)?.is_some();
        if !graceful {
            self.kill_process_tree();
        }
        let cleanup_deadline = checked_deadline(self.limits.shutdown_timeout)?;
        let _ = self.wait_for_exit_until(cleanup_deadline);
        self.finish_workers(cleanup_deadline);
        self.cleaned = true;
        self.pending = None;
        self.health.state = HealthState::Exited;
        Ok(if graceful {
            ShutdownOutcome::Graceful
        } else {
            ShutdownOutcome::Forced
        })
    }

    fn wait_for_ready(&mut self) -> Result<(), ModuleHostError> {
        let deadline = checked_deadline(self.limits.startup_timeout)?;
        let incoming = self.recv_until(deadline, TimeoutPhase::Startup)?;
        match incoming {
            ReaderMessage::Envelope(envelope) => {
                self.validate_module(&envelope)?;
                if envelope.kind != MessageKind::Health || envelope.name != "ready" {
                    return Err(ModuleHostError::UnexpectedHandshake(envelope.name));
                }
                if !reports_healthy(&envelope) {
                    return Err(ModuleHostError::UnexpectedHandshake(format!(
                        "ready with status {}",
                        envelope.payload.get("status").unwrap_or(&Value::Null)
                    )));
                }
                self.update_health(envelope);
                Ok(())
            }
            other => Err(self.reader_message_error(other)),
        }
    }

    fn dispatch(
        &mut self,
        envelope: ProtocolEnvelope,
        deadline: Instant,
    ) -> Result<(), ModuleHostError> {
        let (completed, completion) = mpsc::sync_channel(1);
        let request = WriterRequest::Frame {
            envelope: Box::new(envelope),
            completed,
        };
        let writer = self
            .writer
            .as_ref()
            .ok_or(ModuleHostError::WriterUnavailable)?;
        match writer.try_send(request) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => return Err(ModuleHostError::QueueOverflow),
            Err(TrySendError::Disconnected(_)) => {
                return Err(ModuleHostError::WriterUnavailable);
            }
        }
        let remaining =
            remaining_until(deadline, TimeoutPhase::Command, self.limits.command_timeout)?;
        match completion.recv_timeout(remaining) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => Err(ModuleHostError::Frame(error)),
            Err(RecvTimeoutError::Timeout) => Err(ModuleHostError::Timeout {
                phase: TimeoutPhase::Command,
                timeout: self.limits.command_timeout,
            }),
            Err(RecvTimeoutError::Disconnected) => Err(ModuleHostError::WriterUnavailable),
        }
    }

    fn recv_until(
        &mut self,
        deadline: Instant,
        phase: TimeoutPhase,
    ) -> Result<ReaderMessage, ModuleHostError> {
        if self.incoming_overflow.swap(false, Ordering::AcqRel) {
            return Err(ModuleHostError::QueueOverflow);
        }
        let timeout = match phase {
            TimeoutPhase::Startup => self.limits.startup_timeout,
            TimeoutPhase::Command => self.limits.command_timeout,
        };
        let remaining = remaining_until(deadline, phase, timeout)?;
        match self.incoming.recv_timeout(remaining) {
            Ok(message) => Ok(message),
            Err(RecvTimeoutError::Timeout) => Err(ModuleHostError::Timeout { phase, timeout }),
            Err(RecvTimeoutError::Disconnected) => Err(self.handle_eof()),
        }
    }

    /// Reads every frame that arrived while no command was pending, so an
    /// orphan or duplicate response is rejected before the next command is
    /// written. Events move to the event queue, which has its own bound. The
    /// drain stops after the channel capacity plus the event queue capacity:
    /// a module that keeps producing frames faster than that is flooding.
    fn drain_idle_before_command(&mut self) -> Result<(), ModuleHostError> {
        if self.incoming_overflow.swap(false, Ordering::AcqRel) {
            return Err(ModuleHostError::QueueOverflow);
        }
        let budget = self.limits.max_pending_frames + self.limits.max_queued_events;
        for _ in 0..budget {
            match self.incoming.try_recv() {
                Ok(message) => self.handle_idle_message(message)?,
                Err(TryRecvError::Empty) => return Ok(()),
                Err(TryRecvError::Disconnected) => return Err(self.handle_eof()),
            }
        }
        match self.incoming.try_recv() {
            Err(TryRecvError::Empty) => Ok(()),
            Err(TryRecvError::Disconnected) => Err(self.handle_eof()),
            Ok(_) => Err(ModuleHostError::QueueOverflow),
        }
    }

    fn handle_pending_message(
        &mut self,
        message: ReaderMessage,
        pending: &PendingCommand,
    ) -> Result<Option<ProtocolEnvelope>, ModuleHostError> {
        let envelope = match message {
            ReaderMessage::Envelope(envelope) => envelope,
            other => return Err(self.reader_message_error(other)),
        };
        self.validate_module(&envelope)?;
        match envelope.kind {
            MessageKind::Event => {
                self.accept_event(envelope)?;
                Ok(None)
            }
            MessageKind::Health => {
                self.update_health(envelope);
                Ok(None)
            }
            MessageKind::Result | MessageKind::Error => {
                if envelope.message_id != pending.message_id {
                    return Err(ModuleHostError::UnexpectedResponse {
                        expected: pending.message_id.clone(),
                        actual: envelope.message_id,
                    });
                }
                // A result names the command it answers. An error carries its
                // own module-namespaced error name, which `validate()` checks.
                if envelope.kind == MessageKind::Result && envelope.name != pending.name {
                    return Err(ModuleHostError::UnexpectedResponseName {
                        expected: pending.name.clone(),
                        actual: envelope.name,
                    });
                }
                if envelope.organization_id != pending.organization_id {
                    return Err(ModuleHostError::UnexpectedOrganization {
                        expected: pending.organization_id.clone(),
                        actual: envelope.organization_id,
                    });
                }
                if envelope.device_id != pending.device_id {
                    return Err(ModuleHostError::UnexpectedDevice {
                        expected: pending.device_id.clone(),
                        actual: envelope.device_id,
                    });
                }
                Ok(Some(envelope))
            }
            MessageKind::Command => Err(ModuleHostError::UnexpectedHandshake(
                "command from module".to_owned(),
            )),
        }
    }

    fn handle_idle_message(&mut self, message: ReaderMessage) -> Result<(), ModuleHostError> {
        let envelope = match message {
            ReaderMessage::Envelope(envelope) => envelope,
            other => return Err(self.reader_message_error(other)),
        };
        self.validate_module(&envelope)?;
        match envelope.kind {
            MessageKind::Event => self.accept_event(envelope),
            MessageKind::Health => {
                self.update_health(envelope);
                Ok(())
            }
            MessageKind::Result | MessageKind::Error => {
                if self.completed.contains(&envelope.message_id) {
                    Err(ModuleHostError::DuplicateResponse(envelope.message_id))
                } else {
                    Err(ModuleHostError::OrphanResponse(envelope.message_id))
                }
            }
            MessageKind::Command => Err(ModuleHostError::UnexpectedHandshake(
                "command from module".to_owned(),
            )),
        }
    }

    fn accept_event(&mut self, envelope: ProtocolEnvelope) -> Result<(), ModuleHostError> {
        self.validate_event_scope(&envelope)?;
        let idempotency_key = envelope
            .idempotency_key
            .as_deref()
            .expect("validated event has an idempotency key");
        if self.event_message_ids.contains(&envelope.message_id)
            || self.event_idempotency_keys.contains(idempotency_key)
        {
            return Ok(());
        }
        if self.queued_events.len() == self.limits.max_queued_events {
            return Err(ModuleHostError::QueueOverflow);
        }
        self.event_message_ids.insert(envelope.message_id.clone());
        self.event_idempotency_keys
            .insert(idempotency_key.to_owned());
        self.queued_events.push(envelope);
        Ok(())
    }

    fn validate_module(&self, envelope: &ProtocolEnvelope) -> Result<(), ModuleHostError> {
        if envelope.module_id == self.installed.module_id() {
            Ok(())
        } else {
            Err(ModuleHostError::WrongModule {
                expected: self.installed.module_id().to_owned(),
                actual: envelope.module_id.clone(),
            })
        }
    }

    fn validate_command_scope(&self, command: &ProtocolEnvelope) -> Result<(), ModuleHostError> {
        if command.organization_id.as_deref() != Some(self.scope.organization_id.as_str()) {
            return Err(ModuleHostError::OutOfScope {
                message_id: command.message_id.clone(),
                field: "organizationId",
                expected: Some(self.scope.organization_id.clone()),
                actual: command.organization_id.clone(),
            });
        }
        if command.device_id != self.scope.device_id {
            return Err(ModuleHostError::OutOfScope {
                message_id: command.message_id.clone(),
                field: "deviceId",
                expected: self.scope.device_id.clone(),
                actual: command.device_id.clone(),
            });
        }
        Ok(())
    }

    /// An event belongs to the session organization. It may omit the device
    /// for organization-wide changes, but it never names another device.
    fn validate_event_scope(&self, event: &ProtocolEnvelope) -> Result<(), ModuleHostError> {
        if event.organization_id.as_deref() != Some(self.scope.organization_id.as_str()) {
            return Err(ModuleHostError::OutOfScope {
                message_id: event.message_id.clone(),
                field: "organizationId",
                expected: Some(self.scope.organization_id.clone()),
                actual: event.organization_id.clone(),
            });
        }
        if event.device_id.is_some() && event.device_id != self.scope.device_id {
            return Err(ModuleHostError::OutOfScope {
                message_id: event.message_id.clone(),
                field: "deviceId",
                expected: self.scope.device_id.clone(),
                actual: event.device_id.clone(),
            });
        }
        Ok(())
    }

    /// A health report moves a live session between `Ready` and `Unhealthy`.
    /// Only `status: "ready"` or `status: "ok"` counts as healthy; any other
    /// status, such as `degraded` or `failing`, stops command dispatch until
    /// the module reports a healthy status again.
    fn update_health(&mut self, envelope: ProtocolEnvelope) {
        if self.cleaned {
            return;
        }
        let state = if reports_healthy(&envelope) {
            HealthState::Ready
        } else {
            HealthState::Unhealthy
        };
        self.health = ModuleHealth {
            state,
            last_message: Some(envelope),
        };
    }

    fn reader_message_error(&mut self, message: ReaderMessage) -> ModuleHostError {
        match message {
            ReaderMessage::Frame(error) => ModuleHostError::Frame(error),
            ReaderMessage::InvalidEnvelope(violations) => {
                ModuleHostError::InvalidEnvelope(violations)
            }
            ReaderMessage::Eof => self.handle_eof(),
            ReaderMessage::Envelope(_) => unreachable!("envelopes are handled by the caller"),
        }
    }

    fn handle_eof(&mut self) -> ModuleHostError {
        let wait = self.limits.shutdown_timeout.min(Duration::from_millis(100));
        let observation_deadline = Instant::now()
            .checked_add(wait)
            .unwrap_or_else(Instant::now);
        let status = self
            .wait_for_exit_until(observation_deadline)
            .ok()
            .flatten();
        let code = status.as_ref().and_then(ExitStatus::code);
        if status.is_none() {
            self.kill_process_tree();
        }
        self.close_writer();
        let cleanup_wait = self.limits.shutdown_timeout.min(Duration::from_secs(1));
        let cleanup_deadline = Instant::now()
            .checked_add(cleanup_wait)
            .unwrap_or_else(Instant::now);
        let _ = self.wait_for_exit_until(cleanup_deadline);
        self.finish_workers(cleanup_deadline);
        self.cleaned = true;
        self.pending = None;
        self.health.state = HealthState::Exited;
        ModuleHostError::Exited { code }
    }

    fn fail(&mut self, error: ModuleHostError) -> ModuleHostError {
        if !matches!(self.health.state, HealthState::Exited) {
            self.health.state = HealthState::Unhealthy;
        }
        self.pending = None;
        self.terminate_now();
        error
    }

    fn terminate_now(&mut self) {
        if self.cleaned {
            return;
        }
        self.close_writer();
        self.kill_process_tree();
        let deadline = Instant::now()
            .checked_add(self.limits.shutdown_timeout)
            .unwrap_or_else(Instant::now);
        let _ = self.wait_for_exit_until(deadline);
        self.finish_workers(deadline);
        self.cleaned = true;
    }

    fn close_writer(&mut self) {
        if let Some(writer) = self.writer.take() {
            let _ = writer.try_send(WriterRequest::Close);
        }
    }

    /// Waits for the module process to exit. Once it has exited, the rest of
    /// its process tree is stopped before the exit status is collected: on
    /// Unix the unreaped leader keeps its process-group ID reserved, so the
    /// group signal cannot reach an unrelated process that reused the ID.
    fn wait_for_exit_until(
        &mut self,
        deadline: Instant,
    ) -> Result<Option<ExitStatus>, std::io::Error> {
        if let Some(status) = self.exit_status {
            return Ok(Some(status));
        }
        loop {
            if has_exited(&mut self.child)? {
                self.tree.terminate();
                let status = self.child.wait()?;
                self.exit_status = Some(status);
                return Ok(Some(status));
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn kill_process_tree(&mut self) {
        if self.exit_status.is_some() {
            // The tree was stopped before the leader was reaped.
            return;
        }
        self.tree.terminate();
        let _ = self.child.kill();
    }

    fn finish_workers(&mut self, deadline: Instant) {
        for worker in &mut self.workers {
            worker.finish_until(deadline);
        }
        self.workers.clear();
    }
}

impl Drop for ModuleProcess {
    fn drop(&mut self) {
        if !self.cleaned {
            self.terminate_now();
        }
    }
}

fn writer_loop(mut stdin: ChildStdin, receiver: Receiver<WriterRequest>, frame_limit: usize) {
    while let Ok(request) = receiver.recv() {
        match request {
            WriterRequest::Frame {
                envelope,
                completed,
            } => {
                let result = write_frame(&mut stdin, &envelope, frame_limit);
                let failed = result.is_err();
                let _ = completed.send(result);
                if failed {
                    break;
                }
            }
            WriterRequest::Close => break,
        }
    }
}

fn checked_deadline(timeout: Duration) -> Result<Instant, ModuleHostError> {
    Instant::now()
        .checked_add(timeout)
        .ok_or(ModuleHostError::InvalidLimits("timeout deadline"))
}

fn remaining_until(
    deadline: Instant,
    phase: TimeoutPhase,
    timeout: Duration,
) -> Result<Duration, ModuleHostError> {
    deadline
        .checked_duration_since(Instant::now())
        .ok_or(ModuleHostError::Timeout { phase, timeout })
}

/// Starts the module with the launcher its entrypoint needs, a cleared
/// environment, and private piped standard streams.
fn launch(installed: &InstalledModule, options: &LaunchOptions) -> Result<Child, ModuleHostError> {
    let candidates = launch_candidates(installed.executable(), cfg!(windows));
    let last = candidates.len() - 1;
    for (index, (program, arguments)) in candidates.into_iter().enumerate() {
        let mut command = Command::new(&program);
        configure_process_group(&mut command);
        command
            .args(&arguments)
            .arg("--stdio")
            .current_dir(installed.version_root())
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for name in &options.inherited_environment {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        command.envs(
            options
                .environment
                .iter()
                .map(|(name, value)| (name, value)),
        );
        match command.spawn() {
            Ok(child) => return Ok(child),
            Err(source) if source.kind() == std::io::ErrorKind::NotFound && index < last => {}
            Err(source) => {
                return Err(ModuleHostError::Spawn {
                    path: program.into(),
                    source,
                });
            }
        }
    }
    unreachable!("every launch candidate list ends with a returning attempt")
}

/// Programs that can start an entrypoint, in order of preference. A later
/// candidate is tried only when the earlier program is not installed.
///
/// Compiled executables start directly. Framework-dependent .NET assemblies,
/// Java archives, Python scripts, and JavaScript files start through their
/// runtime. Only the entrypoint file is hash-checked; the runtime itself is
/// whatever the endpoint has installed on `PATH`.
fn launch_candidates(entrypoint: &Path, windows: bool) -> Vec<(OsString, Vec<OsString>)> {
    let path = entrypoint.as_os_str().to_os_string();
    let extension = entrypoint
        .extension()
        .and_then(OsStr::to_str)
        .map(str::to_ascii_lowercase);
    let through = |program: &str, flags: &[&str]| {
        let mut arguments: Vec<OsString> = flags.iter().map(OsString::from).collect();
        arguments.push(path.clone());
        (OsString::from(program), arguments)
    };
    match extension.as_deref() {
        Some("dll") => vec![through("dotnet", &[])],
        Some("jar") => vec![through("java", &["-jar"])],
        Some("py") if windows => vec![
            through("py", &["-3"]),
            through("python", &[]),
            through("python3", &[]),
        ],
        Some("py") => vec![through("python3", &[]), through("python", &[])],
        Some("js" | "mjs" | "cjs") => vec![through("node", &[])],
        _ => vec![(path.clone(), Vec::new())],
    }
}

fn reports_healthy(envelope: &ProtocolEnvelope) -> bool {
    matches!(
        envelope.payload.get("status").and_then(Value::as_str),
        Some("ready" | "ok")
    )
}

/// Reports whether the child has exited without collecting its exit status.
#[cfg(unix)]
fn has_exited(child: &mut Child) -> std::io::Result<bool> {
    let process_id: libc::id_t = child.id();
    loop {
        // SAFETY: `siginfo_t` is plain data, and an all-zero value is how
        // POSIX asks callers to detect "no child changed state" under WNOHANG.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        // SAFETY: `info` is a valid, writable `siginfo_t`; WNOWAIT leaves the
        // child waitable so `Child::wait` collects the status afterwards.
        let result = unsafe {
            libc::waitid(
                libc::P_PID,
                process_id,
                &mut info,
                libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
            )
        };
        if result == 0 {
            // SAFETY: waitid filled `info` for a child-state report or left it
            // zeroed; reading `si_pid` is valid in both cases.
            return Ok(unsafe { info.si_pid() } != 0);
        }
        let error = std::io::Error::last_os_error();
        if error.kind() != std::io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

/// Windows keeps the process ID reserved while `Child` holds its handle, so
/// collecting the status here cannot let another process take the ID.
#[cfg(not(unix))]
fn has_exited(child: &mut Child) -> std::io::Result<bool> {
    Ok(child.try_wait()?.is_some())
}

#[cfg(unix)]
fn configure_process_group(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    command.process_group(0);
}

#[cfg(windows)]
fn configure_process_group(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    command.creation_flags(CREATE_NEW_PROCESS_GROUP);
}

#[cfg(not(any(unix, windows)))]
fn configure_process_group(_command: &mut Command) {}

/// The module process and every descendant it starts.
///
/// On Unix this is the process group the module leads. Callers stop the group
/// only while the leader is unreaped, which keeps the group ID from being
/// reused.
#[cfg(unix)]
struct ProcessTree {
    group: Option<libc::pid_t>,
}

#[cfg(unix)]
impl ProcessTree {
    fn attach(child: &Child) -> std::io::Result<Self> {
        Ok(Self {
            group: libc::pid_t::try_from(child.id()).ok(),
        })
    }

    fn terminate(&self) {
        if let Some(group) = self.group {
            // SAFETY: the child was created as leader of this process group
            // and is not reaped yet. A negative PID addresses only that group,
            // never the host process.
            unsafe {
                libc::kill(-group, libc::SIGKILL);
            }
        }
    }
}

/// The module process and every descendant it starts, held in a Job Object.
///
/// Processes the module starts join the job automatically. Closing the job
/// handle kills whatever is still running, so a descendant that inherited the
/// protocol pipes cannot outlive the session.
#[cfg(windows)]
struct ProcessTree {
    job: windows_sys::Win32::Foundation::HANDLE,
}

// SAFETY: a Job Object handle is a kernel handle that any thread may use; this
// type only terminates and closes it.
#[cfg(windows)]
unsafe impl Send for ProcessTree {}

#[cfg(windows)]
impl ProcessTree {
    fn attach(child: &Child) -> std::io::Result<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        };

        // SAFETY: null attributes and name create an unnamed job with the
        // default security descriptor.
        let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if job.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let tree = Self { job };
        // SAFETY: the structure is plain data; zero is "no limit" for every
        // field except the flag set below.
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: `limits` is a valid structure of the declared class and size.
        let configured = unsafe {
            SetInformationJobObject(
                tree.job,
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&limits).cast(),
                u32::try_from(std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>())
                    .expect("job limit structure size fits in u32"),
            )
        };
        if configured == 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: both handles are open; the child handle stays owned by
        // `Child`.
        let assigned = unsafe { AssignProcessToJobObject(tree.job, child.as_raw_handle().cast()) };
        if assigned == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(tree)
    }

    fn terminate(&self) {
        // SAFETY: the job handle is open until `drop`.
        unsafe {
            windows_sys::Win32::System::JobObjects::TerminateJobObject(self.job, 1);
        }
    }
}

#[cfg(windows)]
impl Drop for ProcessTree {
    fn drop(&mut self) {
        // SAFETY: the handle was created by `attach` and is closed only here.
        // KILL_ON_JOB_CLOSE stops anything still running in the job.
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.job);
        }
    }
}

#[cfg(not(any(unix, windows)))]
struct ProcessTree;

#[cfg(not(any(unix, windows)))]
impl ProcessTree {
    fn attach(_child: &Child) -> std::io::Result<Self> {
        Ok(Self)
    }

    fn terminate(&self) {}
}

#[cfg(test)]
mod launcher_tests {
    use std::ffi::OsString;
    use std::path::Path;

    use super::launch_candidates;

    fn programs(entrypoint: &str, windows: bool) -> Vec<(String, Vec<String>)> {
        launch_candidates(Path::new(entrypoint), windows)
            .into_iter()
            .map(|(program, arguments)| {
                (
                    program.to_string_lossy().into_owned(),
                    arguments
                        .iter()
                        .map(|argument: &OsString| argument.to_string_lossy().into_owned())
                        .collect(),
                )
            })
            .collect()
    }

    #[test]
    fn compiled_executables_start_directly() {
        assert_eq!(
            programs("/m/bin/employee-monitoring", false),
            [("/m/bin/employee-monitoring".to_owned(), vec![])]
        );
        assert_eq!(
            programs("C:/m/bin/employee-monitoring.exe", true),
            [("C:/m/bin/employee-monitoring.exe".to_owned(), vec![])]
        );
    }

    #[test]
    fn runtime_entrypoints_start_through_their_runtime() {
        assert_eq!(
            programs("/m/bin/Belf.Calendar.Module.dll", false),
            [(
                "dotnet".to_owned(),
                vec!["/m/bin/Belf.Calendar.Module.dll".to_owned()]
            )]
        );
        assert_eq!(
            programs("/m/bin/calendar.jar", false),
            [(
                "java".to_owned(),
                vec!["-jar".to_owned(), "/m/bin/calendar.jar".to_owned()]
            )]
        );
        assert_eq!(
            programs("/m/runtime/index.js", false),
            [("node".to_owned(), vec!["/m/runtime/index.js".to_owned()])]
        );
    }

    #[test]
    fn python_falls_back_across_platform_launchers() {
        let unix: Vec<_> = programs("/m/runtime/main.py", false)
            .into_iter()
            .map(|(program, _)| program)
            .collect();
        assert_eq!(unix, ["python3", "python"]);
        let windows = programs("C:/m/runtime/main.py", true);
        assert_eq!(
            windows[0],
            (
                "py".to_owned(),
                vec!["-3".to_owned(), "C:/m/runtime/main.py".to_owned()]
            )
        );
        assert_eq!(windows.len(), 3);
    }
}
