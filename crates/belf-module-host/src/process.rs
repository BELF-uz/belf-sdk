use std::collections::{HashSet, VecDeque};
use std::fmt;
use std::io::{BufReader, Read};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use belf_module_protocol::{FrameError, FrameReader, MessageKind, ProtocolEnvelope, write_frame};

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
    limits: HostLimits,
    child: Child,
    process_id: u32,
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
    pub fn spawn(installed: InstalledModule, limits: HostLimits) -> Result<Self, ModuleHostError> {
        limits.validate()?;
        let installed = installed.revalidate_for_launch()?;
        let mut command = Command::new(installed.executable());
        configure_process_group(&mut command);
        let mut child = command
            .arg("--stdio")
            .current_dir(installed.version_root())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|source| ModuleHostError::Spawn {
                path: installed.executable().to_path_buf(),
                source,
            })?;
        let process_id = child.id();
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
            limits,
            child,
            process_id,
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
        } else {
            self.kill_descendants();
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

    fn drain_idle_before_command(&mut self) -> Result<(), ModuleHostError> {
        if self.incoming_overflow.swap(false, Ordering::AcqRel) {
            return Err(ModuleHostError::QueueOverflow);
        }
        for _ in 0..self.limits.max_frames_per_poll {
            match self.incoming.try_recv() {
                Ok(message) => self.handle_idle_message(message)?,
                Err(TryRecvError::Empty) => return Ok(()),
                Err(TryRecvError::Disconnected) => return Err(self.handle_eof()),
            }
        }
        match self.incoming.try_recv() {
            Err(TryRecvError::Empty) => Ok(()),
            Err(TryRecvError::Disconnected) => Err(self.handle_eof()),
            Ok(message) => {
                self.handle_idle_message(message)?;
                Err(ModuleHostError::QueueOverflow)
            }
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
                if envelope.name != pending.name {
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

    fn update_health(&mut self, envelope: ProtocolEnvelope) {
        if matches!(
            self.health.state,
            HealthState::Starting | HealthState::Ready
        ) {
            self.health = ModuleHealth {
                state: HealthState::Ready,
                last_message: Some(envelope),
            };
        }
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
        let code = status.as_ref().and_then(std::process::ExitStatus::code);
        if status.is_none() {
            self.kill_process_tree();
        } else {
            self.kill_descendants();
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

    fn wait_for_exit_until(
        &mut self,
        deadline: Instant,
    ) -> Result<Option<std::process::ExitStatus>, std::io::Error> {
        loop {
            if let Some(status) = self.child.try_wait()? {
                return Ok(Some(status));
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn kill_process_tree(&mut self) {
        terminate_process_group(self.process_id);
        let _ = self.child.kill();
    }

    fn kill_descendants(&self) {
        terminate_process_group(self.process_id);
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

#[cfg(unix)]
fn terminate_process_group(process_id: u32) {
    if let Ok(process_group) = i32::try_from(process_id) {
        // SAFETY: the child was created as leader of this process group. A
        // negative PID addresses only that group, never the host process.
        unsafe {
            libc::kill(-process_group, libc::SIGKILL);
        }
    }
}

#[cfg(windows)]
fn terminate_process_group(process_id: u32) {
    let _ = Command::new("taskkill")
        .args(["/PID", &process_id.to_string(), "/T", "/F"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

#[cfg(not(any(unix, windows)))]
fn terminate_process_group(_process_id: u32) {}
