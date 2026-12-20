use std::collections::HashSet;
use std::fmt;
use std::io::{BufReader, Read};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use belf_module_protocol::{FrameError, FrameReader, MessageKind, ProtocolEnvelope, write_frame};

use crate::{InstalledModule, ModuleHostError, TimeoutPhase};

#[derive(Clone, Debug)]
pub struct HostLimits {
    pub max_frame_bytes: usize,
    pub startup_timeout: Duration,
    pub command_timeout: Duration,
    pub shutdown_timeout: Duration,
    pub max_stderr_bytes: usize,
}

impl Default for HostLimits {
    fn default() -> Self {
        Self {
            max_frame_bytes: 1024 * 1024,
            startup_timeout: Duration::from_secs(10),
            command_timeout: Duration::from_secs(30),
            shutdown_timeout: Duration::from_secs(2),
            max_stderr_bytes: 64 * 1024,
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

#[derive(Default)]
struct StderrCapture {
    bytes: Vec<u8>,
    truncated: bool,
}

pub struct ModuleProcess {
    installed: InstalledModule,
    limits: HostLimits,
    child: Child,
    stdin: Option<ChildStdin>,
    incoming: Receiver<ReaderMessage>,
    reader_thread: Option<JoinHandle<()>>,
    stderr_thread: Option<JoinHandle<()>>,
    stderr: Arc<Mutex<StderrCapture>>,
    health: ModuleHealth,
    queued_events: Vec<ProtocolEnvelope>,
    completed: HashSet<String>,
}

impl fmt::Debug for ModuleProcess {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ModuleProcess")
            .field("module_id", &self.installed.module_id)
            .field("version", &self.installed.version)
            .field("health", &self.health)
            .finish_non_exhaustive()
    }
}

impl ModuleProcess {
    pub fn spawn(installed: InstalledModule, limits: HostLimits) -> Result<Self, ModuleHostError> {
        let mut child = Command::new(&installed.executable)
            .arg("--stdio")
            .current_dir(&installed.version_root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|source| ModuleHostError::Spawn {
                path: installed.executable.clone(),
                source,
            })?;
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

        let (sender, incoming) = mpsc::channel();
        let frame_limit = limits.max_frame_bytes;
        let reader_thread = thread::spawn(move || {
            let mut reader = FrameReader::new(BufReader::new(stdout), frame_limit);
            loop {
                match reader.read_frame() {
                    Ok(Some(envelope)) => match envelope.validate() {
                        Ok(()) => {
                            if sender.send(ReaderMessage::Envelope(envelope)).is_err() {
                                break;
                            }
                        }
                        Err(violations) => {
                            let _ = sender.send(ReaderMessage::InvalidEnvelope(violations));
                            break;
                        }
                    },
                    Ok(None) => {
                        let _ = sender.send(ReaderMessage::Eof);
                        break;
                    }
                    Err(error) => {
                        let _ = sender.send(ReaderMessage::Frame(error));
                        break;
                    }
                }
            }
        });

        let stderr = Arc::new(Mutex::new(StderrCapture::default()));
        let stderr_capture = Arc::clone(&stderr);
        let stderr_limit = limits.max_stderr_bytes;
        let stderr_thread = thread::spawn(move || {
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

        let mut process = Self {
            installed,
            limits,
            child,
            stdin: Some(stdin),
            incoming,
            reader_thread: Some(reader_thread),
            stderr_thread: Some(stderr_thread),
            stderr,
            health: ModuleHealth {
                state: HealthState::Starting,
                last_message: None,
            },
            queued_events: Vec::new(),
            completed: HashSet::new(),
        };
        if let Err(error) = process.wait_for_ready() {
            process.terminate_quietly();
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
        if self.health.state != HealthState::Ready {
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

        let stdin = self.stdin.as_mut().ok_or(ModuleHostError::NotReady)?;
        write_frame(stdin, &command, self.limits.max_frame_bytes)?;
        let deadline = Instant::now() + self.limits.command_timeout;
        loop {
            let incoming = match self.recv_until(deadline) {
                Ok(incoming) => incoming,
                Err(ModuleHostError::Timeout { .. }) => {
                    self.health.state = HealthState::Unhealthy;
                    self.terminate_quietly();
                    return Err(ModuleHostError::Timeout {
                        phase: TimeoutPhase::Command,
                        timeout: self.limits.command_timeout,
                    });
                }
                Err(error) => return Err(error),
            };
            match incoming {
                ReaderMessage::Envelope(envelope) => {
                    self.validate_module(&envelope)?;
                    match envelope.kind {
                        MessageKind::Event => self.queued_events.push(envelope),
                        MessageKind::Health => self.update_health(envelope),
                        MessageKind::Result | MessageKind::Error => {
                            if envelope.message_id != command.message_id {
                                self.health.state = HealthState::Unhealthy;
                                return Err(ModuleHostError::UnexpectedResponse {
                                    expected: command.message_id,
                                    actual: envelope.message_id,
                                });
                            }
                            if envelope.name != command.name {
                                self.health.state = HealthState::Unhealthy;
                                return Err(ModuleHostError::UnexpectedResponseName {
                                    expected: command.name,
                                    actual: envelope.name,
                                });
                            }
                            self.completed.insert(envelope.message_id.clone());
                            return Ok(envelope);
                        }
                        MessageKind::Command => {
                            self.health.state = HealthState::Unhealthy;
                            return Err(ModuleHostError::UnexpectedHandshake(
                                "command from module".to_owned(),
                            ));
                        }
                    }
                }
                other => return Err(self.reader_failure(other)),
            }
        }
    }

    pub fn events(&mut self) -> Result<Vec<ProtocolEnvelope>, ModuleHostError> {
        loop {
            match self.incoming.try_recv() {
                Ok(ReaderMessage::Envelope(envelope)) => {
                    self.validate_module(&envelope)?;
                    match envelope.kind {
                        MessageKind::Event => self.queued_events.push(envelope),
                        MessageKind::Health => self.update_health(envelope),
                        MessageKind::Result | MessageKind::Error => {
                            self.health.state = HealthState::Unhealthy;
                            if self.completed.contains(&envelope.message_id) {
                                return Err(ModuleHostError::DuplicateResponse(
                                    envelope.message_id,
                                ));
                            }
                            return Err(ModuleHostError::OrphanResponse(envelope.message_id));
                        }
                        MessageKind::Command => {
                            self.health.state = HealthState::Unhealthy;
                            return Err(ModuleHostError::UnexpectedHandshake(
                                "command from module".to_owned(),
                            ));
                        }
                    }
                }
                Ok(other) => return Err(self.reader_failure(other)),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Err(self.exited_error()),
            }
        }
        Ok(std::mem::take(&mut self.queued_events))
    }

    pub fn shutdown(&mut self) -> Result<ShutdownOutcome, ModuleHostError> {
        self.stdin.take();
        let deadline = Instant::now() + self.limits.shutdown_timeout;
        loop {
            if self.child.try_wait()?.is_some() {
                self.health.state = HealthState::Exited;
                self.finish_threads();
                return Ok(ShutdownOutcome::Graceful);
            }
            if Instant::now() >= deadline {
                self.child.kill()?;
                let _ = self.child.wait();
                self.health.state = HealthState::Exited;
                self.finish_threads();
                return Ok(ShutdownOutcome::Forced);
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn wait_for_ready(&mut self) -> Result<(), ModuleHostError> {
        let deadline = Instant::now() + self.limits.startup_timeout;
        let incoming = match self.recv_until(deadline) {
            Ok(incoming) => incoming,
            Err(ModuleHostError::Timeout { .. }) => {
                return Err(ModuleHostError::Timeout {
                    phase: TimeoutPhase::Startup,
                    timeout: self.limits.startup_timeout,
                });
            }
            Err(error) => return Err(error),
        };
        match incoming {
            ReaderMessage::Envelope(envelope) => {
                self.validate_module(&envelope)?;
                if envelope.kind != MessageKind::Health || envelope.name != "ready" {
                    return Err(ModuleHostError::UnexpectedHandshake(envelope.name));
                }
                self.update_health(envelope);
                Ok(())
            }
            other => Err(self.reader_failure(other)),
        }
    }

    fn recv_until(&mut self, deadline: Instant) -> Result<ReaderMessage, ModuleHostError> {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return Err(ModuleHostError::Timeout {
                phase: TimeoutPhase::Command,
                timeout: Duration::ZERO,
            });
        };
        match self.incoming.recv_timeout(remaining) {
            Ok(message) => Ok(message),
            Err(RecvTimeoutError::Timeout) => Err(ModuleHostError::Timeout {
                phase: TimeoutPhase::Command,
                timeout: remaining,
            }),
            Err(RecvTimeoutError::Disconnected) => Err(self.exited_error()),
        }
    }

    fn validate_module(&self, envelope: &ProtocolEnvelope) -> Result<(), ModuleHostError> {
        if envelope.module_id == self.installed.module_id {
            Ok(())
        } else {
            Err(ModuleHostError::WrongModule {
                expected: self.installed.module_id.clone(),
                actual: envelope.module_id.clone(),
            })
        }
    }

    fn update_health(&mut self, envelope: ProtocolEnvelope) {
        self.health = ModuleHealth {
            state: HealthState::Ready,
            last_message: Some(envelope),
        };
    }

    fn reader_failure(&mut self, message: ReaderMessage) -> ModuleHostError {
        self.health.state = HealthState::Unhealthy;
        match message {
            ReaderMessage::Frame(error) => ModuleHostError::Frame(error),
            ReaderMessage::InvalidEnvelope(violations) => {
                ModuleHostError::InvalidEnvelope(violations)
            }
            ReaderMessage::Eof => self.exited_error(),
            ReaderMessage::Envelope(_) => unreachable!("envelopes are handled by the caller"),
        }
    }

    fn exited_error(&mut self) -> ModuleHostError {
        let deadline = Instant::now() + Duration::from_millis(100);
        let code = loop {
            match self.child.try_wait() {
                Ok(Some(status)) => break status.code(),
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
                Ok(None) | Err(_) => break None,
            }
        };
        self.health.state = HealthState::Exited;
        self.stdin.take();
        self.finish_threads();
        ModuleHostError::Exited { code }
    }

    fn terminate_quietly(&mut self) {
        self.stdin.take();
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
        self.finish_threads();
    }

    fn finish_threads(&mut self) {
        if let Some(thread) = self.reader_thread.take() {
            let _ = thread.join();
        }
        if let Some(thread) = self.stderr_thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for ModuleProcess {
    fn drop(&mut self) {
        if self.reader_thread.is_some() || self.stderr_thread.is_some() {
            let _ = self.shutdown();
        }
    }
}
