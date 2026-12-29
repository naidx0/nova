//! A picture of the lent window alone, also when others lie over it or a part of it is outside the screen.

use std::iter::once;

use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, IsWindowVisible, PW_RENDERFULLCONTENT};
use windows::core::BOOL;

use super::paint::Sheet;
use super::{frame, list};
use crate::Room;
use crate::canvas::Canvas;
use crate::line::{Line, Step};
use crate::reach::{Part, Picture};

/// Windows asks a program to paint only what lies on a screen. Screens of two heights leave holes beside them, too.
fn is_all_on_screens(room: Room) -> bool {
    unsafe extern "system" fn one(_: HMONITOR, _: HDC, at: *mut RECT, found: LPARAM) -> BOOL {
        // SAFETY: the place of this screen, and the two that live until the call below returns.
        let (at, found) = unsafe { (*at, &mut *(found.0 as *mut (Room, i64))) };
        found.1 += found.0.cut(at.into()).area();
        true.into()
    }
    let mut found = (room, 0);
    // SAFETY: `found` lives until this returns.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(one), LPARAM(&raw mut found as isize)) };
    found.1 >= room.area()
}

/// What a window draws of itself. From `win32/capture.rs` of Oh My Pi (MIT, see THIRD-PARTY.md), shortened.
fn drawn(it: HWND) -> Option<(Canvas, Room)> {
    let room = list::plain_room(it);
    let (wide, high) = (room.wide(), room.high());
    if !(1..=16_384).contains(&wide) || !(1..=16_384).contains(&high) {
        return None;
    }
    let mut sheet = Sheet::new((wide, high)).ok()?;
    let canvas = sheet.canvas;
    let mut taken = || Canvas { wide, high, dots: sheet.dots().to_vec() };
    // SAFETY: draws on the sheet, which lives until the end of this.
    unsafe {
        // Asked this way it paints all of itself, and then all of it is there for the second question, which also brings
        // what the graphics card drew.
        if !is_all_on_screens(room) {
            let _ = PrintWindow(it, canvas, PRINT_WINDOW_FLAGS(0));
        }
        if !PrintWindow(it, canvas, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)).as_bool() {
            return None;
        }
        let first = taken();
        // A window that Windows makes larger is kept in its own size, so what it keeps cannot be laid beside the picture.
        if f64::from(GetDpiForWindow(it)) != frame::screen(it).scale * 96.0 {
            return Some((first, room));
        }
        // Asked for a picture the program paints anew, and Windows takes it before the last strokes have come. A moment
        // later they are in what it keeps of the window.
        let own = GetWindowDC(Some(it));
        let late = BitBlt(canvas, 0, 0, wide, high, Some(own), 0, 0, SRCCOPY).is_ok();
        ReleaseDC(Some(it), own);
        Some((if late { first.with(&taken(), &parts(it, room)) } else { first }, room))
    }
}

/// The window without its frame, which Windows draws, and each window that lies in it, from the outer to the inner.
fn parts(it: HWND, corner: Room) -> Vec<Room> {
    let (mut r, mut at) = (RECT::default(), POINT::default());
    // SAFETY: questions about windows that may be gone.
    unsafe {
        let _ = GetClientRect(it, &mut r);
        let _ = ClientToScreen(it, &mut at);
        let shown =
            list::inside(Some(it)).into_iter().filter(|it| IsWindowVisible(*it).as_bool()).map(list::plain_room);
        let all = once(Room::from(r).moved(at.x, at.y)).chain(shown);
        all.map(|room| room.moved(-corner.left, -corner.top)).collect()
    }
}

/// Passwords are looked for before and after: a field that came or moved meanwhile is black in both places.
pub fn take(root: HWND, line: &Line, look: impl Fn() -> Step<Vec<Part>>, only: Option<Room>) -> Step<Picture> {
    if list::is_small(root) {
        return Err("The window is folded away. The person has to open it for a picture; its words can be read.".into());
    }
    let secrets = || -> Step<Vec<Room>> {
        let parts = look()?;
        // Where fields for passwords are, also by what the old controls say of themselves.
        let old =
            list::family(root).into_iter().flat_map(|it| list::inside(Some(it))).filter(|it| list::is_password(*it));
        Ok(parts.iter().filter(|p| p.hidden).map(|p| p.room).chain(old.map(list::plain_room)).collect())
    };
    let mut black = secrets()?;
    line.go()?;
    let (mut canvas, corner) = drawn(root).ok_or("The window could not be drawn.")?;
    // The front one last.
    for it in list::family(root).iter().skip(1).rev() {
        if let Some((over, at)) = drawn(*it) {
            canvas.lay(&over, at.left - corner.left, at.top - corner.top);
        }
    }
    if canvas.is_empty() {
        return Err("The window does not let itself be pictured.".into());
    }
    black.extend(secrets()?);
    let moved = |room: Room| room.moved(-corner.left, -corner.top);
    black.into_iter().for_each(|room| canvas.fill(moved(room)));
    // Without the shadow that Windows counts as a part of the window.
    let whole = list::room(root);
    canvas.part(moved(whole)).taken(whole, only, 1.0)
}
