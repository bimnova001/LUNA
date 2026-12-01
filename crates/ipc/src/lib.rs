//! Named pipe transport and message framing between agent and renderer/gui.

pub mod frame;
pub mod messages;
pub mod pipe;

pub use frame::{MAX_FRAME, read_frame, write_frame};
pub use messages::{Event, MetricsSnapshot, Request, decode, encode};
pub use pipe::{PipeClient, PipeConn, PipeServer};
