//! Agent runtime state: config, known monitors, renderer statuses, metrics.

use bim_core::config_store::{AppConfig, ConfigStore, LoadOutcome};
use bim_core::monitor::MonitorKey;
use bim_core::types::{FpsCap, GpuAdapter, GpuSelection, VideoSettings};
use bim_core::Fit;
use bim_ipc::{AgentStateDto, MetricsSnapshot, MonitorDto, RendererStatusDto};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::backoff::RestartPolicy;
use crate::desired::Rect;

/// What a live renderer was started with, so a change can restart it.
#[derive(Debug, Clone, PartialEq)]
pub struct AppliedSpec {
    pub path: PathBuf,
    pub rect: Rect,
    pub fps: FpsCap,
    pub fit: Fit,
    // Pause flags are passed to renderer.exe as CLI flags at spawn; a change
    // must restart the renderer so the new mask takes effect.
    pub pause_on_battery: bool,
    pub pause_on_fullscreen: bool,
    pub pause_on_lock: bool,
    pub pause_on_minimized: bool,
    pub pause_on_screen_off: bool,
    /// Per-wallpaper renderer adjustments.
    pub video: VideoSettings,
    /// GPU the renderer was started on; a change restarts it.
    pub gpu: Option<GpuSelection>,
    /// Downscale-cache preference the renderer was started with.
    pub downscale_cache: bool,
}

pub struct AgentState {
    pub config: AppConfig,
    pub monitors: Vec<MonitorDto>,
    /// Adapters available on this machine, refreshed by the main loop.
    pub gpus: Vec<GpuAdapter>,
    pub renderers: Vec<RendererStatusDto>,
    pub metrics: HashMap<String, MetricsSnapshot>,
    /// The spec each running renderer was launched with, keyed by label.
    pub applied: HashMap<String, AppliedSpec>,
    pub paused: bool,
    pub started_at: Instant,
    /// Restart budget per renderer label (`RendererStatusDto::monitor`).
    pub policies: HashMap<String, RestartPolicy>,
    /// When a crashed renderer may be restarted.
    pub retry_at: HashMap<String, Instant>,
    /// Where ffmpeg thumbnails are written.
    pub thumbs_dir: PathBuf,
    /// Where screen-sized wallpaper copies are written.
    pub cache_dir: PathBuf,
}

impl Default for AgentState {
    fn default() -> Self {
        Self::with_config(AppConfig::default())
    }
}

impl AgentState {
    pub fn with_config(config: AppConfig) -> Self {
        Self {
            config,
            monitors: Vec::new(),
            gpus: Vec::new(),
            renderers: Vec::new(),
            metrics: HashMap::new(),
            applied: HashMap::new(),
            paused: false,
            started_at: Instant::now(),
            policies: HashMap::new(),
            retry_at: HashMap::new(),
            thumbs_dir: default_thumbs_dir(),
            cache_dir: default_cache_dir(),
        }
    }

    /// Never fails: a corrupt config is replaced by defaults and reported.
    pub fn load(dir: &Path) -> (Self, Option<String>) {
        let store = ConfigStore::new(dir);
        match store.load() {
            LoadOutcome::Loaded(config) => (Self::with_config(config), None),
            LoadOutcome::Recovered(config, problem) => {
                let warning = format!("config recovered from backup: {}", problem.detail);
                (Self::with_config(config), Some(warning))
            }
            LoadOutcome::Defaulted(config, problem) => {
                let warning = format!("config reset to defaults: {}", problem.detail);
                (Self::with_config(config), Some(warning))
            }
        }
    }

    pub fn to_dto(&self) -> AgentStateDto {
        AgentStateDto {
            settings: self.config.settings.clone(),
            library: self.config.library.clone(),
            assignments: self.config.assignments.clone(),
            spanning: self.config.spanning.clone(),
            renderers: self.renderers.clone(),
            monitors: self.monitors.clone(),
            gpus: self.gpus.clone(),
            paused: self.paused,
        }
    }
}

/// Stable label for a monitor, used to key renderer statuses and metrics.
pub fn monitor_label(key: &MonitorKey) -> String {
    key.device_name.clone()
}

fn default_thumbs_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("BIMWallpaper").join("thumbs")
}

fn default_cache_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("BIM_CACHE_DIR") {
        return PathBuf::from(dir);
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("BIMWallpaper").join("cache")
}
