//! Runtime-only types and framing for BELF Module Protocol v1.

mod envelope;
mod framing;
mod profile;

pub use envelope::{MessageKind, ProtocolEnvelope, ProtocolViolation, is_canonical_module_id};
pub use framing::{FrameError, FrameReader, write_frame};

pub use profile::{
    ExecutionProfile, ExecutionProfileKind, ExecutionTransport, NATIVE_PLATFORMS, ServiceLifecycle,
    current_platform,
};
