//! Runtime-only types and framing for BELF Module Protocol v1.

mod envelope;
mod framing;

pub use envelope::{MessageKind, ProtocolEnvelope, ProtocolViolation, is_canonical_module_id};
pub use framing::{FrameError, FrameReader, write_frame};
