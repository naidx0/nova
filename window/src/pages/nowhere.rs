//! In the session of the services, where a program lands that another computer started, Windows makes no swapchain of any kind,
//! and the kit closes its window. With `NOVA_PRESENTED=<folder>` it gets one of ours there: the same card draws the same
//! picture into the same kind of texture, and only the showing is left out. Each picture that differs from the one before it
//! comes to that folder, as `<seconds>-<width>x<height>`, named by the moment at which the card was ready with it.
//!
//! What it cannot say: how long Windows takes to show a picture, and how long a window waits for the beat of a screen.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{E_NOTIMPL, HANDLE, HWND, S_OK};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_READ, D3D11_MAP_FLAG_DO_NOT_WAIT,
    D3D11_MAP_READ, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_MODE_DESC, DXGI_MODE_ROTATION, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Threading::CreateEventW;
use windows::core::{BOOL, GUID, HRESULT, IUnknown, Interface, OutRef, Ref, Result, implement};

type Make = unsafe extern "system" fn(
    *mut c_void,
    *mut c_void,
    HWND,
    *const DXGI_SWAP_CHAIN_DESC1,
    *const DXGI_SWAP_CHAIN_FULLSCREEN_DESC,
    *mut c_void,
    *mut *mut c_void,
) -> HRESULT;
static REAL: OnceLock<Make> = OnceLock::new();

/// From now on a window that Windows gives no swapchain gets one of ours.
pub fn stands_in() -> Result<()> {
    if REAL.get().is_some() {
        return Ok(());
    }
    // SAFETY: a fresh one, only for the table that all of them share. It stays as long as the program, and no window opens yet.
    unsafe {
        let factory: IDXGIFactory2 = CreateDXGIFactory1()?;
        let table = std::ptr::from_ref(factory.vtable()).cast_mut();
        super::under::swap(std::ptr::addr_of_mut!((*table).CreateSwapChainForHwnd), make, &REAL)
    }
}

/// Stands where the system's own call stood.
unsafe extern "system" fn make(
    this: *mut c_void,
    device: *mut c_void,
    window: HWND,
    what: *const DXGI_SWAP_CHAIN_DESC1,
    full: *const DXGI_SWAP_CHAIN_FULLSCREEN_DESC,
    only: *mut c_void,
    out: *mut *mut c_void,
) -> HRESULT {
    let Some(real) = REAL.get() else { return E_NOTIMPL };
    // SAFETY: what we were called with goes on to the system as it came; the device and the description live until we return.
    unsafe {
        let said = real(this, device, window, what, full, only, out);
        if said != DXGI_ERROR_NOT_CURRENTLY_AVAILABLE {
            return said;
        }
        let ours = || -> Result<IDXGISwapChain1> {
            let device = IUnknown::from_raw_borrowed(&device).ok_or(E_NOTIMPL)?.cast::<ID3D11Device>()?;
            let chain: IDXGISwapChain2 = Nowhere::new(device, *what)?.into();
            chain.cast()
        };
        match ours() {
            Ok(chain) => {
                out.write(chain.into_raw());
                S_OK
            }
            Err(why) => why.code(),
        }
    }
}

#[implement(IDXGISwapChain2)]
struct Nowhere {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    now: Mutex<(DXGI_SWAP_CHAIN_DESC1, Option<ID3D11Texture2D>)>,
    reads: mpsc::Sender<ID3D11Texture2D>,
}

impl Nowhere {
    fn new(device: ID3D11Device, mut what: DXGI_SWAP_CHAIN_DESC1) -> Result<Self> {
        // Nothing shows its texture, so it is the one that is drawn into next as well.
        what.BufferCount = 1;
        // SAFETY: a plain question to a living device.
        let context = unsafe { device.GetImmediateContext() }?;
        let (reads, copies) = mpsc::channel();
        let (at, on) = (PathBuf::from(std::env::var_os("NOVA_PRESENTED").unwrap_or_default()), context.clone());
        std::thread::spawn(move || keeps(&at, &on, &copies));
        Ok(Self { device, context, now: Mutex::new((what, None)), reads })
    }

