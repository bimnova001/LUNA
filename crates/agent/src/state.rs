//! Agent runtime state: config, known monitors, renderer statuses, metrics.

use bim_core::config_store::{AppConfig, ConfigStore, LoadOutcome};
use bim_core::monitor::MonitorKey;
use bim_ipc::{AgentStateDto, MetricsSnapshot, MonitorDto, RendererStatusDto};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::backoff::RestartPolicy;

pub struct AgentState {
    pub config: AppConfig,
    pub monitors: Vec<MonitorDto>,
    pub renderers: Vec<RendererStatusDto>,
    pub metrics: HashMap<String, MetricsSnapshot>,
    pub paused: bool,
    pub started_at: Instant,
    /// Restart budget per renderer label (`RendererStatusDto::monitor`).
    pub policies: HashMap<String, RestartPolicy>,
    /// When a crashed renderer may be restarted.
    pub retry_at: HashMap<String, Instant>,
    /// Where ffmpeg thumbnails are written.
    pub thumbs_dir: PathBuf,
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
            renderers: Vec::new(),
            metrics: HashMap::new(),
            paused: false,
            started_at: Instant::now(),
            policies: HashMap::new(),
            retry_at: HashMap::new(),
            thumbs_dir: default_thumbs_dir(),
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
