//! A window that paints everything by itself, as a game or an old drawing program does. It has no tree.

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

use crate::common::{How, hang, live, log, window};

unsafe extern "system" fn hears(it: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let at = || (i32::from(l.0 as i16), i32::from((l.0 >> 16) as i16));
    // SAFETY: Windows calls this with a live window of this thread.
    unsafe {
        match message {
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let canvas = BeginPaint(it, &mut paint);
                let mut room = RECT::default();
                let _ = GetClientRect(it, &mut room);
                for (n, color) in [0x00_60_20, 0x20_90_40, 0x30_c0_70].into_iter().enumerate() {
                    let brush = CreateSolidBrush(COLORREF(color));
                    let third = room.right / 3;
                    let part = RECT { left: third * n as i32, right: third * (n as i32 + 1) + 2, ..room };
                    FillRect(canvas, &part, brush);
                    let _ = DeleteObject(brush.into());
                }
                let _ = EndPaint(it, &paint);
            }
            WM_LBUTTONDOWN => log(&format!("down {} {}", at().0, at().1)),
            WM_LBUTTONUP => log(&format!("up {} {}", at().0, at().1)),
            WM_MOUSEWHEEL => log("wheel"),
            // Else no window is larger than the screens of this computer.
            WM_GETMINMAXINFO => {
                // SAFETY: Windows hands over its own numbers, which live until this returns.
                let most = &mut *(l.0 as *mut MINMAXINFO);
                most.ptMaxTrackSize = POINT { x: 8_000, y: 8_000 };
            }
            WM_CHAR => log(&format!("letter {}", w.0)),
            WM_APP => hang(w.0, false),
            WM_CLOSE => {
                let _ = DestroyWindow(it);
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(it, message, w, l),
        }
    }
    LRESULT(0)
}

pub fn run(how: How) {
    let class = HSTRING::from("nova-specimen-bare");
    // SAFETY: registers a class whose name lives on.
    unsafe {
        let _ = w!("");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(hears),
            lpszClassName: windows::core::PCWSTR(class.as_ptr()),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        });
    }
    live(window(&how, &class, WS_OVERLAPPEDWINDOW, None));
}
