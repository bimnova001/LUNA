//! Command line for `renderer.exe`.

use bim_core::fit::Fit;
use bim_core::types::GpuSelection;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub struct Args {
    pub file: PathBuf,
    pub fps_cap: u8,
    pub fit: Fit,
    /// GPU to render on; `None` = Windows' default adapter.
    pub gpu: Option<GpuSelection>,
    pub duration_secs: Option<u64>,
    pub pipe: Option<String>,
    pub muted: bool,
    /// Per-video brightness adjustment, clamped to -100..=100.
    pub brightness: i32,
    /// Per-video contrast adjustment, clamped to -100..=100.
    pub contrast: i32,
    /// Per-video saturation adjustment, clamped to -100..=100.
    pub saturation: i32,
    /// Per-video hue adjustment, clamped to -100..=100.
    pub hue: i32,
    /// Per-video gamma adjustment, clamped to -100..=100.
    pub gamma: i32,
    /// Per-video playback speed, clamped to 0.25..=4.0.
    pub speed: f64,
    /// Window rect in physical pixels; None = the whole virtual desktop.
    pub rect: Option<(i32, i32, i32, i32)>,
    /// Named event the agent sets to pause this renderer.
    pub pause_event: Option<String>,
    /// Pause when a fullscreen game is detected (agent normally drives this).
    pub respect_pause_policy: bool,
    /// Pause while on battery (agent passes the saved setting).
    pub pause_on_battery: bool,
    /// Pause while a fullscreen game/presentation runs.
    pub pause_on_fullscreen: bool,
    /// Pause while the session is locked.
    pub pause_on_lock: bool,
    /// Pause when a covering app is minimized.
    pub pause_on_minimized: bool,
    /// Pause when the display is off / not presentable.
    pub pause_on_screen_off: bool,
    #[cfg(feature = "simulate-device-loss")]
    pub simulate_device_loss: bool,
}

pub const USAGE: &str = "renderer --file <video> [--fps 30|60] [--fit cover|contain|stretch|original] \
[--duration <secs>] [--pipe <name>] [--rect x,y,w,h] [--pause-event <name>] [--muted|--no-muted|--unmute] [--no-pause-policy] \
[--gpu-luid <u64>] [--gpu-name <adapter name>] \
[--brightness -100..100] [--contrast -100..100] [--saturation -100..100] [--hue -100..100] [--gamma -100..100] [--speed 0.25..4] \
[--pause-on-battery|--no-pause-on-battery] [--pause-on-fullscreen|--no-pause-on-fullscreen] \
[--pause-on-lock|--no-pause-on-lock]";

pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Args, String> {
    let mut file: Option<PathBuf> = None;
    let mut fps_cap = 30u8;
    let mut fit = Fit::Cover;
    let mut duration_secs = None;
    let mut pipe = None;
    let mut muted = true;
    let mut brightness = 0i32;
    let mut contrast = 0i32;
    let mut saturation = 0i32;
    let mut hue = 0i32;
    let mut gamma = 0i32;
    let mut speed = 1.0f64;
    let mut gpu_luid = None;
    let mut gpu_name = None;
    let mut rect = None;
    let mut pause_event = None;
    let mut respect_pause_policy = true;
    let mut pause_on_battery = true;
    let mut pause_on_fullscreen = true;
    let mut pause_on_lock = true;
    let mut pause_on_minimized = true;
    let mut pause_on_screen_off = true;
    #[cfg(feature = "simulate-device-loss")]
    let mut simulate_device_loss = false;

    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        let mut value = |name: &str| -> Result<String, String> {
            iter.next().ok_or_else(|| format!("{name} needs a value"))
        };
        match arg.as_str() {
            "--file" => file = Some(PathBuf::from(value("--file")?)),
            "--fps" => {
                fps_cap = value("--fps")?
                    .parse()
                    .map_err(|_| "--fps must be 0, 30 or 60".to_string())?
            }
            "--fit" => {
                fit = match value("--fit")?.as_str() {
                    "cover" => Fit::Cover,
                    "contain" => Fit::Contain,
                    "stretch" => Fit::Stretch,
                    "original" => Fit::Original,
                    other => return Err(format!("unknown --fit {other}")),
                }
            }
            "--duration" => {
                duration_secs = Some(
                    value("--duration")?
                        .parse()
                        .map_err(|_| "--duration must be seconds".to_string())?,
                )
            }
            "--pipe" => pipe = Some(value("--pipe")?),
            "--rect" => rect = Some(parse_rect(&value("--rect")?)?),
            "--pause-event" => pause_event = Some(value("--pause-event")?),
            "--muted" => muted = true,
            "--no-muted" => muted = false,
            "--unmute" => muted = false,
            "--brightness" => brightness = value("--brightness")?.parse().map_err(|_| "--brightness must be an integer".to_string())?,
            "--contrast" => contrast = value("--contrast")?.parse().map_err(|_| "--contrast must be an integer".to_string())?,
            "--saturation" => saturation = value("--saturation")?.parse().map_err(|_| "--saturation must be an integer".to_string())?,
            "--hue" => hue = value("--hue")?.parse().map_err(|_| "--hue must be an integer".to_string())?,
            "--gamma" => gamma = value("--gamma")?.parse().map_err(|_| "--gamma must be an integer".to_string())?,
            "--speed" => speed = value("--speed")?.parse().map_err(|_| "--speed must be a number".to_string())?,
            "--gpu-luid" => {
                gpu_luid = Some(
                    value("--gpu-luid")?
                        .parse()
                        .map_err(|_| "--gpu-luid must be a 64-bit integer".to_string())?,
                )
            }
            "--gpu-name" => gpu_name = Some(value("--gpu-name")?),
            "--no-pause-policy" => respect_pause_policy = false,
            "--pause-on-battery" => pause_on_battery = true,
            "--no-pause-on-battery" => pause_on_battery = false,
            "--pause-on-fullscreen" => pause_on_fullscreen = true,
            "--no-pause-on-fullscreen" => pause_on_fullscreen = false,
            "--pause-on-lock" => pause_on_lock = true,
            "--no-pause-on-lock" => pause_on_lock = false,
            "--pause-on-minimized" => pause_on_minimized = true,
            "--no-pause-on-minimized" => pause_on_minimized = false,
            "--pause-on-screen-off" => pause_on_screen_off = true,
            "--no-pause-on-screen-off" => pause_on_screen_off = false,
            #[cfg(feature = "simulate-device-loss")]
            "--simulate-device-loss" => simulate_device_loss = true,
            "--help" | "-h" => return Err(USAGE.to_string()),
            other => return Err(format!("unknown argument {other}")),
        }
    }

    let file = file.ok_or_else(|| format!("--file is required. {USAGE}"))?;
    let gpu = match (gpu_luid, gpu_name) {
        (None, None) => None,
        (luid, name) => Some(GpuSelection {
            luid: luid.unwrap_or(0),
            name: name.unwrap_or_default(),
        }),
    }
    .filter(|gpu| !gpu.is_empty());
    Ok(Args {
        file,
        fps_cap,
        fit,
        gpu,
        duration_secs,
        pipe,
        muted,
        brightness,
        contrast,
        saturation,
        hue,
        gamma,
        speed,
        rect,
        pause_event,
        respect_pause_policy,
        pause_on_battery,
        pause_on_fullscreen,
        pause_on_lock,
        pause_on_minimized,
        pause_on_screen_off,
        #[cfg(feature = "simulate-device-loss")]
        simulate_device_loss,
    })
}