    fn texture(&self, staging: bool) -> Result<ID3D11Texture2D> {
        let what = self.now.lock().unwrap_or_else(PoisonError::into_inner).0;
        let mut it = D3D11_TEXTURE2D_DESC {
            Width: what.Width,
            Height: what.Height,
            MipLevels: 1,
            ArraySize: 1,
            Format: what.Format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
            ..Default::default()
        };
        if staging {
            (it.Usage, it.BindFlags, it.CPUAccessFlags) = (D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32);
        }
        let mut made = None;
        // SAFETY: the description and the place for the answer live until the call returns.
        unsafe { self.device.CreateTexture2D(&it, None, Some(&mut made)) }?;
        made.ok_or(E_NOTIMPL.into())
    }

    fn goes_out(&self) -> Result<()> {
        let picture = self.now.lock().unwrap_or_else(PoisonError::into_inner).1.clone().ok_or(E_NOTIMPL)?;
        let copy = self.texture(true)?;
        // SAFETY: two textures of one size and kind on this device; the kit has its context protected for many threads.
        unsafe {
            self.context.CopyResource(&copy, &picture);
            self.context.Flush();
        }
        let _ = self.reads.send(copy);
        Ok(())
    }
}

/// Beside the window, so that nothing there waits for the card or for the disk.
fn keeps(at: &Path, context: &ID3D11DeviceContext, copies: &mpsc::Receiver<ID3D11Texture2D>) {
    let mut last = vec![];
    for copy in copies {
        let (mut what, mut there) = (D3D11_TEXTURE2D_DESC::default(), Default::default());
        // SAFETY: a copy that only this thread has. Its bytes are read before it is given back.
        let bytes = unsafe {
            copy.GetDesc(&mut what);
            loop {
                let flags = D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32;
                match context.Map(&copy, 0, D3D11_MAP_READ, flags, Some(&mut there)) {
                    Ok(()) => break,
                    Err(why) if why.code() == DXGI_ERROR_WAS_STILL_DRAWING => {
                        std::thread::sleep(Duration::from_micros(500));
                    }
                    Err(_) => return,
                }
            }
            let ready = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64();
            let mut bytes = Vec::with_capacity(what.Width as usize * what.Height as usize * 4);
            for y in 0..what.Height as usize {
                let line = there.pData.cast::<u8>().add(y * there.RowPitch as usize);
                bytes.extend_from_slice(std::slice::from_raw_parts(line, what.Width as usize * 4));
            }
            context.Unmap(&copy, 0);
            (ready, bytes)
        };
        let (ready, bytes) = bytes;
        if bytes != last {
            // Whoever reads the folder never finds half of one.
            let name = format!("{ready:.6}-{}x{}", what.Width, what.Height);
            let half = at.join("half");
            let _ = std::fs::write(&half, &bytes).and_then(|()| std::fs::rename(&half, at.join(name)));
            last = bytes;
        }
    }
}

/// What the kit asks of none.
fn no<T>() -> Result<T> {
    Err(E_NOTIMPL.into())
}

#[allow(non_snake_case, reason = "the names of the system")]
impl IDXGISwapChain_Impl for Nowhere_Impl {
    fn Present(&self, _: u32, how: DXGI_PRESENT) -> HRESULT {
        if how.contains(DXGI_PRESENT_TEST) {
            return S_OK;
        }
        self.goes_out().map_or_else(|why| why.code(), |()| S_OK)
    }
    fn GetBuffer(&self, _: u32, kind: *const GUID, out: *mut *mut c_void) -> Result<()> {
        let had = self.now.lock().unwrap_or_else(PoisonError::into_inner).1.clone();
        let it = had.map_or_else(|| self.texture(false), Ok)?;
        self.now.lock().unwrap_or_else(PoisonError::into_inner).1 = Some(it.clone());
        // SAFETY: what we were called with, as it came.
        unsafe { it.query(kind, out) }.ok()
    }
    fn ResizeBuffers(&self, _: u32, w: u32, h: u32, kind: DXGI_FORMAT, _: &DXGI_SWAP_CHAIN_FLAG) -> Result<()> {
        let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        (now.0.Width, now.0.Height, now.0.Format, now.1) = (w, h, kind, None);
        Ok(())
    }
    fn SetFullscreenState(&self, _: BOOL, _: Ref<IDXGIOutput>) -> Result<()> {
        no()
    }
    fn GetFullscreenState(&self, _: *mut BOOL, _: OutRef<IDXGIOutput>) -> Result<()> {
        no()
    }
    fn GetDesc(&self) -> Result<DXGI_SWAP_CHAIN_DESC> {
        no()
    }
    fn ResizeTarget(&self, _: *const DXGI_MODE_DESC) -> Result<()> {
        no()
    }
    fn GetContainingOutput(&self) -> Result<IDXGIOutput> {
        no()
    }
    fn GetFrameStatistics(&self, _: *mut DXGI_FRAME_STATISTICS) -> Result<()> {
        no()
    }
    fn GetLastPresentCount(&self) -> Result<u32> {
        no()
    }
}

