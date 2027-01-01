//! The controls that Windows has always had. They get their own messages: the accessibility interface would bring their
//! window to the front for a press or a word, the messages do not.
//!
//! What a control tells its window is posted, not sent. A window that is told by a waiting stranger may not open a
//! dialog or ask another program, and would keep that stranger waiting.

use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PWSTR;

use crate::line::{Line, No, Step};
use crate::reach::Press;
use crate::words::{even, none_of, pick};

/// How long a control may take for an answer.
const ANSWERS: u32 = 2000;

fn send(to: HWND, message: u32, w: usize, l: isize) -> Step<isize> {
    let mut answer = 0;
    // SAFETY: Windows carries the text of these messages into the other program and back; it lives until this returns.
    let sent = unsafe {
        SendMessageTimeoutW(to, message, WPARAM(w), LPARAM(l), SMTO_ABORTIFHUNG, ANSWERS, Some(&raw mut answer))
    };
    if sent.0 == 0 { Err("The program does not answer.".into()) } else { Ok(answer as isize) }
}

pub(super) fn post(to: HWND, message: u32, w: usize, l: isize) -> Step<()> {
    // SAFETY: numbers only.
    unsafe { PostMessageW(Some(to), message, WPARAM(w), LPARAM(l)) }
        .map_err(|why| No::Why(format!("Nothing was done: {}.", why.message())))
}

pub(super) fn style(it: HWND) -> i32 {
    // SAFETY: a question about a window that may be gone.
    unsafe { GetWindowLongW(it, GWL_STYLE) }
}

/// Tells the window around a control what happened to it, as the control would.
fn notify(control: HWND, code: u32) -> Step<()> {
    // SAFETY: questions about a control that may be gone.
    let (around, id) = unsafe { (GetAncestor(control, GA_PARENT), GetDlgCtrlID(control)) };
    post(around, WM_COMMAND, ((code as usize) << 16) | (id as usize & 0xffff), control.0 as isize)
}

pub fn press(it: HWND, line: &Line) -> Step<()> {
    // SAFETY: a question about a window that may be gone.
    if !unsafe { IsWindowEnabled(it) }.as_bool() {
        return Err("It is switched off.".into());
    }
    line.go()?;
    post(it, BM_CLICK, 0, 0)
}

/// The deepest part of a window that lies at this place of the screen, also under other programs. None where the window
/// has only its border and its bar.
pub fn under(root: HWND, at: (i32, i32)) -> Option<(HWND, POINT)> {
    // What it opened lies over it. The window itself comes first there, and then the others from the top.
    let mut all = super::list::family(root);
    all.rotate_left(1);
    let mut it = all.into_iter().find(|it| super::list::room(*it).holds(at))?;
    // SAFETY: questions about windows that may be gone.
    unsafe {
        loop {
            let mut place = POINT { x: at.0, y: at.1 };
            let mut room = RECT::default();
            let _ = ScreenToClient(it, &mut place);
            GetClientRect(it, &mut room).ok()?;
            if place.x < 0 || place.y < 0 || place.x >= room.right || place.y >= room.bottom {
                return None;
            }
            let below = ChildWindowFromPointEx(it, place, CWP_SKIPINVISIBLE | CWP_SKIPTRANSPARENT);
            if below.is_invalid() || below == it {
                return Some((it, place));
            }
            it = below;
        }
    }
}

/// A press at a place, as the program would hear it of a mouse. The mouse itself stays where it is.
pub fn press_at(root: HWND, at: (i32, i32), how: Press, line: &Line) -> Step<()> {
    let (it, place) = under(root, at).ok_or("Nothing was pressed: this place is not inside the window.")?;
    // SAFETY: a question about a window that may be gone.
    if !unsafe { IsWindowEnabled(it) }.as_bool() {
        return Err("Nothing was pressed: what lies there is switched off.".into());
    }
    let (down, twice, up, held) = if how.right {
        (WM_RBUTTONDOWN, WM_RBUTTONDBLCLK, WM_RBUTTONUP, 2)
    } else {
        (WM_LBUTTONDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONUP, 1)
    };
    let place = (place.y << 16 | place.x & 0xffff) as isize;
    line.go()?;
    post(it, WM_MOUSEMOVE, 0, place)?;
    for time in 0..how.times {
        post(it, if time == 1 { twice } else { down }, held, place)?;
        post(it, up, 0, place)?;
    }
    Ok(())
}

