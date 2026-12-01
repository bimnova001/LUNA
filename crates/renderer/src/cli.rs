//! Command line for `renderer.exe`.

use bim_core::fit::Fit;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    pub file: PathBuf,
    pub fps_cap: u8,
    pub fit: Fit,
    pub duration_secs: Option<u64>,
    pub pipe: Option<String>,
    pub muted: bool,
    /// Pause when a fullscreen game is detected (agent normally drives this).
    pub respect_pause_policy: bool,
    #[cfg(feature = "simulate-device-loss")]
    pub simulate_device_loss: bool,
}

pub const USAGE: &str = "renderer --file <video> [--fps 30|60] [--fit cover|contain|stretch|original] \
[--duration <secs>] [--pipe <name>] [--unmute] [--no-pause-policy]";

pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Args, String> {
    let mut file: Option<PathBuf> = None;
    let mut fps_cap = 30u8;
    let mut fit = Fit::Cover;
    let mut duration_secs = None;
    let mut pipe = None;
    let mut muted = true;
    let mut respect_pause_policy = true;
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
            "--unmute" => muted = false,
            "--no-pause-policy" => respect_pause_policy = false,
            #[cfg(feature = "simulate-device-loss")]
            "--simulate-device-loss" => simulate_device_loss = true,
            "--help" | "-h" => return Err(USAGE.to_string()),
            other => return Err(format!("unknown argument {other}")),
        }
    }

    let file = file.ok_or_else(|| format!("--file is required. {USAGE}"))?;
    Ok(Args {
        file,
        fps_cap,
        fit,
        duration_secs,
        pipe,
        muted,
        respect_pause_policy,
        #[cfg(feature = "simulate-device-loss")]
        simulate_device_loss,
    })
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
}
