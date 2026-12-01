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
