//! Minimal, panic-free libmpv bindings loaded at runtime with `libloading`.
//!
//! We deliberately do not link against an import library: if the DLL is missing
//! the renderer degrades to a log line instead of failing to start, and we ship
//! whichever libmpv build the installer provides.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::{Path, PathBuf};

use bim_core::fit::Fit;
use bim_core::types::{GpuSelection, VideoSettings};
use libloading::Library;
use windows::Win32::Foundation::HWND;

const MPV_EVENT_NONE: i32 = 0;
const MPV_EVENT_SHUTDOWN: i32 = 1;
const MPV_EVENT_END_FILE: i32 = 7;
const MPV_EVENT_FILE_LOADED: i32 = 8;

const MPV_END_FILE_REASON_EOF: i32 = 0;
const MPV_END_FILE_REASON_ERROR: i32 = 4;

/// Cheap scaling chain for background wallpapers. Bicubic keeps upscaled
/// content sharp; bilinear downscaling plus disabled linear-light/correct
/// downscaling avoids large intermediate buffers and expensive shaders.
pub(crate) const SCALING_OPTIONS: &[(&str, &str)] = &[
    ("scale", "bicubic"),
    ("cscale", "bicubic"),
    ("dscale", "bilinear"),
    ("linear-downscaling", "no"),
    ("correct-downscaling", "no"),
    ("sigmoid-upscaling", "no"),
    ("deband", "no"),
    ("dither", "no"),
];

#[repr(C)]
struct MpvEvent {
    event_id: c_int,
    error: c_int,
    reply_userdata: u64,
    data: *mut c_void,
}

