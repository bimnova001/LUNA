use serde::{Deserialize, Serialize};

/// How a video is mapped onto the target rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    /// Fill the screen, cropping overflow (default).
    #[default]
    Cover,
    /// Fit inside the screen, letterboxed.
    Contain,
    /// Ignore aspect ratio.
    Stretch,
    /// Native size, but downscaled when the video is larger than the screen.
    Original,
}

impl Fit {
    /// mpv option pairs that realise this fit mode.
    pub fn mpv_args(self) -> Vec<(&'static str, &'static str)> {
        match self {
            Fit::Cover => vec![("panscan", "1.0")],
            Fit::Contain => vec![("panscan", "0")],
            Fit::Stretch => vec![("keepaspect", "no")],
            // `downscale-big`: keep 1:1 pixels unless the video is larger than
            // the window, in which case it is scaled down to fit (never up).
            Fit::Original => vec![("video-unscaled", "downscale-big")],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Fit;

    #[test]
    fn cover_maps_to_panscan_one() {
        assert_eq!(Fit::Cover.mpv_args(), vec![("panscan", "1.0")]);
    }

    #[test]
    fn contain_maps_to_panscan_zero() {
        assert_eq!(Fit::Contain.mpv_args(), vec![("panscan", "0")]);
    }

    #[test]
    fn stretch_disables_keepaspect() {
        assert_eq!(Fit::Stretch.mpv_args(), vec![("keepaspect", "no")]);
    }

    #[test]
    fn original_downscales_only_when_larger_than_the_window() {
        assert_eq!(
            Fit::Original.mpv_args(),
            vec![("video-unscaled", "downscale-big")]
        );
    }
}
