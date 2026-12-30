//! A browser in a window, the same engine and kind of window as Electron has.

use std::cell::RefCell;
use std::rc::Rc;

use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, PWSTR};

use crate::common::{How, hang, log, turn, window};

unsafe extern "system" fn hears(it: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Windows calls this with a live window of this thread.
    unsafe {
        match message {
            WM_APP => hang(w.0, false),
            WM_ACTIVATE => log(if w.0 & 0xffff == 0 { "inactive" } else { "active" }),
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(it, message, w, l),
        }
    }
    LRESULT(0)
}

/// PROBE: `more` are switches for the browser; when it gives no page, once more with the next ones.
unsafe fn opens(it: HWND, folder: std::path::PathBuf, tries: &'static [&'static str], kept: Rc<RefCell<Option<ICoreWebView2Controller>>>) {
    let Some((switches, next)) = tries.split_first() else { return };
    let from = std::time::Instant::now();
    // SAFETY: the thread of the window.
    unsafe {
        let options = CoreWebView2EnvironmentOptions::default();
        options.set_additional_browser_arguments((*switches).to_owned());
        let options: ICoreWebView2EnvironmentOptions = options.into();
        let own = HSTRING::from(folder.with_extension(format!("browser{}", next.len())).as_os_str());
        let made = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |why, engine| {
            eprintln!("PROBE [{switches}] engine {why:?} {} after {:?}", engine.is_some(), from.elapsed());
            let made = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |why, controller| {
                eprintln!(
                    "PROBE [{switches}] controller {why:?} {} after {:?}, window {}",
                    controller.is_some(),
                    from.elapsed(),
                    IsWindow(Some(it)).as_bool()
                );
                let Some(controller) = controller else {
                    opens(it, folder, next, kept);
                    return Ok(());
                };
                let mut room = RECT::default();
                GetClientRect(it, &mut room)?;
                controller.SetBounds(room)?;
                let page = controller.CoreWebView2()?;
                let mut token = 0;
                page.add_WebMessageReceived(
                    &WebMessageReceivedEventHandler::create(Box::new(|_, message| {
                        let mut words = PWSTR::null();
                        if let Some(message) = message {
                            message.TryGetWebMessageAsString(&mut words)?;
                            log(&words.to_string().unwrap_or_default());
                            CoTaskMemFree(Some(words.0.cast()));
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;
                page.NavigateToString(&HSTRING::from(include_str!("page.html")))?;
                *kept.borrow_mut() = Some(controller);
                Ok(())
            }));
            engine.ok_or_else(windows::core::Error::empty)?.CreateCoreWebView2Controller(it, &made)
        }));
        CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &own, &options, &made).expect("a browser");
    }
}

pub fn run(how: How) {
    let class = HSTRING::from("nova-specimen-page");
    // SAFETY: one thread makes, uses and drops everything here.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(hears),
            lpszClassName: PCWSTR(class.as_ptr()),
            ..Default::default()
        });
        let it = window(&how, &class, WS_OVERLAPPEDWINDOW, None);
        let _ = ShowWindow(it, SW_SHOWNOACTIVATE);
        eprintln!("PROBE elevated {}", windows::Win32::UI::Shell::IsUserAnAdmin().as_bool());
        let keep: Rc<RefCell<Option<ICoreWebView2Controller>>> = Rc::default();
        opens(it, how.log.clone(), &["", "--do-not-de-elevate", ""], keep.clone());
        turn(it);
        if let Some(controller) = keep.take() {
            let _ = controller.Close();
        }
    }
}
