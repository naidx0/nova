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

/// PROBE: on which desktop the browser stands, and how high it does.
fn looks() {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::*;
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    use windows::Win32::System::StationsAndDesktops::*;
    use windows::Win32::System::Threading::*;
    // SAFETY: only looks, each value has the size that its call asks for.
    unsafe fn high(pid: u32) -> Option<u32> {
        unsafe {
            let it = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut token = HANDLE::default();
            OpenProcessToken(it, TOKEN_QUERY, &mut token).ok()?;
            let (mut room, mut long) = ([0u64; 16], 0);
            GetTokenInformation(token, TokenIntegrityLevel, Some(room.as_mut_ptr().cast()), 128, &mut long).ok()?;
            let sid = (*room.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
            let level = *GetSidSubAuthority(sid, u32::from(*GetSidSubAuthorityCount(sid)) - 1);
            let _ = (CloseHandle(token), CloseHandle(it));
            Some(level)
        }
    }
    // SAFETY: as above.
    unsafe fn place(thread: u32) -> String {
        unsafe {
            let Ok(desk) = GetThreadDesktop(thread) else { return "none".into() };
            let mut name = [0u16; 100];
            let said = GetUserObjectInformationW(HANDLE(desk.0), UOI_NAME, Some(name.as_mut_ptr().cast()), 200, None);
            format!("{said:?} {}", String::from_utf16_lossy(&name).trim_end_matches(char::from(0)))
        }
    }
    std::thread::spawn(|| {
        let mut seen = std::collections::HashSet::new();
        let mut names = std::collections::HashMap::new();
        let from = std::time::Instant::now();
        // SAFETY: as above.
        unsafe {
            eprintln!("PROBE own {:x?} on {}", high(std::process::id()), place(GetCurrentThreadId()));
            while from.elapsed().as_secs() < 8 {
                let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS | TH32CS_SNAPTHREAD, 0) else { return };
                let mut it = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
                let mut more = Process32FirstW(all, &mut it).is_ok();
                while more {
                    let name = String::from_utf16_lossy(&it.szExeFile);
                    let name = name.split(char::from(0)).next().unwrap_or("").to_owned();
                    names.insert(it.th32ProcessID, name.clone());
                    if name.starts_with("msedgewebview2") && seen.insert(it.th32ProcessID) {
                        std::thread::sleep(std::time::Duration::from_millis(100));
                        let mut on = std::collections::BTreeSet::new();
                        let mut thread = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
                        let mut next = Thread32First(all, &mut thread).is_ok();
                        while next {
                            if thread.th32OwnerProcessID == it.th32ProcessID {
                                on.insert(place(thread.th32ThreadID));
                            }
                            next = Thread32Next(all, &mut thread).is_ok();
                        }
                        eprintln!("PROBE browser {} of {} {:?} (own {}) level {:x?} on {on:?}", it.th32ProcessID, it.th32ParentProcessID, names.get(&it.th32ParentProcessID), std::process::id(), high(it.th32ProcessID));
                    }
                    more = Process32NextW(all, &mut it).is_ok();
                }
                let _ = CloseHandle(all);
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
    });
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
        looks();
        let keep: Rc<RefCell<Option<ICoreWebView2Controller>>> = Rc::default();
        opens(it, how.log.clone(), &[""], keep.clone());
        turn(it);
        if let Some(controller) = keep.take() {
            let _ = controller.Close();
        }
    }
}
