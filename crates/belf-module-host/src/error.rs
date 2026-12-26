use std::path::PathBuf;
use std::time::Duration;

use belf_module_protocol::{FrameError, ProtocolViolation};
use thiserror::Error;

use crate::InstallError;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimeoutPhase {
    Startup,
    Command,
}

#[derive(Debug, Error)]
pub enum ModuleHostError {
    #[error("installed module validation failed: {0}")]
    Install(#[from] InstallError),
    #[error("invalid module host limits: {0}")]
    InvalidLimits(&'static str),
    #[error("failed to start native module with `{path}`: {source}")]
    Spawn {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("native module process did not expose its {0} pipe")]
    MissingPipe(&'static str),
    #[error("native module protocol frame failed: {0}")]
    Frame(#[from] FrameError),
    #[error("native module emitted an invalid protocol envelope: {0:?}")]
    InvalidEnvelope(Vec<ProtocolViolation>),
    #[error("expected module `{expected}`, received envelope from `{actual}`")]
    WrongModule { expected: String, actual: String },
    #[error("expected a ready health handshake, received `{0}`")]
    UnexpectedHandshake(String),
    #[error("module invocation requires a command envelope")]
    InvalidCommandKind,
    #[error("module process is not ready")]
    NotReady,
    #[error("message ID `{0}` was already completed")]
    MessageIdReused(String),
    #[error("module response `{actual}` did not match pending command `{expected}`")]
    UnexpectedResponse { expected: String, actual: String },
    #[error("module response name `{actual}` did not match pending command `{expected}`")]
    UnexpectedResponseName { expected: String, actual: String },
    #[error("module response organization {actual:?} did not match pending command {expected:?}")]
    UnexpectedOrganization {
        expected: Option<String>,
        actual: Option<String>,
    },
    #[error("module response device {actual:?} did not match pending device {expected:?}")]
    UnexpectedDevice {
        expected: Option<String>,
        actual: Option<String>,
    },
    #[error("message `{message_id}` {field} {actual:?} is outside the session scope {expected:?}")]
    OutOfScope {
        message_id: String,
        field: &'static str,
        expected: Option<String>,
        actual: Option<String>,
    },
    #[error("module emitted duplicate terminal response for `{0}`")]
    DuplicateResponse(String),
    #[error("module emitted terminal response `{0}` without a pending command")]
    OrphanResponse(String),
    #[error("module protocol queue exceeded its configured bound")]
    QueueOverflow,
    #[error("module stdin writer is unavailable")]
    WriterUnavailable,
    #[error("module {phase:?} timed out after {timeout:?}")]
    Timeout {
        phase: TimeoutPhase,
        timeout: Duration,
    },
    #[error("module process exited with code {code:?}")]
    Exited { code: Option<i32> },
    #[error("module process I/O failed: {0}")]
    ProcessIo(#[from] std::io::Error),
}
