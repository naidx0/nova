//! The Windows screen: xcap for windows and their pictures (PrintWindow over GDI, no capture border), the exe's version
//! information for the grant key, SendInput for the pointer and keys (foreground only, as Codex's Windows mode), and UI
//! Automation for named controls and the password-field check. No new input crate: SendInput is in the `windows` crate the
//! app already links (enigo 0.6 would bring a second `windows` 0.61).
use super::*;
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, POINT};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSEEVENTF_ABSOLUTE,
    MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
    MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetCursorPos, GetForegroundWindow, GetSystemMetrics, IsIconic,
    SetForegroundWindow, ShowWindow, WindowFromPoint, GA_ROOT, SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_RESTORE,
};

#[derive(Default)]
pub struct WinScreen {
    /// Version information by exe path: (exe name, publisher, product).
    info: Mutex<HashMap<String, (String, String, String)>>,
}

fn hwnd(id: u64) -> HWND {
    HWND(id as usize as *mut _)
}

fn exe_path(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let r = QueryFullProcessImageNameW(
            h,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut n,
        );
        let _ = CloseHandle(h);
        r.ok()?;
        Some(String::from_utf16_lossy(&buf[..n as usize]))
    }
}

/// CompanyName and ProductName of an exe (empty when it has no version information).
fn version_info(path: &str) -> (String, String) {
    let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let p = PCWSTR(wide.as_ptr());
        let size = GetFileVersionInfoSizeW(p, None);
        if size == 0 {
            return Default::default();
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(p, None, size, data.as_mut_ptr().cast()).is_err() {
            return Default::default();
        }
        let query = |sub: &str| -> Option<(*mut core::ffi::c_void, u32)> {
            let q: Vec<u16> = sub.encode_utf16().chain(Some(0)).collect();
            let mut ptr = std::ptr::null_mut();
            let mut len = 0u32;
            VerQueryValueW(data.as_ptr().cast(), PCWSTR(q.as_ptr()), &mut ptr, &mut len)
                .as_bool()
                .then_some((ptr, len))
        };
        let Some((tp, tl)) = query("\\VarFileInfo\\Translation") else {
            return Default::default();
        };
        let langs = std::slice::from_raw_parts(tp as *const u16, (tl / 2) as usize);
        let mut pairs: Vec<(u16, u16)> = langs
            .chunks(2)
            .filter(|c| c.len() == 2)
            .map(|c| (c[0], c[1]))
            .collect();
        // English (US) Unicode as a last try, which many exes use without a translation table.
        pairs.push((0x0409, 0x04B0));
        let read = |key: &str| -> String {
            for (l, c) in &pairs {
                if let Some((sp, sl)) = query(&format!("\\StringFileInfo\\{l:04x}{c:04x}\\{key}")) {
                    if sl > 0 {
                        let s = std::slice::from_raw_parts(sp as *const u16, sl as usize);
                        let s = String::from_utf16_lossy(s);
                        let s = s.trim_end_matches('\0').trim();
                        if !s.is_empty() {
                            return s.to_string();
                        }
                    }
                }
            }
            String::new()
        };
        (read("CompanyName"), read("ProductName"))
    }
}

/// A virtual-key that needs the extended flag (the arrows and the block above them).
fn extended(vk: u16) -> bool {
    matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5B | 0x5C)
}

