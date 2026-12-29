//! The question this answers: can a page lie below the window's own picture? A plain window with two layers, the page
//! below and a see-through sheet above, both on one DirectComposition device. Run it, look, close it.

use std::cell::RefCell;
use std::rc::Rc;

use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Interface, PCWSTR, Result, w};

const PAGE: &str = "<body style='margin:0;background:#fff;font:28px sans-serif'><h1>The page</h1>\
<div style='height:3000px;background:repeating-linear-gradient(#e33 0 40px,#3a3 40px 80px,#33e 80px 120px)'>";

pub fn main() -> Result<()> {
    // SAFETY: one thread makes, uses and drops everything here.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: GetModuleHandleW(None)?.into(),
            lpszClassName: w!("nova-pages-under"),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&class);
        let window = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE,
            class.lpszClassName,
            w!("under"),
            WS_OVERLAPPEDWINDOW,
            100,
            100,
            900,
            700,
            None,
            None,
            None,
            None,
        )?;

        let mut gpu = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut gpu),
            None,
            None,
        )?;
        let gpu = gpu.ok_or_else(windows::core::Error::empty)?;
        let device: IDCompositionDevice = DCompositionCreateDevice(&gpu.cast::<IDXGIDevice>()?)?;
        let target = device.CreateTargetForHwnd(window, true)?;
        let (root, page, sheet) = (device.CreateVisual()?, device.CreateVisual()?, device.CreateVisual()?);
        root.AddVisual(&page, true, None)?;
        root.AddVisual(&sheet, true, &page)?;
        page.SetOffsetX2(60.0)?;
        page.SetOffsetY2(40.0)?;
        sheet.SetOffsetX2(200.0)?;
        sheet.SetOffsetY2(150.0)?;
        sheet.SetContent(&grey(&gpu, &device)?)?;
        target.SetRoot(&root)?;
        device.Commit()?;

        let held = Rc::new(RefCell::new(None));
        let (keep, visual) = (held.clone(), page.clone());
        let folder = HSTRING::from(std::env::temp_dir().join("nova-pages-under").as_os_str());
        CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            &folder,
            None,
            &CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |result, engine| {
                result?;
                let engine: ICoreWebView2Environment3 = engine.ok_or_else(windows::core::Error::empty)?.cast()?;
                engine.CreateCoreWebView2CompositionController(
                    window,
                    &CreateCoreWebView2CompositionControllerCompletedHandler::create(Box::new(move |result, by| {
                        result?;
                        let by = by.ok_or_else(windows::core::Error::empty)?;
                        by.SetRootVisualTarget(&visual)?;
                        let controller: ICoreWebView2Controller = by.cast()?;
                        controller.SetBounds(RECT { left: 0, top: 0, right: 700, bottom: 500 })?;
                        controller.CoreWebView2()?.NavigateToString(&HSTRING::from(PAGE))?;
                        device.Commit()?;
                        *keep.borrow_mut() = Some((controller, device, target));
                        Ok(())
                    })),
                )
            })),
        )?;
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        held.take();
    }
    Ok(())
}

/// Half black, as our sheets are.
unsafe fn grey(gpu: &ID3D11Device, device: &IDCompositionDevice) -> Result<IDCompositionSurface> {
    // SAFETY: called from the one thread, with live devices.
    unsafe {
        let surface = device.CreateSurface(300, 200, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED)?;
        let mut at = POINT::default();
        let texture: ID3D11Texture2D = surface.BeginDraw(None, &mut at)?;
        let mut view = None;
        gpu.CreateRenderTargetView(&texture, None, Some(&mut view))?;
        let room = RECT { left: at.x, top: at.y, right: at.x + 300, bottom: at.y + 200 };
        let draw: ID3D11DeviceContext1 = gpu.GetImmediateContext()?.cast()?;
        draw.ClearView(&view.ok_or_else(windows::core::Error::empty)?, &[0.04, 0.04, 0.04, 0.55], Some(&[room]));
        surface.EndDraw()?;
        Ok(surface)
    }
}

unsafe extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Windows calls this with a live window.
    unsafe {
        if message == WM_DESTROY {
            PostQuitMessage(0);
        }
        DefWindowProcW(window, message, w, l)
    }
}
