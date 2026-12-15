//! Real-ffmpeg cache test. Ignored by default; run with:
//! `BIM_TEST_VIDEO=... BIM_TEST_FFMPEG=... BIM_TEST_FFPROBE=... cargo test -p bim_core --test cache_real -- --ignored`

use bim_core::Fit;
use bim_core::cache;
use std::path::PathBuf;

fn env_path(name: &str) -> PathBuf {
    PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("set {name}")))
}

#[test]
#[ignore = "needs BIM_TEST_VIDEO, BIM_TEST_FFMPEG and BIM_TEST_FFPROBE"]
fn real_probe_and_transcode_produce_a_screen_sized_file() {
    let video = env_path("BIM_TEST_VIDEO");
    let ffmpeg = env_path("BIM_TEST_FFMPEG");
    let ffprobe = env_path("BIM_TEST_FFPROBE");

    let info = cache::probe(&ffprobe, &video).expect("ffprobe reads the video");
    assert!(info.width > 0 && info.height > 0);

    let plan = cache::plan((info.width, info.height), (2560, 1600), Fit::Cover)
        .expect("a 4K source needs a screen-sized copy");
    let dir = tempfile::TempDir::new().unwrap();
    let target = cache::cache_path(dir.path(), "test", &plan);
    cache::ensure(&ffmpeg, &video, &target, &plan).expect("ffmpeg writes the cache");
    assert!(cache::is_ready(&target));

    let cached = cache::probe(&ffprobe, &target).expect("the cache is readable");
    assert_eq!((cached.width, cached.height), (plan.width, plan.height));
    assert_eq!(
        cached.duration_secs.map(|s| s.round()),
        info.duration_secs.map(|s| s.round())
    );

    // A second call must be a no-op (the file is already ready).
    cache::ensure(&ffmpeg, &video, &target, &plan).expect("existing cache is reused");
}

#[test]
#[ignore = "needs BIM_TEST_FFMPEG"]
fn a_failed_transcode_leaves_no_temp_file() {
    let ffmpeg = env_path("BIM_TEST_FFMPEG");
    let dir = tempfile::TempDir::new().unwrap();
    let source = dir.path().join("broken.mp4");
    std::fs::write(&source, b"not a video").unwrap();
    let plan = cache::CachePlan {
        width: 640,
        height: 360,
        crop: true,
        fit: Fit::Cover,
    };
    let target = cache::cache_path(dir.path(), "broken", &plan);

    let error = cache::ensure(&ffmpeg, &source, &target, &plan).expect_err("ffmpeg rejects it");
    assert!(
        matches!(error, cache::CacheError::Ffmpeg(_)),
        "a broken source reports an ffmpeg failure, got {error:?}"
    );
    assert!(!target.exists(), "no cache file is published");

    let leftovers: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains("-tmp-"))
        .collect();
    assert!(
        leftovers.is_empty(),
        "temp files stay behind: {leftovers:?}"
    );
}
