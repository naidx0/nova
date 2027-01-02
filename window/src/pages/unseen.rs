//! For tests on a desktop that nobody sees. The system calls a window there covered, and the kit draws no more pictures
//! then. With `NOVA_UNSEEN` in its environment this program does not hear it, so that each picture is drawn and can be
//! looked at. It names a folder, and a file there asks for what a test cannot do from outside: `lose` for a graphics card
//! that is gone, once, `no-pages` for a system that gives no room for pages, and `one` for a window that is the only one for
//! its folder, as it is for a person.

use std::ffi::c_void;
use std::sync::OnceLock;

use windows::Win32::Foundation::{DXGI_STATUS_OCCLUDED, HMODULE, S_OK};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_DEVICE_REMOVED, DXGI_PRESENT, DXGI_PRESENT_PARAMETERS, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2, IDXGISwapChain2,
};
use windows::core::{HRESULT, Interface, Result};

type Present = unsafe extern "system" fn(*mut c_void, u32, DXGI_PRESENT) -> HRESULT;
static REAL: OnceLock<Present> = OnceLock::new();
/// The one that also says where a picture is new.
type Present1 = unsafe extern "system" fn(*mut c_void, u32, DXGI_PRESENT, *const DXGI_PRESENT_PARAMETERS) -> HRESULT;
static REAL_1: OnceLock<Present1> = OnceLock::new();

/// True when there shall be no pages.
pub fn draws() -> bool {
    // No device of its own there: the driver of the card would be loaded by it, and the start that is measured would find it.
    #[cfg(feature = "measure")]
    if std::env::var_os("NOVA_PRESENTED").is_some() {
        if let Err(why) = super::nowhere::stands_in() {
            eprintln!("nothing stands in for the swapchain: {why}");
        }
        return super::asks("no-pages");
    }
    if std::env::var_os("NOVA_UNSEEN").is_some()
        && let Err(why) = hears()
    {
        eprintln!("only the first picture will be drawn: {why}");
    }
    super::asks("no-pages")
}

fn hears() -> Result<()> {
    // SAFETY: a fresh one of this device, only for the table that all of them share. See `under::swap`.
    unsafe {
        let mut gpu = None;
        let version = D3D11_SDK_VERSION;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            Default::default(),
            None,
            version,
            Some(&mut gpu),
            None,
            None,
        )?;
        let gpu: ID3D11Device = gpu.ok_or(windows::core::Error::empty())?;
        let factory: IDXGIFactory2 = gpu.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
        let what = DXGI_SWAP_CHAIN_DESC1 {
            Width: 8,
            Height: 8,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            ..Default::default()
        };
        let one: IDXGISwapChain2 = factory.CreateSwapChainForComposition(&gpu, &what, None)?.cast()?;
        let table = std::ptr::from_ref(&one.vtable().base__).cast_mut();
        super::under::swap(std::ptr::addr_of_mut!((*table).base__.Present), present, &REAL)?;
        super::under::swap(std::ptr::addr_of_mut!((*table).Present1), present_1, &REAL_1)
    }
}

unsafe extern "system" fn present(this: *mut c_void, every: u32, how: DXGI_PRESENT) -> HRESULT {
    let Some(real) = REAL.get() else { return S_OK };
    // SAFETY: what we were called with, as it came.
    shows(this, how, |this| unsafe { real(this, every, how) })
}

unsafe extern "system" fn present_1(
    this: *mut c_void,
    every: u32,
    how: DXGI_PRESENT,
    news: *const DXGI_PRESENT_PARAMETERS,
) -> HRESULT {
    let Some(real) = REAL_1.get() else { return S_OK };
    // SAFETY: what we were called with, as it came.
    shows(this, how, |this| unsafe { real(this, every, how, news) })
}

fn shows(this: *mut c_void, how: DXGI_PRESENT, real: impl FnOnce(*mut c_void) -> HRESULT) -> HRESULT {
    if how == DXGI_PRESENT(0) && super::asks("lose") {
        let at = std::env::var_os("NOVA_UNSEEN").unwrap_or_default();
        let _ = std::fs::remove_file(std::path::Path::new(&at).join("lose"));
        return DXGI_ERROR_DEVICE_REMOVED;
    }
    let said = real(this);
    #[cfg(feature = "measure")]
    if how == DXGI_PRESENT(0) && said.is_ok() {
        crate::meter::presented(this);
    }
    if said == DXGI_STATUS_OCCLUDED { S_OK } else { said }
}