fn key(vk: u16, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    if extended(vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn unicode(unit: u16, up: bool) -> INPUT {
    let mut flags = KEYEVENTF_UNICODE;
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: unit,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn mouse(flags: MOUSE_EVENT_FLAGS, dx: i32, dy: i32, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data as u32,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// An absolute move to a physical screen point, over the whole virtual desktop.
fn move_to(x: i32, y: i32) -> INPUT {
    let (vx, vy, vw, vh) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN).max(2),
            GetSystemMetrics(SM_CYVIRTUALSCREEN).max(2),
        )
    };
    let nx = (((x - vx) as i64 * 65535) / (vw - 1) as i64) as i32;
    let ny = (((y - vy) as i64 * 65535) / (vh - 1) as i64) as i32;
    mouse(
        MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        nx,
        ny,
        0,
    )
}

fn send_all(inputs: &[INPUT]) -> Result<(), String> {
    if inputs.is_empty() {
        return Ok(());
    }
    let n = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    if n as usize != inputs.len() {
        return Err(format!(
            "Windows took {n} of {} inputs (another window may be blocking input)",
            inputs.len()
        ));
    }
    Ok(())
}

fn buttons(b: Button) -> (MOUSE_EVENT_FLAGS, MOUSE_EVENT_FLAGS) {
    match b {
        Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
    }
}

fn automation() -> Result<uiautomation::UIAutomation, String> {
    uiautomation::UIAutomation::new()
        .or_else(|_| uiautomation::UIAutomation::new_direct())
        .map_err(|e| e.to_string())
}

impl WinScreen {
    fn describe(&self, pid: u32) -> (String, String, String) {
        let Some(path) = exe_path(pid) else {
            return Default::default();
        };
        if let Some(v) = self.info.lock().unwrap().get(&path) {
            return v.clone();
        }
        let name = std::path::Path::new(&path)
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let (publisher, product) = version_info(&path);
        let v = (name, publisher, product);
        self.info.lock().unwrap().insert(path, v.clone());
        v
    }
}

impl Screen for WinScreen {
    /// Locked (or a secure desktop) when the input desktop is not the person's "Default" one. Anything it
    /// cannot read answers locked: input sent then goes to the sign-in screen or nowhere.
    fn locked(&self) -> bool {
        use windows::Win32::Foundation::GENERIC_READ;
        use windows::Win32::System::StationsAndDesktops::{
            CloseDesktop, GetUserObjectInformationW, OpenInputDesktop, DESKTOP_ACCESS_FLAGS,
            UOI_NAME,
        };
        unsafe {
            let Ok(desk) = OpenInputDesktop(
                Default::default(),
                false,
                DESKTOP_ACCESS_FLAGS(GENERIC_READ.0),
            ) else {
                return true;
            };
            let mut name = [0u16; 64];
            let mut need = 0u32;
            let ok = GetUserObjectInformationW(
                HANDLE(desk.0),
                UOI_NAME,
                Some(name.as_mut_ptr().cast()),
                (name.len() * 2) as u32,
                Some(&mut need),
            );
            let _ = CloseDesktop(desk);
            if ok.is_err() {
                return true;
            }
            let n = (need as usize / 2).saturating_sub(1).min(name.len());
            String::from_utf16_lossy(&name[..n]) != "Default"
        }
    }

    fn windows(&self) -> Result<Vec<Win>, String> {
        let mut out = vec![];
        for w in xcap::Window::all().map_err(|e| e.to_string())? {
            let (Ok(id), Ok(pid)) = (w.id(), w.pid()) else {
                continue;
            };
            let (wd, ht) = (w.width().unwrap_or(0), w.height().unwrap_or(0));
            if wd == 0 || ht == 0 {
                continue;
            }
            let (exe, publisher, product) = self.describe(pid);
            out.push(Win {
                id: id as u64,
                pid,
                exe,
                publisher,
                product,
                title: w.title().unwrap_or_default(),
                x: w.x().unwrap_or(0),
                y: w.y().unwrap_or(0),
                w: wd,
                h: ht,
                minimized: w.is_minimized().unwrap_or(false),
            });
        }
        Ok(out)
    }

    fn capture(&self, target: &Win) -> Result<Frame, String> {
        let w = xcap::Window::all()
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|w| w.id().ok() == Some(target.id as u32))
            .ok_or("That window closed")?;
        if w.is_minimized().unwrap_or(false) {
            return Err(format!(
                "{} is minimised: bring it forward with focus_window first",
                target.app()
            ));
        }
        let img = w.capture_image().map_err(|e| e.to_string())?;
        let (fw, fh) = img.dimensions();
        Ok(Frame {
            rgba: img.into_raw(),
            w: fw,
            h: fh,
        })
    }

    fn focus(&self, w: &Win) -> Result<(), String> {
        let h = hwnd(w.id);
        unsafe {
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            if GetForegroundWindow() == h {
                return Ok(());
            }
            if !SetForegroundWindow(h).as_bool() || GetForegroundWindow() != h {
                // Windows lets the process that sent the last input set the foreground: a lone Alt up is that input and
                // types nothing.
                let _ = send_all(&[key(0x12, true)]);
                let _ = SetForegroundWindow(h);
            }
        }
        std::thread::sleep(Duration::from_millis(60));
        Ok(())
    }

    fn hit(&self, x: i32, y: i32) -> Option<u64> {
        unsafe {
            let h = WindowFromPoint(POINT { x, y });
            if h.0.is_null() {
                return None;
            }
            let root = GetAncestor(h, GA_ROOT);
            Some(if root.0.is_null() {
                h.0 as u64
            } else {
                root.0 as u64
            })
        }
    }

    fn foreground(&self) -> Option<u64> {
        let h = unsafe { GetForegroundWindow() };
        (!h.0.is_null()).then_some(h.0 as u64)
    }

    fn cursor(&self) -> Option<(i32, i32)> {
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p) }.ok()?;
        Some((p.x, p.y))
    }

    fn send(&self, input: &Input) -> Result<(), String> {
        match input {
            Input::Click {
                x,
                y,
                button,
                count,
                mods,
            } => {
                let (down, up) = buttons(*button);
                let mut v = vec![move_to(*x, *y)];
                v.extend(mods.iter().map(|k| key(*k, false)));
                for _ in 0..(*count).max(1) {
                    v.push(mouse(down, 0, 0, 0));
                    v.push(mouse(up, 0, 0, 0));
                }
                v.extend(mods.iter().rev().map(|k| key(*k, true)));
                send_all(&v)
            }
            Input::Move { x, y } => send_all(&[move_to(*x, *y)]),
            Input::Drag { from, to } => {
                send_all(&[
                    move_to(from.0, from.1),
                    mouse(MOUSEEVENTF_LEFTDOWN, 0, 0, 0),
                ])?;
                // A few steps so apps that track the drag see it move.
                for i in 1..=8 {
                    let t = i as f64 / 8.0;
                    let x = from.0 + ((to.0 - from.0) as f64 * t) as i32;
                    let y = from.1 + ((to.1 - from.1) as f64 * t) as i32;
                    send_all(&[move_to(x, y)])?;
                    std::thread::sleep(Duration::from_millis(12));
                }
                send_all(&[mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0)])
            }
            Input::Scroll { x, y, dx, dy } => {
                let mut v = vec![move_to(*x, *y)];
                if *dy != 0 {
                    // Positive wheel data scrolls up.
                    v.push(mouse(MOUSEEVENTF_WHEEL, 0, 0, -dy * 120));
                }
                if *dx != 0 {
                    v.push(mouse(MOUSEEVENTF_HWHEEL, 0, 0, dx * 120));
                }
                send_all(&v)
            }
            Input::Text(t) => {
                let mut v = vec![];
                for ch in t.chars() {
                    if ch == '\n' {
                        v.push(key(0x0D, false));
                        v.push(key(0x0D, true));
                        continue;
                    }
                    if ch == '\r' {
                        continue;
                    }
                    let mut b = [0u16; 2];
                    for u in ch.encode_utf16(&mut b) {
                        v.push(unicode(*u, false));
                        v.push(unicode(*u, true));
                    }
                }
                send_all(&v)
            }
            Input::Keys { combo, repeat } => {
                for _ in 0..*repeat {
                    let mut v: Vec<INPUT> = combo.iter().map(|k| key(*k, false)).collect();
                    v.extend(combo.iter().rev().map(|k| key(*k, true)));
                    send_all(&v)?;
                }
                Ok(())
            }
            Input::Hold { combo, ms } => {
                send_all(&combo.iter().map(|k| key(*k, false)).collect::<Vec<_>>())?;
                std::thread::sleep(Duration::from_millis(*ms));
                send_all(
                    &combo
                        .iter()
                        .rev()
                        .map(|k| key(*k, true))
                        .collect::<Vec<_>>(),
                )
            }
        }
    }

    /// Elevated and this process is not: UIPI would drop the input. A process we cannot open is judged elevated.
    fn elevated(&self, w: &Win) -> bool {
        fn is_elevated(h: HANDLE) -> Option<bool> {
            unsafe {
                let mut tok = HANDLE::default();
                OpenProcessToken(h, TOKEN_QUERY, &mut tok).ok()?;
                let mut e = TOKEN_ELEVATION::default();
                let mut n = 0u32;
                let r = GetTokenInformation(
                    tok,
                    TokenElevation,
                    Some(&mut e as *mut _ as *mut _),
                    std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                    &mut n,
                );
                let _ = CloseHandle(tok);
                r.ok()?;
                Some(e.TokenIsElevated != 0)
            }
        }
        if is_elevated(unsafe { GetCurrentProcess() }) == Some(true) {
            return false;
        }
        unsafe {
            match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, w.pid) {
                Ok(h) => {
                    let r = is_elevated(h);
                    let _ = CloseHandle(h);
                    r.unwrap_or(true)
                }
                Err(_) => true,
            }
        }
    }

    fn elements(&self, w: &Win) -> Result<Vec<Element>, String> {
        let a = automation()?;
        let root = a
            .element_from_handle(uiautomation::types::Handle::from(w.id as isize))
            .map_err(|e| e.to_string())?;
        let all = root
            .find_all(
                uiautomation::types::TreeScope::Descendants,
                &a.create_true_condition().map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        Ok(all
            .iter()
            .take(2000)
            .filter(|e| !e.is_offscreen().unwrap_or(true))
            .filter_map(|e| {
                let r = e.get_bounding_rectangle().ok()?;
                Some(Element {
                    name: e.get_name().unwrap_or_default(),
                    role: e.get_localized_control_type().unwrap_or_default(),
                    x: r.get_left(),
                    y: r.get_top(),
                    w: r.get_width(),
                    h: r.get_height(),
                    enabled: e.is_enabled().unwrap_or(false),
                })
            })
            .collect())
    }

    fn focused_is_password(&self) -> bool {
        // Unknown counts as a password field: never type into what cannot be checked.
        automation()
            .and_then(|a| a.get_focused_element().map_err(|e| e.to_string()))
            .and_then(|e| e.is_password().map_err(|e| e.to_string()))
            .unwrap_or(true)
    }
}

