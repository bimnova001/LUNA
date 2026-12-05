use crate::fit::Fit;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FpsCap {
    #[default]
    Fps30,
    Fps60,
    Source,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Language {
    #[default]
    #[serde(rename = "th")]
    Th,
    #[serde(rename = "en")]
    En,
}

fn default_true() -> bool { true }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub start_with_windows: bool,
    pub language: Language,
    pub fps_cap: FpsCap,
    pub pause_on_battery: bool,
    pub pause_on_fullscreen: bool,
    pub pause_on_lock: bool,
    /// Pause when a covering app is minimized.
    #[serde(default = "default_true")]
    pub pause_on_minimized: bool,
    /// Pause when the display/monitor is off or the session isn't presentable.
    #[serde(default = "default_true")]
    pub pause_on_screen_off: bool,
    pub keep_agent_alive: bool,
    pub spanning: bool,
    pub fit: Fit,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            start_with_windows: false,
            language: Language::Th,
            fps_cap: FpsCap::Fps30,
            pause_on_battery: true,
            pause_on_fullscreen: true,
            pause_on_lock: true,
            pause_on_minimized: true,
            pause_on_screen_off: true,
            keep_agent_alive: true,
            spanning: false,
            fit: Fit::Cover,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wallpaper {
    pub id: Uuid,
    pub path: PathBuf,
    pub title: String,
    pub duration_ms: Option<u64>,
    pub thumb: PathBuf,
    pub import_hash: String,
    pub crash_count: u32,
    pub blacklisted: bool,
    pub missing: bool,
}

#[cfg(test)]
mod tests {
    use super::{Fit, FpsCap, Settings, Wallpaper};
    use std::path::PathBuf;

    #[test]
    fn settings_default_to_30fps_and_no_spanning() {
        let s: Settings = toml::from_str("").expect("empty toml uses defaults");
        assert_eq!(s.fps_cap, FpsCap::Fps30);
        assert!(!s.spanning);
        assert_eq!(s.fit, Fit::Cover);
        assert!(!s.start_with_windows);
    }

    #[test]
    fn settings_roundtrip_toml() {
        let s = Settings {
            fps_cap: FpsCap::Fps60,
            spanning: true,
            start_with_windows: true,
            ..Default::default()
        };
        let text = toml::to_string(&s).expect("serialize");
        let back: Settings = toml::from_str(&text).expect("deserialize");
        assert_eq!(back.fps_cap, FpsCap::Fps60);
        assert!(back.spanning);
        assert!(back.start_with_windows);
    }

    #[test]
    fn wallpaper_roundtrips_json() {
        let w = Wallpaper {
            id: uuid::Uuid::new_v4(),
            path: PathBuf::from(r"C:\วิดีโอ\ผนัง ทะเล.mp4"),
            title: "ทะเล".into(),
            duration_ms: Some(6000),
            thumb: PathBuf::from(r"C:\thumbs\a.jpg"),
            import_hash: "abc".into(),
            crash_count: 0,
            blacklisted: false,
            missing: false,
        };
        let text = serde_json::to_string(&w).expect("serialize");
        let back: Wallpaper = serde_json::from_str(&text).expect("deserialize");
        assert_eq!(back, w);
    }
}