pub fn write(it: HWND, words: &str, add: bool, secret: bool, line: &Line) -> Step<()> {
    let style = style(it);
    // SAFETY: a question about a window that may be gone.
    if style & ES_READONLY != 0 || !unsafe { IsWindowEnabled(it) }.as_bool() {
        return Err("Nothing can be typed there: it is read only or switched off.".into());
    }
    if style & ES_NUMBER != 0 && words.chars().any(char::is_alphabetic) {
        return Err("Only numbers can be typed there.".into());
    }
    let words = words.replace('\0', "");
    let words = if style & ES_MULTILINE != 0 { words.replace("\r\n", "\n").replace('\n', "\r\n") } else { words };
    let most = send(it, EM_GETLIMITTEXT, 0, 0)?;
    if most > 0 && words.encode_utf16().count() as isize > most {
        return Err(No::Why(format!("Only {most} letters fit there.")));
    }
    let before = if add { text(it).unwrap_or_default() } else { String::new() };
    let end = i32::MAX as usize;
    line.go()?;
    // Choosing what stands there and putting the words in its place is what a person does, and all who listen hear it.
    send(it, EM_SETSEL, if add { end } else { 0 }, if add { end as isize } else { -1 })?;
    line.types(&words, secret, |piece, _| {
        let wide: Vec<u16> = piece.encode_utf16().chain(Some(0)).collect();
        send(it, EM_REPLACESEL, 1, wide.as_ptr() as isize).map(|_| ())
    })?;
    if secret {
        return Ok(());
    }
    line.stands(&before, &format!("{before}{words}"), || text(it).unwrap_or_default())
}

/// Everything that stands in a control. Never to be called for a password.
pub fn text(it: HWND) -> Step<String> {
    let length = send(it, WM_GETTEXTLENGTH, 0, 0)?.max(0) as usize;
    let mut buffer = vec![0u16; length + 1];
    let length = send(it, WM_GETTEXT, buffer.len(), buffer.as_mut_ptr() as isize)?.max(0) as usize;
    Ok(String::from_utf16_lossy(&buffer[..length.min(buffer.len())]))
}

/// One of the lines of a list, hanging from a field or not.
pub fn choose(it: HWND, option: &str, hangs: bool, line: &Line) -> Step<()> {
    let [count, long, get, set, told] = if hangs {
        [CB_GETCOUNT, CB_GETLBTEXTLEN, CB_GETLBTEXT, CB_SETCURSEL, CBN_SELCHANGE]
    } else {
        [LB_GETCOUNT, LB_GETTEXTLEN, LB_GETTEXT, LB_SETCURSEL, LBN_SELCHANGE]
    };
    const LBS_MULTIPLESEL: i32 = 0x8;
    const LBS_EXTENDEDSEL: i32 = 0x800;
    let many = !hangs && style(it) & (LBS_MULTIPLESEL | LBS_EXTENDEDSEL) != 0;
    let count = send(it, count, 0, 0)?.clamp(0, 20_000) as usize;
    let mut all = vec![];
    for n in 0..count {
        let length = send(it, long, n, 0)?;
        // Room for one that grows between the two questions.
        let mut buffer = vec![0u16; length.max(0) as usize + 256];
        let length = send(it, get, n, buffer.as_mut_ptr() as isize)?.max(0) as usize;
        let words = String::from_utf16_lossy(&buffer[..length.min(buffer.len())]);
        if even(&words) == even(option) {
            line.go()?;
            if many {
                send(it, LB_SETSEL, 1, n as isize)?;
            } else {
                send(it, set, n, 0)?;
            }
            line.go()?;
            if hangs {
                notify(it, CBN_SELENDOK)?;
            }
            return notify(it, told);
        }
        all.push(words);
    }
    Err(none_of(option, &all))
}

/// Which line of an old list is the first in sight.
pub fn top_line(it: HWND) -> Option<usize> {
    let ask = match super::list::class(it).to_lowercase().as_str() {
        class if class.contains("listbox") => LB_GETTOPINDEX,
        class if class.contains("syslistview32") => LVM_GETTOPINDEX,
        _ => return None,
    };
    send(it, ask, 0, 0).ok().and_then(|n| usize::try_from(n).ok())
}

pub fn scrolls(it: HWND) -> bool {
    !it.is_invalid() && style(it) & WS_VSCROLL.0 as i32 != 0
}

/// A page further in something with an old scroll bar. Nothing when it has none.
pub fn scroll(it: HWND, down: bool, line: &Line) -> Step<Option<bool>> {
    if !scrolls(it) {
        return Ok(None);
    }
    let place = || {
        let mut info = SCROLLINFO { cbSize: size_of::<SCROLLINFO>() as u32, fMask: SIF_ALL, ..Default::default() };
        // SAFETY: writes the numbers of one scroll bar.
        unsafe { GetScrollInfo(it, SB_VERT, &mut info) }.ok().map(|()| info.nPos)
    };
    let Some(before) = place() else { return Ok(None) };
    line.go()?;
    send(it, WM_VSCROLL, if down { SB_PAGEDOWN.0 } else { SB_PAGEUP.0 } as usize, 0)?;
    Ok(Some(place() != Some(before)))
}

pub fn key(it: HWND, code: u16, line: &Line) -> Step<()> {
    line.go()?;
    post(it, WM_KEYDOWN, code.into(), 1)?;
    post(it, WM_KEYUP, code.into(), 0xc000_0001u32 as i32 as isize)
}

