use std::io::{self, BufRead, Write};

use thiserror::Error;

use crate::ProtocolEnvelope;

#[derive(Debug, Error)]
pub enum FrameError {
    #[error("module protocol I/O failed: {0}")]
    Io(#[from] io::Error),
    #[error("module protocol frame is not valid UTF-8")]
    InvalidUtf8,
    #[error("module protocol frame is not valid JSON: {0}")]
    InvalidJson(serde_json::Error),
    #[error("module protocol frame exceeds {limit} bytes (observed at least {observed})")]
    FrameTooLarge { limit: usize, observed: usize },
    #[error("module protocol stream ended in the middle of a frame")]
    UnexpectedEof,
}

pub struct FrameReader<R> {
    reader: R,
    limit: usize,
}

impl<R: BufRead> FrameReader<R> {
    pub fn new(reader: R, limit: usize) -> Self {
        Self { reader, limit }
    }

    pub fn read_frame(&mut self) -> Result<Option<ProtocolEnvelope>, FrameError> {
        let mut frame = Vec::new();
        loop {
            let available = self.reader.fill_buf()?;
            if available.is_empty() {
                return if frame.is_empty() {
                    Ok(None)
                } else {
                    Err(FrameError::UnexpectedEof)
                };
            }

            if let Some(newline) = available.iter().position(|byte| *byte == b'\n') {
                let observed = frame.len() + newline;
                if observed > self.limit {
                    self.reader.consume(newline + 1);
                    return Err(FrameError::FrameTooLarge {
                        limit: self.limit,
                        observed,
                    });
                }
                frame.extend_from_slice(&available[..newline]);
                self.reader.consume(newline + 1);
                if frame.last() == Some(&b'\r') {
                    frame.pop();
                }
                return decode(&frame).map(Some);
            }

            let remaining = self.limit.saturating_sub(frame.len());
            let copied = available.len().min(remaining.saturating_add(1));
            frame.extend_from_slice(&available[..copied]);
            self.reader.consume(copied);
            if frame.len() > self.limit {
                return Err(FrameError::FrameTooLarge {
                    limit: self.limit,
                    observed: frame.len(),
                });
            }
        }
    }
}

pub fn write_frame<W: Write>(
    writer: &mut W,
    envelope: &ProtocolEnvelope,
    limit: usize,
) -> Result<(), FrameError> {
    let encoded = serde_json::to_vec(envelope).map_err(FrameError::InvalidJson)?;
    if encoded.len() > limit {
        return Err(FrameError::FrameTooLarge {
            limit,
            observed: encoded.len(),
        });
    }
    writer.write_all(&encoded)?;
    writer.write_all(b"\n")?;
    writer.flush()?;
    Ok(())
}

fn decode(bytes: &[u8]) -> Result<ProtocolEnvelope, FrameError> {
    let value = std::str::from_utf8(bytes).map_err(|_| FrameError::InvalidUtf8)?;
    serde_json::from_str(value).map_err(FrameError::InvalidJson)
}
