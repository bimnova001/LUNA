//! GPU enumeration and D3D11 device creation on a chosen adapter.
//!
//! The renderer exposes a GPU picker; the agent lists adapters through this
//! module and hands the persisted LUID/name to `renderer.exe`. Everything here
//! is best-effort: a machine without DXGI must still fall back to Windows'
//! default GPU instead of failing to show a wallpaper.

use bim_core::types::{GpuAdapter, GpuSelection};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
    ID3D11DeviceContext,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIAdapter, IDXGIAdapter1, IDXGIFactory1,
};
use windows::core::Interface;

/// Pack `LUID { LowPart, HighPart }` into a single stable `u64`.
pub fn pack_luid(luid: windows::Win32::Foundation::LUID) -> u64 {
    ((luid.HighPart as u32 as u64) << 32) | luid.LowPart as u64
}

fn utf16_array_to_string(raw: &[u16]) -> String {
    let len = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
    String::from_utf16_lossy(&raw[..len])
}

fn factory() -> windows::core::Result<IDXGIFactory1> {
    // SAFETY: no out-parameters; DXGI is initialized by the OS.
    unsafe { CreateDXGIFactory1() }
}

fn adapter_desc(adapter: &IDXGIAdapter1) -> windows::core::Result<GpuAdapter> {
    let desc = unsafe { adapter.GetDesc1() }?;
    Ok(GpuAdapter {
        luid: pack_luid(desc.AdapterLuid),
        name: utf16_array_to_string(&desc.Description),
        vendor_id: desc.VendorId,
        dedicated_vram_bytes: desc.DedicatedVideoMemory as u64,
        software: desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0,
    })
}

/// Hardware DXGI adapters, in Windows' preference order. Software adapters
/// (Microsoft Basic Render Driver) are skipped: libmpv cannot select them via
/// `d3d11-adapter`, so offering them would silently render on the default GPU.
pub fn enumerate() -> Vec<GpuAdapter> {
    let Ok(factory) = factory() else {
        return Vec::new();
    };
    let mut adapters = Vec::new();
    let mut index = 0u32;
    // SAFETY: `index` walks the factory's adapter list; a failed call ends it.
    while let Ok(adapter) = unsafe { factory.EnumAdapters1(index) } {
        if let Ok(info) = adapter_desc(&adapter)
            && !info.software
        {
            adapters.push(info);
        }
        index = index.saturating_add(1);
    }
    adapters
}

/// Resolve a saved choice against the adapters present on this machine.
pub fn resolve(selection: &GpuSelection) -> Option<GpuAdapter> {
    selection.resolve(&enumerate()).cloned()
}

fn find_adapter(luid: u64) -> Option<IDXGIAdapter1> {
    let factory = factory().ok()?;
    let mut index = 0u32;
    loop {
        let adapter = unsafe { factory.EnumAdapters1(index) }.ok()?;
        let desc = unsafe { adapter.GetDesc1() }.ok()?;
        if pack_luid(desc.AdapterLuid) == luid {
            return Some(adapter);
        }
        index = index.saturating_add(1);
    }
}

/// Create a D3D11 device on the adapter with `luid`, or on Windows' default
/// adapter when `luid` is `None` / no longer present.
pub fn create_device_for(
    luid: Option<u64>,
) -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext)> {
    let mut device: Option<ID3D11Device> = None;
    let mut context: Option<ID3D11DeviceContext> = None;
    let mut feature_level = D3D_FEATURE_LEVEL_11_0;

    let adapter = luid
        .and_then(find_adapter)
        .and_then(|adapter| adapter.cast::<IDXGIAdapter>().ok());
    let (adapter_arg, driver_type) = match &adapter {
        Some(adapter) => (Some(adapter), D3D_DRIVER_TYPE_UNKNOWN),
        None => (None, D3D_DRIVER_TYPE_HARDWARE),
    };

    // SAFETY: `adapter_arg` (when set) is a live adapter local to this call and
    // the out-parameters are valid writable storage.
    unsafe {
        D3D11CreateDevice(
            adapter_arg,
            driver_type,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            Some(&mut feature_level),
            Some(&mut context),
        )?;
    }

    let device = device
        .ok_or_else(|| windows::core::Error::from_hresult(windows::Win32::Foundation::E_POINTER))?;
    let context = context
        .ok_or_else(|| windows::core::Error::from_hresult(windows::Win32::Foundation::E_POINTER))?;
    Ok((device, context))
}

#[cfg(test)]
mod tests {
    use super::{enumerate, pack_luid};

    #[test]
    fn packs_luid_low_and_high_parts_without_collisions() {
        let luid = windows::Win32::Foundation::LUID {
            LowPart: 0x89AB_CDEF,
            HighPart: 0x0123_4567,
        };
        assert_eq!(pack_luid(luid), 0x0123_4567_89AB_CDEF);
        let other = windows::Win32::Foundation::LUID {
            LowPart: 0x0000_0001,
            HighPart: 0,
        };
        assert_eq!(pack_luid(other), 1);
        assert_ne!(pack_luid(luid), pack_luid(other));
    }

    #[test]
    fn enumerate_skips_software_adapters() {
        // An empty list is also fine (no DXGI in a container); the point is
        // that a software renderer is never offered as a wallpaper GPU.
        assert!(enumerate().iter().all(|adapter| !adapter.software));
    }
}
