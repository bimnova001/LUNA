//! Message payloads exchanged over the pipe (protocol v3).

use bim_core::config_store::{Assignment, SpanSettings};
use bim_core::monitor::MonitorKey;
use bim_core::types::{GpuAdapter, Settings, Wallpaper};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uuid::Uuid;

pub const PROTOCOL_VERSION: u16 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClientKind {
    Gui,
    Cli,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Request {
    Hello {
        pid: u32,
        kind: ClientKind,
        protocol: u16,
    },
    /// Keep this connection open and push events to it. (protocol 3)
    Subscribe {
        kind: ClientKind,
    },
    /// Clear blacklisted/missing/`GaveUp` for `id` and re-plan. (protocol 3)
    Recover {
        id: Uuid,
    },
    GetState,
    GetMetrics,
    ImportVideos {
        paths: Vec<PathBuf>,
    },
    RemoveWallpaper {
        id: Uuid,
    },
    /// Replace per-video adjustments for one wallpaper.
    SetWallpaperVideo {
        id: Uuid,
        video: bim_core::types::VideoSettings,
    },
    Assign {
        monitor: MonitorKey,
        wallpaper: Option<Uuid>,
    },
    SetSpanning {
        wallpaper: Option<Uuid>,
    },
    /// Partial settings patch; `main_loop`/`apply` merges it onto current
    /// settings (omitted fields keep their current value; `serde(default)`
    /// still applies when parsing the inner `Settings`).
    SetSettings {
        settings: serde_json::Value,
    },
    Pause,
    Resume,
    GetLogs {
        tail_lines: u32,
    },
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Event {
    Ready {
        version: String,
    },
    StateChanged(AgentStateDto),
    MonitorChanged(Vec<MonitorDto>),
    RendererCrashed {
        monitor: String,
        attempt: u32,
        blacklisted: bool,
    },
    Metrics(Vec<RendererMetrics>),
    Logs {
        lines: Vec<String>,
    },
    Error {
        detail: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AgentStateDto {
    pub settings: Settings,
    pub library: Vec<Wallpaper>,
    pub assignments: Vec<Assignment>,
    pub spanning: SpanSettings,
    pub renderers: Vec<RendererStatusDto>,
    pub monitors: Vec<MonitorDto>,
    /// GPUs the user can pick for rendering (DXGI adapters).
    #[serde(default)]
    pub gpus: Vec<GpuAdapter>,
    /// True while the agent has paused every renderer (tray or IPC).
    pub paused: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MonitorDto {
    pub key: MonitorKey,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub dpi: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RendererStateDto {
    Starting,
    Running,
    Stopped,
    GaveUp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RendererStatusDto {
    pub monitor: String,
    pub state: RendererStateDto,
    pub pid: Option<u32>,
    pub attempt: u32,
    pub blacklisted: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RendererMetrics {
    pub monitor: String,
    pub snapshot: MetricsSnapshot,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetricsSnapshot {
    pub rss_bytes: u64,
    pub vram_bytes: u64,
    pub fps: f32,
    pub uptime_secs: u64,
}

/// Serialization failure is a real error, never a silent empty frame.
pub fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>, serde_json::Error> {
    serde_json::to_vec(value)
}

pub fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, serde_json::Error> {
    serde_json::from_slice(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_roundtrips_json() {
        let req = Request::Hello {
            pid: 1234,
            kind: ClientKind::Gui,
            protocol: PROTOCOL_VERSION,
        };
        assert_eq!(decode::<Request>(&encode(&req).unwrap()).unwrap(), req);
    }

    #[test]
    fn metrics_roundtrips_json() {
        let ev = Event::Metrics(vec![RendererMetrics {
            monitor: r"\\.\DISPLAY1".to_string(),
            snapshot: MetricsSnapshot {
                rss_bytes: 64 * 1024 * 1024,
                vram_bytes: 128 * 1024 * 1024,
                fps: 29.97,
                uptime_secs: 3600,
            },
        }]);
        assert_eq!(decode::<Event>(&encode(&ev).unwrap()).unwrap(), ev);
    }

    #[test]
    fn protocol_version_is_3() {
        assert_eq!(PROTOCOL_VERSION, 3);
    }

    #[test]
    fn event_state_changed_roundtrips_json() {
        let ev = Event::StateChanged(AgentStateDto::default());
        assert_eq!(decode::<Event>(&encode(&ev).unwrap()).unwrap(), ev);
        // protocol 3 name, not the old `State`
        let json = String::from_utf8(encode(&ev).unwrap()).unwrap();
        assert!(json.starts_with("{\"StateChanged\""), "got {json}");
        assert!(!json.contains("{\"State\""));
    }

    #[test]
    fn request_subscribe_and_recover_roundtrip_json() {
        let sub = Request::Subscribe { kind: ClientKind::Gui };
        assert_eq!(decode::<Request>(&encode(&sub).unwrap()).unwrap(), sub);
        let rec = Request::Recover { id: Uuid::nil() };
        assert_eq!(decode::<Request>(&encode(&rec).unwrap()).unwrap(), rec);
    }

    #[test]
    fn default_agent_state_has_no_monitors_or_renderers() {
        let state = AgentStateDto::default();
        assert!(state.monitors.is_empty() && state.renderers.is_empty());
        assert!(state.library.is_empty());
        assert!(state.gpus.is_empty());
    }

    #[test]
    fn agent_state_gpus_roundtrip_and_old_payload_defaults() {
        let state = AgentStateDto {
            gpus: vec![GpuAdapter {
                luid: 42,
                name: "NVIDIA GeForce RTX 4070".into(),
                vendor_id: 0x10DE,
                dedicated_vram_bytes: 12 * 1024 * 1024 * 1024,
                software: false,
            }],
            ..Default::default()
        };
        let back: AgentStateDto = decode(&encode(&state).unwrap()).unwrap();
        assert_eq!(back.gpus, state.gpus);

        // Protocol 3 client from before the GPU list must still decode.
        let mut json = serde_json::to_value(&state).unwrap();
        json.as_object_mut().unwrap().remove("gpus");
        let legacy: AgentStateDto = serde_json::from_value(json).unwrap();
        assert!(legacy.gpus.is_empty());
    }
}