#[allow(non_snake_case, reason = "the names of the system")]
impl IDXGISwapChain1_Impl for Nowhere_Impl {
    fn GetDesc1(&self) -> Result<DXGI_SWAP_CHAIN_DESC1> {
        Ok(self.now.lock().unwrap_or_else(PoisonError::into_inner).0)
    }
    fn GetFullscreenDesc(&self) -> Result<DXGI_SWAP_CHAIN_FULLSCREEN_DESC> {
        no()
    }
    fn GetHwnd(&self) -> Result<HWND> {
        no()
    }
    fn GetCoreWindow(&self, _: *const GUID, _: *mut *mut c_void) -> Result<()> {
        no()
    }
    fn Present1(&self, every: u32, how: DXGI_PRESENT, _: *const DXGI_PRESENT_PARAMETERS) -> HRESULT {
        self.Present(every, how)
    }
    fn IsTemporaryMonoSupported(&self) -> BOOL {
        false.into()
    }
    fn GetRestrictToOutput(&self) -> Result<IDXGIOutput> {
        no()
    }
    fn SetBackgroundColor(&self, _: *const DXGI_RGBA) -> Result<()> {
        no()
    }
    fn GetBackgroundColor(&self) -> Result<DXGI_RGBA> {
        no()
    }
    fn SetRotation(&self, _: DXGI_MODE_ROTATION) -> Result<()> {
        no()
    }
    fn GetRotation(&self) -> Result<DXGI_MODE_ROTATION> {
        no()
    }
}

#[allow(non_snake_case, reason = "the names of the system")]
impl IDXGISwapChain2_Impl for Nowhere_Impl {
    fn SetSourceSize(&self, _: u32, _: u32) -> Result<()> {
        no()
    }
    fn GetSourceSize(&self, _: *mut u32, _: *mut u32) -> Result<()> {
        no()
    }
    fn SetMaximumFrameLatency(&self, _: u32) -> Result<()> {
        Ok(())
    }
    fn GetMaximumFrameLatency(&self) -> Result<u32> {
        Ok(1)
    }
    /// There is always room for one more: nobody shows the one before.
    fn GetFrameLatencyWaitableObject(&self) -> HANDLE {
        // SAFETY: an event without a name that is always on; whoever asks closes it.
        unsafe { CreateEventW(None, true, true, None) }.unwrap_or_default()
    }
    fn SetMatrixTransform(&self, _: *const DXGI_MATRIX_3X2_F) -> Result<()> {
        no()
    }
    fn GetMatrixTransform(&self, _: *mut DXGI_MATRIX_3X2_F) -> Result<()> {
        no()
    }
}

#[allow(non_snake_case, reason = "the names of the system")]
impl IDXGIDeviceSubObject_Impl for Nowhere_Impl {
    fn GetDevice(&self, kind: *const GUID, out: *mut *mut c_void) -> Result<()> {
        // SAFETY: what we were called with, as it came.
        unsafe { self.device.query(kind, out) }.ok()
    }
}

#[allow(non_snake_case, reason = "the names of the system")]
impl IDXGIObject_Impl for Nowhere_Impl {
    fn SetPrivateData(&self, _: *const GUID, _: u32, _: *const c_void) -> Result<()> {
        no()
    }
    fn SetPrivateDataInterface(&self, _: *const GUID, _: Ref<IUnknown>) -> Result<()> {
        no()
    }
    fn GetPrivateData(&self, _: *const GUID, _: *mut u32, _: *mut c_void) -> Result<()> {
        no()
    }
    fn GetParent(&self, _: *const GUID, _: *mut *mut c_void) -> Result<()> {
        no()
    }
}
