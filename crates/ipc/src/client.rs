//! Blocking request/response client for the agent pipe.

use crate::frame::{read_frame, write_frame};
use crate::messages::{Event, Request, decode, encode};
use crate::pipe::PipeClient;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientError {
    Connect(String),
    Io(String),
    Decode(String),
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Connect(detail) => write!(f, "connect failed: {detail}"),
            Self::Io(detail) => write!(f, "pipe io failed: {detail}"),
            Self::Decode(detail) => write!(f, "decode failed: {detail}"),
        }
    }
}

impl std::error::Error for ClientError {}

/// Send one request and read one event. Never panics on a dead agent.
pub fn request(pipe: &str, request: &Request, timeout: Duration) -> Result<Event, ClientError> {
    let mut connection =
        PipeClient::connect(pipe, timeout).map_err(|e| ClientError::Connect(e.to_string()))?;
    let payload = encode(request).map_err(|e| ClientError::Io(e.to_string()))?;
    write_frame(&mut connection, &payload).map_err(|e| ClientError::Io(e.to_string()))?;
    let bytes = read_frame(&mut connection).map_err(|e| ClientError::Io(e.to_string()))?;
    decode(&bytes).map_err(|e| ClientError::Decode(e.to_string()))
}
