//! D3D11 presentation for the wallpaper window background + VRAM accounting.

use windows::Win32::Foundation::{E_POINTER, HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
    ID3D11DeviceContext,
};
use windows::core::Interface;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET,
    DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_PRESENT, DXGI_QUERY_VIDEO_MEMORY_INFO,
    DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter3, IDXGIDevice, IDXGISwapChain1,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentStatus {
    Ok,
    DeviceLost,
    Fatal,
}

pub struct GpuPresenter {
    hwnd: HWND,
    width: u32,
    height: u32,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    swapchain: Option<IDXGISwapChain1>,
    adapter: IDXGIAdapter3,
    #[cfg(feature = "simulate-device-loss")]
    forced_loss: bool,
}

struct DeviceBundle {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    swapchain: IDXGISwapChain1,
    adapter: IDXGIAdapter3,
}

fn create_device(hwnd: HWND, width: u32, height: u32) -> windows::core::Result<DeviceBundle> {
    unsafe {
        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;
        let mut feature_level = D3D_FEATURE_LEVEL_11_0;

        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            Some(&mut feature_level),
            Some(&mut context),
        )?;

        let device = device.ok_or_else(|| windows::core::Error::from_hresult(E_POINTER))?;
        let context = context.ok_or_else(|| windows::core::Error::from_hresult(E_POINTER))?;

        let factory: windows::Win32::Graphics::Dxgi::IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width,
            Height: height,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            Flags: 0,
        };
        let swapchain = factory.CreateSwapChainForHwnd(&device, hwnd, &desc, None, None)?;

        let dxgi_device: IDXGIDevice = device.cast()?;
        let adapter: IDXGIAdapter3 = dxgi_device.GetAdapter()?.cast()?;

        Ok(DeviceBundle {
            device,
            context,
            swapchain,
            adapter,
        })
    }
}

impl GpuPresenter {
    pub fn new(hwnd: HWND, width: u32, height: u32) -> windows::core::Result<Self> {
        let bundle = create_device(hwnd, width, height)?;
        Ok(Self {
            hwnd,
            width,
            height,
            device: bundle.device,
            context: bundle.context,
            swapchain: Some(bundle.swapchain),
            adapter: bundle.adapter,
            #[cfg(feature = "simulate-device-loss")]
            forced_loss: false,
        })
    }

    pub fn present(&mut self) -> PresentStatus {
        #[cfg(feature = "simulate-device-loss")]
        if self.forced_loss {
            return PresentStatus::DeviceLost;
        }

        let Some(swapchain) = self.swapchain.as_ref() else {
            return PresentStatus::Fatal;
        };
        let hr = unsafe { swapchain.Present(1, DXGI_PRESENT(0)) };
        if hr.is_ok() {
            PresentStatus::Ok
        } else if hr == DXGI_ERROR_DEVICE_REMOVED || hr == DXGI_ERROR_DEVICE_RESET {
            PresentStatus::DeviceLost
        } else {
            PresentStatus::Fatal
        }
    }

    pub fn reset(&mut self) -> windows::core::Result<()> {
        // DXGI allows only one flip-model swapchain per HWND: release the old one first.
        self.swapchain = None;
        let bundle = create_device(self.hwnd, self.width, self.height)?;
        self.context = bundle.context;
        self.swapchain = Some(bundle.swapchain);
        self.adapter = bundle.adapter;
        #[cfg(feature = "simulate-device-loss")]
        {
            self.forced_loss = false;
        }
        Ok(())
    }

    pub fn vram_usage_bytes(&self) -> u64 {
        let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        let ok = unsafe {
            self.adapter
                .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info)
        };
        if ok.is_ok() {
            info.CurrentUsage
        } else {
            0
        }
    }

    pub fn swapchain(&self) -> Option<&IDXGISwapChain1> {
        self.swapchain.as_ref()
    }

    pub fn device(&self) -> &ID3D11Device {
        &self.device
    }

    pub fn context(&self) -> &ID3D11DeviceContext {
        &self.context
    }

    #[cfg(feature = "simulate-device-loss")]
    pub fn force_device_loss_for_test(&mut self) {
        self.forced_loss = true;
    }
}
