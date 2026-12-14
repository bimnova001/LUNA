//! Process metrics for the memory-budget gate.

use windows::Win32::Graphics::Direct3D11::ID3D11Device;
use windows::Win32::Graphics::Dxgi::{
    DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
    DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter3, IDXGIDevice,
};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::core::Interface;

pub fn rss_bytes() -> u64 {
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) };
    if ok.is_ok() {
        counters.WorkingSetSize as u64
    } else {
        0
    }
}

/// Reads this process's local VRAM usage from the adapter that owns our device.
pub struct VramMeter {
    _device: ID3D11Device,
    adapter: IDXGIAdapter3,
}

impl VramMeter {
    pub fn new() -> Option<Self> {
        Self::on_adapter(None)
    }

    /// Measure the adapter with `luid` (`None` = Windows' default GPU).
    pub fn on_adapter(luid: Option<u64>) -> Option<Self> {
        unsafe {
            let (device, _context) = bim_win::gpu::create_device_for(luid).ok()?;
            let dxgi: IDXGIDevice = device.cast().ok()?;
            let adapter: IDXGIAdapter3 = dxgi.GetAdapter().ok()?.cast().ok()?;
            Some(Self {
                _device: device,
                adapter,
            })
        }
    }

    pub fn usage_bytes(&self) -> u64 {
        let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        match unsafe {
            self.adapter
                .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info)
        } {
            Ok(()) => info.CurrentUsage,
            Err(_) => 0,
        }
    }
}
