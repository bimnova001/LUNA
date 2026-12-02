//! Named pipe transport and message framing between agent and renderer/gui.

pub mod client;
pub mod frame;
pub mod messages;
pub mod pipe;

pub use client::ClientError;
pub use frame::{MAX_FRAME, read_frame, write_frame};
pub use messages::{
    AgentStateDto, ClientKind, Event, MetricsSnapshot, MonitorDto, PROTOCOL_VERSION,
    RendererMetrics, RendererStateDto, RendererStatusDto, Request, decode, encode,
};
pub use pipe::{PipeClient, PipeConn, PipeServer};