pub fn letters(it: HWND, words: &str, line: &Line) -> Step<()> {
    for letter in words.encode_utf16() {
        line.go()?;
        post(it, WM_CHAR, letter.into(), 1)?;
    }
    Ok(())
}

/// One line of a menu. The letter that chooses it is not a part of its name, and neither are its keys.
struct Entry {
    name: String,
    on: bool,
    ticked: bool,
    below: HMENU,
    id: u32,
}

fn entries(menu: HMENU) -> Vec<Entry> {
    // SAFETY: reads the lines of a menu that may be gone, into our own buffer.
    unsafe {
        let mut all = vec![];
        for at in 0..GetMenuItemCount(Some(menu)).clamp(0, 300) as u32 {
            let mut buffer = [0u16; 256];
            let mut it = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_STRING | MIIM_STATE | MIIM_SUBMENU | MIIM_ID,
                dwTypeData: PWSTR(buffer.as_mut_ptr()),
                cch: buffer.len() as u32,
                ..Default::default()
            };
            let read = GetMenuItemInfoW(menu, at, true, &mut it).is_ok();
            let words = String::from_utf16_lossy(&buffer[..(it.cch as usize).min(255)]);
            let name =
                words.split('\t').next().unwrap_or_default().replace("&&", "\0").replace('&', "").replace('\0', "&");
            all.push(Entry {
                name: if read { name.trim().to_owned() } else { String::new() },
                // Grey or switched off, which programs mix up.
                on: it.fState.0 & 3 == 0,
                ticked: it.fState.contains(MFS_CHECKED),
                below: it.hSubMenu,
                id: it.wID,
            });
        }
        all
    }
}

pub fn bar(it: HWND) -> Option<HMENU> {
    // SAFETY: a question about a window that may be gone.
    let bar = unsafe { GetMenu(it) };
    (!bar.is_invalid() && style(it) & WS_CHILD.0 as i32 == 0).then_some(bar)
}

/// The menus of a window in one line each. Nothing is opened for it.
pub fn menus(it: HWND) -> Vec<String> {
    fn one(entry: &Entry, deep: usize) -> String {
        let mut words = entry.name.clone();
        if entry.ticked {
            words.push_str(" (on)");
        }
        if !entry.on {
            words.push_str(" (switched off)");
        }
        if !entry.below.is_invalid() && deep < 3 {
            let below: Vec<_> =
                entries(entry.below).iter().filter(|e| !e.name.is_empty()).map(|e| one(e, deep + 1)).collect();
            words = if deep == 0 {
                format!("{words} > {}", below.join(", "))
            } else {
                format!("{words} > ({})", below.join(", "))
            };
        }
        words
    }
    let Some(bar) = bar(it) else { return vec![] };
    entries(bar).iter().filter(|e| !e.name.is_empty()).map(|e| format!("menu {}", one(e, 0))).collect()
}

/// Does what a line of the menu does, without opening it. False when the window has no menu of this kind.
pub fn menu(it: HWND, path: &[String], line: &Line) -> Step<bool> {
    let Some(mut menu) = bar(it) else { return Ok(false) };
    for (deep, name) in path.iter().enumerate() {
        let all = entries(menu);
        let named = all.iter().enumerate().filter(|(_, e)| !e.name.is_empty());
        let (at, entry) = pick(name, named.map(|it| (it.1.name.clone(), it)))?.ok_or("This menu is empty.")?;
        if !entry.on {
            return Err(No::Why(format!("\"{}\" is switched off.", entry.name)));
        }
        match (deep + 1 == path.len(), entry.below.is_invalid()) {
            (false, false) => {
                menu = entry.below;
                line.go()?;
                // Programs switch their lines on and off when a menu is about to open.
                send(it, WM_INITMENUPOPUP, menu.0 as usize, at as isize)?;
            }
            (true, true) => {
                let mut how = MENUINFO { cbSize: size_of::<MENUINFO>() as u32, fMask: MIM_STYLE, ..Default::default() };
                // SAFETY: reads how this menu tells its window.
                let by_place = unsafe { GetMenuInfo(menu, &mut how) }.is_ok() && how.dwStyle.contains(MNS_NOTIFYBYPOS);
                line.go()?;
                if by_place {
                    post(it, WM_MENUCOMMAND, at, menu.0 as isize)?;
                } else {
                    post(it, WM_COMMAND, entry.id as usize & 0xffff, 0)?;
                }
                return Ok(true);
            }
            (true, false) => return Err(No::Why(format!("\"{}\" opens another menu. Say what in it.", entry.name))),
            (false, true) => return Err(No::Why(format!("\"{}\" has nothing below it.", entry.name))),
        }
    }
    Err("Say which menu, like menu(\"File > Save\").".into())
}
