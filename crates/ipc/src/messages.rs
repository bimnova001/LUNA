//! Message payloads exchanged over the pipe.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Request {
    Hello { pid: u32 },
    GetState,
    GetMetrics,
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Event {
    Ready,
    Metrics(MetricsSnapshot),
    Error { detail: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetricsSnapshot {
    pub rss_bytes: u64,
    pub vram_bytes: u64,
    pub fps: f32,
    pub uptime_secs: u64,
}

pub fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    serde_json::to_vec(value).unwrap_or_default()
}

pub fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, serde_json::Error> {
    serde_json::from_slice(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_roundtrips_json() {
        let req = Request::Hello { pid: 1234 };
        assert_eq!(decode::<Request>(&encode(&req)).unwrap(), req);
    }

    #[test]
    fn metrics_roundtrips_json() {
        let ev = Event::Metrics(MetricsSnapshot {
            rss_bytes: 64 * 1024 * 1024,
            vram_bytes: 128 * 1024 * 1024,
            fps: 29.97,
            uptime_secs: 3600,
        });
        assert_eq!(decode::<Event>(&encode(&ev)).unwrap(), ev);
    }
}