/// `x,y,w,h` in physical pixels; width and height must be positive.
fn parse_rect(raw: &str) -> Result<(i32, i32, i32, i32), String> {
    let parts: Vec<&str> = raw.split(',').collect();
    if parts.len() != 4 {
        return Err(format!("--rect must be x,y,w,h; got {raw}"));
    }
    let mut values = [0i32; 4];
    for (slot, part) in values.iter_mut().zip(&parts) {
        *slot = part
            .trim()
            .parse()
            .map_err(|_| format!("--rect must be four integers; got {raw}"))?;
    }
    let [x, y, w, h] = values;
    if w <= 0 || h <= 0 {
        return Err(format!("--rect width and height must be positive; got {raw}"));
    }
    Ok((x, y, w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_required_file_with_defaults() {
        let parsed = parse(args(&["--file", r"C:\v\a.mp4"])).expect("parse");
        assert_eq!(parsed.file, PathBuf::from(r"C:\v\a.mp4"));
        assert_eq!(parsed.fps_cap, 30);
        assert_eq!(parsed.fit, Fit::Cover);
        assert!(parsed.muted);
        assert!(parsed.duration_secs.is_none());
    }

    #[test]
    fn rejects_missing_file() {
        assert!(parse(args(&["--fps", "60"])).is_err());
    }

    #[test]
    fn rejects_unknown_argument() {
        assert!(parse(args(&["--file", "a.mp4", "--wat"])).is_err());
    }

    #[test]
    fn rejects_flag_without_value() {
        assert!(parse(args(&["--file"])).is_err());
    }

    #[test]
    fn parses_full_command_line() {
        let parsed = parse(args(&[
            "--file", "a.mp4", "--fps", "60", "--fit", "contain", "--duration", "90", "--pipe",
            "bim-test", "--unmute",
        ]))
        .expect("parse");
        assert_eq!(parsed.fps_cap, 60);
        assert_eq!(parsed.fit, Fit::Contain);
        assert_eq!(parsed.duration_secs, Some(90));
        assert_eq!(parsed.pipe.as_deref(), Some("bim-test"));
        assert!(!parsed.muted);
    }

    #[test]
    fn parses_per_video_settings_and_muted_aliases() {
        let parsed = parse(args(&[
            "--file", "a.mp4",
            "--muted",
            "--brightness", "150",
            "--contrast", "-150",
            "--saturation", "35",
            "--hue", "-45",
            "--gamma", "50",
            "--speed", "1.5",
        ]))
        .expect("parse");
        assert!(parsed.muted);
        assert_eq!(parsed.brightness, 150);
        assert_eq!(parsed.contrast, -150);
        assert_eq!(parsed.saturation, 35);
        assert_eq!(parsed.hue, -45);
        assert_eq!(parsed.gamma, 50);
        assert!((parsed.speed - 1.5).abs() < f64::EPSILON);

        let unmuted = parse(args(&["--file", "a.mp4", "--no-muted"])).expect("parse");
        assert!(!unmuted.muted);
        let unmuted = parse(args(&["--file", "a.mp4", "--unmute"])).expect("parse");
        assert!(!unmuted.muted);
    }

    #[test]
    fn parses_pause_event_and_rect() {
        let parsed = parse(args(&[
            "--file",
            "a.mp4",
            "--rect",
            "-1080,0,1080,1920",
            "--pause-event",
            r"Local\bim-pause-x",
        ]))
        .expect("parse");
        assert_eq!(parsed.rect, Some((-1080, 0, 1080, 1920)));
        assert_eq!(parsed.pause_event.as_deref(), Some(r"Local\bim-pause-x"));
    }

    #[test]
    fn pause_settings_default_to_on_and_can_be_disabled() {
        let parsed = parse(args(&["--file", "a.mp4"])).expect("parse");
        assert!(parsed.pause_on_battery);
        assert!(parsed.pause_on_fullscreen);
        assert!(parsed.pause_on_lock);

        let parsed = parse(args(&[
            "--file",
            "a.mp4",
            "--no-pause-on-battery",
            "--no-pause-on-fullscreen",
            "--no-pause-on-lock",
        ]))
        .expect("parse");
        assert!(!parsed.pause_on_battery);
        assert!(!parsed.pause_on_fullscreen);
        assert!(!parsed.pause_on_lock);
    }

    #[test]
    fn malformed_rect_is_rejected() {
        assert!(parse(args(&["--file", "a.mp4", "--rect", "1,2,3"])).is_err());
        assert!(parse(args(&["--file", "a.mp4", "--rect", "a,b,c,d"])).is_err());
        assert!(parse(args(&["--file", "a.mp4", "--rect", "0,0,0,100"])).is_err());
    }

    #[test]
    fn rect_defaults_to_none() {
        let parsed = parse(args(&["--file", "a.mp4"])).expect("parse");
        assert_eq!(parsed.rect, None);
        assert_eq!(parsed.pause_event, None);
        assert_eq!(parsed.gpu, None);
    }

    #[test]
    fn parses_gpu_selection() {
        let parsed = parse(args(&[
            "--file",
            "a.mp4",
            "--gpu-luid",
            "12345",
            "--gpu-name",
            "NVIDIA GeForce RTX 4070",
        ]))
        .expect("parse");
        let gpu = parsed.gpu.expect("gpu selected");
        assert_eq!(gpu.luid, 12345);
        assert_eq!(gpu.name, "NVIDIA GeForce RTX 4070");

        let name_only = parse(args(&["--file", "a.mp4", "--gpu-name", "Intel UHD Graphics"]))
            .expect("parse");
        assert_eq!(name_only.gpu.expect("name-only selection").luid, 0);

        let blank = parse(args(&["--file", "a.mp4", "--gpu-name", "  "])).expect("parse");
        assert_eq!(blank.gpu, None, "a blank GPU selection means auto");

        assert!(parse(args(&["--file", "a.mp4", "--gpu-luid", "not-a-number"])).is_err());
    }
}


