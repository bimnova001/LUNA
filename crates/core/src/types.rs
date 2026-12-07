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

/// Per-wallpaper video adjustments persisted independently for every video.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoSettings {
    /// Silence this video. Wallpapers are muted by default.
    pub muted: bool,
    /// Brightness adjustment, -100..=100. Neutral = 0.
    pub brightness: i32,
    /// Contrast adjustment, -100..=100. Neutral = 0.
    pub contrast: i32,
    /// Color saturation adjustment, -100..=100. Neutral = 0.
    pub saturation: i32,
    /// Hue rotation, -100..=100. Neutral = 0.
    pub hue: i32,
    /// Gamma adjustment, -100..=100. Neutral = 0.
    pub gamma: i32,
    /// Playback speed multiplier, clamped to 0.25..=4.0. Normal = 1.0.
    pub speed: f64,
}

impl VideoSettings {
    pub const MIN_COLOR: i32 = -100;
    pub const MAX_COLOR: i32 = 100;
    pub const MIN_SPEED: f64 = 0.25;
    pub const MAX_SPEED: f64 = 4.0;

    pub fn sanitized(self) -> Self {
        let clamp_color = |value: i32| value.clamp(Self::MIN_COLOR, Self::MAX_COLOR);
        let speed = if self.speed.is_finite() {
            self.speed.clamp(Self::MIN_SPEED, Self::MAX_SPEED)
        } else {
            1.0
        };
        Self {
            muted: self.muted,
            brightness: clamp_color(self.brightness),
            contrast: clamp_color(self.contrast),
            saturation: clamp_color(self.saturation),
            hue: clamp_color(self.hue),
            gamma: clamp_color(self.gamma),
            speed,
        }
    }
}

impl Default for VideoSettings {
    fn default() -> Self {
        Self {
            muted: true,
            brightness: 0,
            contrast: 0,
            saturation: 0,
            hue: 0,
            gamma: 0,
            speed: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    #[serde(default)]
    pub video: VideoSettings,
}

#[cfg(test)]
mod tests {
    use super::{Fit, FpsCap, Settings, VideoSettings, Wallpaper};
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
    fn wallpaper_without_video_uses_neutral_defaults_and_keeps_other_fields() {
        let w = Wallpaper {
            id: uuid::Uuid::new_v4(),
            path: PathBuf::from("a.mp4"),
            title: "a".into(),
            duration_ms: Some(1000),
            thumb: PathBuf::from("a.jpg"),
            import_hash: "hash".into(),
            crash_count: 2,
            blacklisted: true,
            missing: false,
            video: Default::default(),
        };
        let mut json = serde_json::to_value(w).expect("serialize");
        json.as_object_mut().expect("object").remove("video");
        let back: Wallpaper = serde_json::from_value(json).expect("legacy wallpaper");
        assert_eq!(back.video, VideoSettings::default());
        assert_eq!(back.title, "a");
        assert_eq!(back.crash_count, 2);
        assert!(back.blacklisted);
    }

    #[test]
    fn video_settings_default_are_neutral_muted_sound() {
        let video = VideoSettings::default();
        assert!(video.muted);
        assert_eq!(video.brightness, 0);
        assert_eq!(video.contrast, 0);
        assert_eq!(video.saturation, 0);
        assert_eq!(video.hue, 0);
        assert_eq!(video.gamma, 0);
        assert!((video.speed - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn video_settings_sanitize_clamps_invalid_and_out_of_range() {
        let video = VideoSettings {
            muted: false,
            brightness: 999,
            contrast: -999,
            saturation: 42,
            hue: -42,
            gamma: 100,
            speed: f64::NAN,
        }
        .sanitized();
        assert!(!video.muted);
        assert_eq!(video.brightness, 100);
        assert_eq!(video.contrast, -100);
        assert_eq!(video.saturation, 42);
        assert_eq!(video.hue, -42);
        assert_eq!(video.gamma, 100);
        assert!((video.speed - 1.0).abs() < f64::EPSILON);

        let slow = VideoSettings { speed: 0.01, ..Default::default() }.sanitized();
        let fast = VideoSettings { speed: 99.0, ..Default::default() }.sanitized();
        let infinite = VideoSettings { speed: f64::INFINITY, ..Default::default() }.sanitized();
        assert!((slow.speed - 0.25).abs() < f64::EPSILON);
        assert!((fast.speed - 4.0).abs() < f64::EPSILON);
        assert!((infinite.speed - 1.0).abs() < f64::EPSILON);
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
            video: Default::default(),
        };
        let text = serde_json::to_string(&w).expect("serialize");
        let back: Wallpaper = serde_json::from_str(&text).expect("deserialize");
        assert_eq!(back, w);
    }
}
