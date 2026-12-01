use bim_renderer::desktop::{WallpaperSurface, virtual_screen_rect};
use bim_renderer::gpu::{GpuPresenter, PresentStatus};

#[test]
#[ignore]
fn presents_600_frames_without_device_loss() {
    let rect = virtual_screen_rect();
    let surface = WallpaperSurface::create(rect).expect("window");
    let mut presenter =
        GpuPresenter::new(surface.hwnd(), rect.w as u32, rect.h as u32).expect("d3d11 device");

    for _ in 0..600 {
        assert_eq!(presenter.present(), PresentStatus::Ok);
    }
    assert!(
        presenter.vram_usage_bytes() > 0,
        "local VRAM usage should be readable"
    );
}

#[cfg(feature = "simulate-device-loss")]
#[test]
#[ignore]
fn recovers_from_simulated_device_loss() {
    let rect = virtual_screen_rect();
    let surface = WallpaperSurface::create(rect).expect("window");
    let mut presenter =
        GpuPresenter::new(surface.hwnd(), rect.w as u32, rect.h as u32).expect("d3d11 device");

    presenter.force_device_loss_for_test();
    assert_eq!(presenter.present(), PresentStatus::DeviceLost);

    presenter.reset().expect("recreate device");
    assert_eq!(presenter.present(), PresentStatus::Ok);
}