/// The OS layer against a window the test makes in a child process (xcap, like the product, never lists this process's
/// own windows): it is listed with its exe, captured with its painted colour, brought forward, hit at a known point, and
/// receives the click and the text sent to it. Drives the real pointer and keyboard, so it runs only when asked:
/// `SEQ_CU_REAL=1 cargo test -p sequence-next --lib computer::win`.
#[cfg(test)]
mod real {
    use super::*;
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, CreateSolidBrush, EndPaint, FillRect, PAINTSTRUCT,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::*;

    const TITLE: &str = "Sequence computer-use test window";

    fn log(line: &str) {
        if let Some(p) = std::env::var_os("SEQ_CU_LOG") {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(p)
            {
                let _ = writeln!(f, "{line}");
            }
        }
    }

    unsafe extern "system" fn proc_(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match m {
            WM_LBUTTONDOWN => {
                log(&format!(
                    "click {} {}",
                    (l.0 & 0xFFFF) as i16,
                    ((l.0 >> 16) & 0xFFFF) as i16
                ));
                LRESULT(0)
            }
            WM_CHAR => {
                if let Some(c) = char::from_u32(w.0 as u32) {
                    log(&format!("char {c}"));
                }
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                // Pure red (COLORREF is 0x00BBGGRR).
                FillRect(
                    dc,
                    &ps.rcPaint,
                    CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x0000FF)),
                );
                let _ = EndPaint(h, &ps);
                LRESULT(0)
            }
            WM_TIMER | WM_CLOSE => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(h, m, w, l),
        }
    }

    /// The child: a topmost red window for 20 s at most. Does nothing unless the parent test started it.
    #[test]
    fn cu_test_window_child() {
        if std::env::var_os("SEQ_CU_LOG").is_none() {
            return;
        }
        unsafe {
            let inst = GetModuleHandleW(None).unwrap();
            let class = windows::core::w!("SeqComputerTest");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc_),
                hInstance: inst.into(),
                lpszClassName: class,
                ..Default::default()
            };
            RegisterClassW(&wc);
            let title: Vec<u16> = TITLE.encode_utf16().chain(Some(0)).collect();
            let h = CreateWindowExW(
                WS_EX_TOPMOST,
                class,
                PCWSTR(title.as_ptr()),
                WS_POPUP | WS_VISIBLE,
                200,
                200,
                400,
                300,
                None,
                None,
                Some(inst.into()),
                None,
            )
            .unwrap();
            SetTimer(Some(h), 1, 20_000, None);
            log("ready");
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    #[test]
    fn the_os_layer_sees_and_drives_only_a_window_the_test_made() {
        // Opt-in (it moves the real pointer): a plain `cargo test` returns here, like the child below does without its log.
        if std::env::var_os("SEQ_CU_REAL").is_none() {
            return;
        }
        let logf = std::env::temp_dir().join(format!("seq-cu-real-{}.log", std::process::id()));
        let _ = std::fs::remove_file(&logf);
        let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
        cmd.args([
            "--exact",
            "computer::win::real::cu_test_window_child",
            "--nocapture",
        ])
        .env("SEQ_CU_LOG", &logf);
        sequence_core::process::hide_console(&mut cmd);
        let mut child = cmd.spawn().unwrap();
        let read = || std::fs::read_to_string(&logf).unwrap_or_default();
        let s = WinScreen::default();
        let mut found = None;
        for _ in 0..100 {
            if read().contains("ready") {
                found = s.windows().unwrap().into_iter().find(|w| w.title == TITLE);
                if found.is_some() {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let w = found.expect("the test window is listed");
        let r = (|| {
            assert_eq!((w.w, w.h), (400, 300));
            assert_eq!(w.pid, child.id());
            assert!(w.exe.to_lowercase().ends_with(".exe"), "{}", w.exe);
            std::thread::sleep(Duration::from_millis(200));
            let f = s.capture(&w).unwrap();
            assert_eq!((f.w, f.h), (400, 300));
            let mid = ((150 * f.w + 200) * 4) as usize;
            assert_eq!(&f.rgba[mid..mid + 3], &[255, 0, 0], "captured its red");
            s.focus(&w).unwrap();
            let (cx, cy) = (w.x + 120, w.y + 150);
            assert_eq!(s.hit(cx, cy), Some(w.id), "that point is the test window");
            // Negative control: a point outside it is not.
            assert_ne!(s.hit(w.x - 50, w.y - 50), Some(w.id));
            let before = s.cursor();
            s.send(&Input::Click {
                x: cx,
                y: cy,
                button: Button::Left,
                count: 1,
                mods: vec![],
            })
            .unwrap();
            std::thread::sleep(Duration::from_millis(300));
            assert!(read().contains("click 120 150"), "{}", read());
            assert_eq!(s.foreground(), Some(w.id));
            s.send(&Input::Text("hi!".into())).unwrap();
            std::thread::sleep(Duration::from_millis(300));
            let typed: String = read()
                .lines()
                .filter_map(|l| l.strip_prefix("char "))
                .collect();
            // Contains, not equals: a person typing on this machine meanwhile lands in the front window too (seen once).
            assert!(typed.contains("hi!"), "{typed}");
            assert!(!s.elevated(&w));
            if let Some((x, y)) = before {
                let _ = s.send(&Input::Move { x, y });
            }
        })
        .pipe();
        unsafe {
            let _ = PostMessageW(Some(hwnd(w.id)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        let _ = child.wait();
        let _ = std::fs::remove_file(&logf);
        r.unwrap();
    }

    trait Pipe {
        fn pipe(self) -> std::thread::Result<()>;
    }
    impl<F: FnOnce()> Pipe for F {
        fn pipe(self) -> std::thread::Result<()> {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(self))
        }
    }
}