#[repr(C)]
struct MpvEventEndFile {
    reason: c_int,
    error: c_int,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EndReason {
    Eof,
    Error(String),
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerEvent {
    Loaded,
    Ended(EndReason),
    Warning(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlayerConfig {
    pub fps_cap: u8,
    pub fit: Fit,
    pub video: VideoSettings,
    /// GPU to present/decode on; `None` = mpv's default adapter.
    pub gpu: Option<GpuSelection>,
}

impl Default for PlayerConfig {
    fn default() -> Self {
        Self {
            fps_cap: 30,
            fit: Fit::Cover,
            video: VideoSettings::default(),
            gpu: None,
        }
    }
}

/// mpv option that pins D3D11 to one adapter (gpu-next / d3d11 only).
pub fn gpu_mpv_option(gpu: &GpuSelection) -> Option<(&'static str, String)> {
    let name = gpu.name.trim();
    (!name.is_empty()).then(|| ("d3d11-adapter", name.to_string()))
}

struct Api {
    create: unsafe extern "C" fn() -> *mut c_void,
    initialize: unsafe extern "C" fn(*mut c_void) -> c_int,
    set_option_string: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
    set_property_string: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
    get_property_string: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char,
    command: unsafe extern "C" fn(*mut c_void, *const *const c_char) -> c_int,
    wait_event: unsafe extern "C" fn(*mut c_void, f64) -> *mut MpvEvent,
    terminate_destroy: unsafe extern "C" fn(*mut c_void),
    free: unsafe extern "C" fn(*mut c_void),
    error_string: unsafe extern "C" fn(c_int) -> *const c_char,
}

impl Api {
    fn load(lib: &Library) -> Result<Self, String> {
        unsafe {
            macro_rules! sym {
                ($name:literal, $ty:ty) => {
                    *lib.get::<$ty>($name)
                        .map_err(|e| format!("libmpv missing {}: {e}", String::from_utf8_lossy(&$name[..])))? 
                };
            }
            Ok(Self {
                create: sym!(b"mpv_create\0", unsafe extern "C" fn() -> *mut c_void),
                initialize: sym!(b"mpv_initialize\0", unsafe extern "C" fn(*mut c_void) -> c_int),
                set_option_string: sym!(
                    b"mpv_set_option_string\0",
                    unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int
                ),
                set_property_string: sym!(
                    b"mpv_set_property_string\0",
                    unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int
                ),
                get_property_string: sym!(
                    b"mpv_get_property_string\0",
                    unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char
                ),
                command: sym!(
                    b"mpv_command\0",
                    unsafe extern "C" fn(*mut c_void, *const *const c_char) -> c_int
                ),
                wait_event: sym!(
                    b"mpv_wait_event\0",
                    unsafe extern "C" fn(*mut c_void, f64) -> *mut MpvEvent
                ),
                terminate_destroy: sym!(
                    b"mpv_terminate_destroy\0",
                    unsafe extern "C" fn(*mut c_void)
                ),
                free: sym!(b"mpv_free\0", unsafe extern "C" fn(*mut c_void)),
                error_string: sym!(
                    b"mpv_error_string\0",
                    unsafe extern "C" fn(c_int) -> *const c_char
                ),
            })
        }
    }
}

/// Candidate locations for `libmpv-2.dll`, most specific first.
pub fn library_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(dir) = std::env::var("BIM_MPV_DIR") {
        out.push(PathBuf::from(dir).join("libmpv-2.dll"));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        out.push(dir.join("libmpv-2.dll"));
        // Production installer bundles libmpv under `<install>/resources/`.
        out.push(dir.join("resources").join("libmpv-2.dll"));
    }
    out.push(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../vendor/mpv/dev/libmpv-2.dll"),
    );
    out
}

fn load_library() -> Result<Library, String> {
    let mut last = String::from("no candidate path");
    for candidate in library_candidates() {
        if !candidate.exists() {
            last = format!("{} not found", candidate.display());
            continue;
        }
        // SAFETY: loading a DLL is inherently unsafe; the path is ours.
        match unsafe { Library::new(&candidate) } {
            Ok(lib) => return Ok(lib),
            Err(err) => last = format!("{}: {err}", candidate.display()),
        }
    }
    Err(last)
}

pub struct Player {
    api: Api,
    _lib: Library,
    ctx: *mut c_void,
}

impl Player {
    pub fn new(hwnd: HWND, file: &Path, cfg: PlayerConfig) -> Result<Self, String> {
        let lib = load_library()?;
        let api = Api::load(&lib)?;
        let ctx = unsafe { (api.create)() };
        if ctx.is_null() {
            return Err("mpv_create returned null".into());
        }

        let mut player = Self {
            api,
            _lib: lib,
            ctx,
        };

        player.option("config", "no")?;
        player.option("terminal", "no")?;
        player.option("input-default-bindings", "no")?;
        player.option("osc", "no")?;
        player.option("ytdl", "no")?;
        player.option("idle", "yes")?;
        player.option("keep-open", "no")?;
        player.option("loop-file", "inf")?;
        player.option("vo", "gpu-next")?;
        player.option("gpu-api", "d3d11")?;
        if let Some(gpu) = &cfg.gpu
            && let Some((name, value)) = gpu_mpv_option(gpu)
            && let Err(err) = player.option(name, &value)
        {
            // Adapter selection is best-effort: an mpv build without
            // `d3d11-adapter` must still render on the default GPU.
            crate::logger::log("warn", &format!("cannot select GPU ({value}): {err}"));
        }
        player.option("hwdec", "d3d11va")?;
        // Wallpapers are background content: skip the desktop-player scaler
        // chain. These settings cut memory and GPU time a lot on 4K sources
        // (measured ~23% less RAM, ~55% less GPU on a 2560x1600 screen) with no
        // visible difference at wallpaper size. BIM_MPV_OPTS can override them.
        for (name, value) in SCALING_OPTIONS {
            if let Err(err) = player.option(name, value) {
                crate::logger::log("warn", &format!("cannot set {name}={value}: {err}"));
            }
        }
        player.option("video-sync", "audio")?;
        // Keep memory bounded. Muted videos (the default) skip audio entirely;
        // unmuted per-video output needs an audio pipeline. Restart on `muted`.
        let video = cfg.video.sanitized();
        player.option("audio", if video.muted { "no" } else { "auto" })?;
        player.option("demuxer-thread", "no")?;
        player.option("cache", "no")?;
        player.option("swapchain-depth", "1")?;
        player.option("vd-lavc-threads", "2")?;
        player.option("wid", &(hwnd.0 as isize).to_string())?;
        player.option("mute", if video.muted { "yes" } else { "no" })?;
        player.option("brightness", &video.brightness.to_string())?;
        player.option("contrast", &video.contrast.to_string())?;
        player.option("saturation", &video.saturation.to_string())?;
        player.option("hue", &video.hue.to_string())?;
        player.option("gamma", &video.gamma.to_string())?;
        player.option("speed", &format!("{:.6}", video.speed))?;
        if cfg.fps_cap > 0 {
            player.option("vf", &format!("fps={}", cfg.fps_cap))?;
        }
        for (name, value) in cfg.fit.mpv_args() {
            if let Err(err) = player.option(name, value) {
                if name == "video-unscaled" {
                    // Older libmpv builds may not know `downscale-big`; falling
                    // back to normal fitting avoids a 4K wallpaper overflowing
                    // a smaller screen.
                    crate::logger::log(
                        "warn",
                        &format!("cannot set {name}={value}: {err}; fitting instead"),
                    );
                    player.option("video-unscaled", "no")?;
                } else {
                    return Err(err);
                }
            }
        }
        // Experiment hook: BIM_MPV_OPTS="cache=no;vd-lavc-threads=2"
        if let Ok(extra) = std::env::var("BIM_MPV_OPTS") {
            for pair in extra.split(';').filter(|p| !p.trim().is_empty()) {
                if let Some((name, value)) = pair.split_once('=') {
                    player.option(name.trim(), value.trim())?;
                }
            }
        }

        let init = unsafe { (player.api.initialize)(player.ctx) };
        if init < 0 {
            return Err(player.error_text(init));
        }

        player.command(&["loadfile", &path_to_string(file), "replace"])?;
        Ok(player)
    }

    fn error_text(&self, code: c_int) -> String {
        unsafe {
            let ptr = (self.api.error_string)(code);
            if ptr.is_null() {
                format!("mpv error {code}")
            } else {
                CStr::from_ptr(ptr).to_string_lossy().into_owned()
            }
        }
    }

    fn option(&mut self, name: &str, value: &str) -> Result<(), String> {
        let name = CString::new(name).map_err(|e| e.to_string())?;
        let value = CString::new(value).map_err(|e| e.to_string())?;
        let code = unsafe { (self.api.set_option_string)(self.ctx, name.as_ptr(), value.as_ptr()) };
        if code < 0 {
            Err(self.error_text(code))
        } else {
            Ok(())
        }
    }

    pub fn command(&mut self, args: &[&str]) -> Result<(), String> {
        let owned: Vec<CString> = args
            .iter()
            .map(|a| CString::new(*a))
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())?;
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        let code = unsafe { (self.api.command)(self.ctx, ptrs.as_ptr()) };
        if code < 0 {
            Err(self.error_text(code))
        } else {
            Ok(())
        }
    }

    pub fn set_pause(&mut self, paused: bool) {
        let value = CString::new(if paused { "yes" } else { "no" }).unwrap_or_default();
        let name = CString::new("pause").unwrap_or_default();
        unsafe {
            (self.api.set_property_string)(self.ctx, name.as_ptr(), value.as_ptr());
        }
    }

    pub fn seek(&mut self, secs: f64) {
        let _ = self.command(&["seek", &format!("{secs:.3}"), "absolute"]);
    }

    pub fn position(&self) -> f64 {
        self.property("time-pos")
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0)
    }

    pub fn hwdec(&self) -> Option<String> {
        self.property("hwdec-current")
    }

    pub fn fps(&self) -> Option<f64> {
        self.property("estimated-vf-fps")
            .and_then(|v| v.parse::<f64>().ok())
    }

    /// Playback position; frozen while paused, which is how tests prove a pause.
    pub fn time_pos(&self) -> Option<f64> {
        self.property("time-pos")
            .and_then(|v| v.parse::<f64>().ok())
    }

    /// Active hardware decoder (e.g. `d3d11va`), or `no` for CPU decoding.
    pub fn hwdec_current(&self) -> Option<String> {
        self.property("hwdec-current")
    }

    fn property(&self, name: &str) -> Option<String> {
        let name = CString::new(name).ok()?;
        unsafe {
            let ptr = (self.api.get_property_string)(self.ctx, name.as_ptr());
            if ptr.is_null() {
                return None;
            }
            let value = CStr::from_ptr(ptr).to_string_lossy().into_owned();
            (self.api.free)(ptr as *mut c_void);
            if value.is_empty() { None } else { Some(value) }
        }
    }

    /// Drain pending events without blocking. Never panics.
    pub fn poll(&mut self) -> Vec<PlayerEvent> {
        let mut events = Vec::new();
        loop {
            let event = unsafe { (self.api.wait_event)(self.ctx, 0.0) };
            if event.is_null() {
                break;
            }
            let event = unsafe { &*event };
            match event.event_id {
                MPV_EVENT_NONE => break,
                MPV_EVENT_FILE_LOADED => events.push(PlayerEvent::Loaded),
                MPV_EVENT_SHUTDOWN => {
                    events.push(PlayerEvent::Ended(EndReason::Stopped));
                    break;
                }
                MPV_EVENT_END_FILE => {
                    let reason = if event.data.is_null() {
                        -1
                    } else {
                        unsafe { (*(event.data as *const MpvEventEndFile)).reason }
                    };
                    let ended = match reason {
                        MPV_END_FILE_REASON_EOF => EndReason::Eof,
                        MPV_END_FILE_REASON_ERROR => EndReason::Error(self.error_text(event.error)),
                        _ => EndReason::Stopped,
                    };
                    events.push(PlayerEvent::Ended(ended));
                }
                _ => {
                    if event.error < 0 {
                        events.push(PlayerEvent::Warning(self.error_text(event.error)));
                    }
                }
            }
        }
        events
    }

    pub fn stop(&mut self) {
        let _ = self.command(&["stop"]);
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        if !self.ctx.is_null() {
            unsafe { (self.api.terminate_destroy)(self.ctx) };
            self.ctx = std::ptr::null_mut();
        }
    }
}

fn path_to_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn gpu_selection_maps_to_d3d11_adapter_and_blank_means_auto() {
        let gpu = bim_core::types::GpuSelection {
            luid: 7,
            name: "NVIDIA GeForce RTX 4070".into(),
        };
        assert_eq!(
            super::gpu_mpv_option(&gpu),
            Some(("d3d11-adapter", "NVIDIA GeForce RTX 4070".to_string()))
        );
        let blank = bim_core::types::GpuSelection {
            luid: 7,
            name: "   ".into(),
        };
        assert_eq!(super::gpu_mpv_option(&blank), None);
        assert_eq!(super::PlayerConfig::default().gpu, None);
    }

    #[test]
    fn wallpaper_scaling_chain_is_cheap_but_keeps_bicubic_upscaling() {
        let opts = super::SCALING_OPTIONS;
        assert!(opts.contains(&("scale", "bicubic")));
        assert!(opts.contains(&("dscale", "bilinear")));
        assert!(opts.contains(&("linear-downscaling", "no")));
        assert!(opts.contains(&("correct-downscaling", "no")));
        // Never let a future edit silently reintroduce desktop-player defaults.
        assert!(!opts.iter().any(|(_, value)| *value == "lanczos"));
    }

    #[test]
    fn library_candidates_include_install_resources_dir() {
        // Production MSI installs libmpv-2.dll under `<install>/resources/`,
        // NOT beside renderer.exe. `library_candidates` must search it.
        let candidates = super::library_candidates();
        let has_resources = candidates
            .iter()
            .any(|p| p.ends_with("resources/libmpv-2.dll") || p.ends_with("resources\\libmpv-2.dll"));
        assert!(has_resources, "no resources/ candidate in {candidates:?}");
    }
}
