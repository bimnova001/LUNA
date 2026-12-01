use crate::monitor::MonitorKey;
use crate::types::{Settings, Wallpaper};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub const CONFIG_FILE: &str = "config.toml";
pub const BACKUP_FILE: &str = "config.toml.bak";
pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assignment {
    pub monitor: MonitorKey,
    pub wallpaper: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SpanSettings {
    pub wallpaper: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConfig {
    pub schema: u32,
    pub settings: Settings,
    pub library: Vec<Wallpaper>,
    pub assignments: Vec<Assignment>,
    pub spanning: SpanSettings,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema: SCHEMA_VERSION,
            settings: Settings::default(),
            library: Vec::new(),
            assignments: Vec::new(),
            spanning: SpanSettings::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadProblem {
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadOutcome {
    Loaded(AppConfig),
    Recovered(AppConfig, LoadProblem),
    Defaulted(AppConfig, LoadProblem),
}

impl LoadOutcome {
    pub fn config(&self) -> &AppConfig {
        match self {
            LoadOutcome::Loaded(c) | LoadOutcome::Recovered(c, _) | LoadOutcome::Defaulted(c, _) => c,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConfigStore {
    dir: PathBuf,
}

impl ConfigStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn config_path(&self) -> PathBuf {
        self.dir.join(CONFIG_FILE)
    }

    pub fn backup_path(&self) -> PathBuf {
        self.dir.join(BACKUP_FILE)
    }

    /// Never fails: a broken config degrades to backup, then to defaults.
    pub fn load(&self) -> LoadOutcome {
        unimplemented!()
    }

    pub fn save(&self, cfg: &AppConfig) -> std::io::Result<()> {
        let _ = cfg;
        unimplemented!()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::FpsCap;
    use tempfile::TempDir;

    fn cfg_with(fps: FpsCap) -> AppConfig {
        AppConfig {
            settings: Settings {
                fps_cap: fps,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn save_then_load_roundtrips() {
        let dir = TempDir::new().unwrap();
        let store = ConfigStore::new(dir.path());

        store.save(&cfg_with(FpsCap::Fps60)).unwrap();
        let outcome = store.load();

        assert!(matches!(outcome, LoadOutcome::Loaded(_)));
        assert_eq!(outcome.config().settings.fps_cap, FpsCap::Fps60);
    }

    #[test]
    fn corrupt_config_recovers_from_backup() {
        let dir = TempDir::new().unwrap();
        let store = ConfigStore::new(dir.path());

        store.save(&cfg_with(FpsCap::Fps60)).unwrap();
        store.save(&cfg_with(FpsCap::Fps30)).unwrap(); // เดิมกลายเป็น .bak
        std::fs::write(store.config_path(), b"this is not toml = = =").unwrap();

        let outcome = store.load();

        match &outcome {
            LoadOutcome::Recovered(cfg, _) => assert_eq!(cfg.settings.fps_cap, FpsCap::Fps60),
            other => panic!("expected Recovered, got {other:?}"),
        }
    }

    #[test]
    fn both_files_corrupt_defaults_without_panic() {
        let dir = TempDir::new().unwrap();
        let store = ConfigStore::new(dir.path());
        std::fs::write(store.config_path(), b"garbage").unwrap();
        std::fs::write(store.backup_path(), b"more garbage").unwrap();

        let outcome = store.load();

        match &outcome {
            LoadOutcome::Defaulted(cfg, problem) => {
                assert_eq!(cfg.schema, SCHEMA_VERSION);
                assert!(!problem.detail.is_empty());
            }
            other => panic!("expected Defaulted, got {other:?}"),
        }
    }

    #[test]
    fn save_never_leaves_a_partial_file() {
        let dir = TempDir::new().unwrap();
        let store = ConfigStore::new(dir.path());

        for i in 0..10 {
            let fps = if i % 2 == 0 {
                FpsCap::Fps60
            } else {
                FpsCap::Fps30
            };
            store.save(&cfg_with(fps)).unwrap();

            let raw = std::fs::read_to_string(store.config_path()).unwrap();
            let parsed: AppConfig = toml::from_str(&raw).expect("file must always parse");
            assert_eq!(parsed.settings.fps_cap, fps);
        }
    }

    #[test]
    fn save_creates_missing_directory() {
        let dir = TempDir::new().unwrap();
        let nested = dir.path().join("nested").join("appdata");
        let store = ConfigStore::new(&nested);

        store.save(&cfg_with(FpsCap::Fps30)).unwrap();

        assert!(store.config_path().exists());
    }
}
