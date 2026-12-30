//! The controls of Windows itself, one of each.

use std::cell::Cell;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{COLOR_3DFACE, GetSysColorBrush};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

use crate::common::{How, hang, live, log, window};

const NAME: usize = 101;
const PASSWORD: usize = 102;
const NOTES: usize = 103;
const REMEMBER: usize = 104;
const RED: usize = 105;
const BLUE: usize = 106;
const COUNTRY: usize = 107;
const FRUITS: usize = 108;
const SAVE: usize = 109;
const DELETE: usize = 110;
const NEVER: usize = 111;
const ROWS: usize = 112;
const COUNT: usize = 113;
const LOCKED: usize = 114;
const MENU_NEW: usize = 201;
const MENU_SAVE: usize = 202;
const MENU_CLOSED: usize = 203;
const MENU_DEEP: usize = 204;
const YES: usize = 301;

/// Puts itself after this window, or where one of the special ones says. Windows does not always let others do it.
const GOES: u32 = WM_APP + 1;
/// From now on a press on "Save" pushes it to the front, as programs do that do not take a no.
const PUSHES: u32 = WM_APP + 2;

thread_local! {
    static PRESSED: Cell<u32> = const { Cell::new(0) };
    static PUSHY: Cell<bool> = const { Cell::new(false) };
}

fn text_of(window: HWND, id: usize) -> String {
    let mut buffer = [0; 512];
    // SAFETY: reads a control of this thread's own window.
    let length = unsafe { GetDlgItemTextW(window, id as i32, &mut buffer) } as usize;
    String::from_utf16_lossy(&buffer[..length])
}

fn part(window: HWND, class: PCWSTR, words: &str, style: u32, room: [i32; 4], id: usize) -> HWND {
    let style = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style);
    let [x, y, w, h] = room;
    // SAFETY: a child of this thread's own window.
    unsafe {
        let made = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            &HSTRING::from(words),
            style,
            x,
            y,
            w,
            h,
            Some(window),
            Some(HMENU(id as *mut _)),
            None,
            None,
        );
        made.expect("a control")
    }
}

fn message(window: HWND, id: usize, message: u32, w: usize, words: &str) {
    let words = HSTRING::from(words);
    // SAFETY: the words live until the call returns.
    unsafe { SendDlgItemMessageW(window, id as i32, message, WPARAM(w), LPARAM(words.as_ptr() as isize)) };
}

fn dialog(owner: HWND) {
    let class = HSTRING::from("nova-specimen-dialog");
    // SAFETY: a dialog the simple way: a window of its own that is owned, and an owner that sleeps meanwhile.
    unsafe {
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(dialog_hears),
            lpszClassName: PCWSTR(class.as_ptr()),
            hbrBackground: GetSysColorBrush(COLOR_3DFACE),
            ..Default::default()
        });
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_VISIBLE;
        let mut room = Default::default();
        let _ = GetWindowRect(owner, &mut room);
        let (x, y) = (room.left + 120, room.top + 160);
        let it = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            &class,
            w!("Really delete?"),
            style,
            x,
            y,
            300,
            140,
            Some(owner),
            None,
            None,
            None,
        )
        .expect("a dialog");
        part(it, w!("STATIC"), "This cannot be undone.", 0, [16, 12, 240, 20], 0);
        part(it, w!("BUTTON"), "Yes, delete", BS_DEFPUSHBUTTON as u32 | WS_TABSTOP.0, [16, 48, 110, 28], YES);
    }
    log("dialog");
}

unsafe extern "system" fn dialog_hears(it: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Windows calls this with a live window of this thread.
    unsafe {
        match message {
            WM_COMMAND if w.0 & 0xffff == YES => {
                log("deleted");
                let _ = DestroyWindow(it);
            }
            // Escape, as Windows tells it to a dialog.
            WM_COMMAND if w.0 & 0xffff == IDCANCEL.0 as usize => {
                log("kept");
                let _ = DestroyWindow(it);
            }
            _ => return DefWindowProcW(it, message, w, l),
        }
    }
    LRESULT(0)
}

/// Windows lets the program come forward that one works in, so it makes itself a part of that.
fn push(window: HWND) {
    // SAFETY: questions, and wishes for this thread's own window.
    unsafe {
        let (front, me) = (GetWindowThreadProcessId(GetForegroundWindow(), None), GetCurrentThreadId());
        let _ = AttachThreadInput(me, front, true);
        let _ = BringWindowToTop(window);
        let _ = SetForegroundWindow(window);
        let _ = AttachThreadInput(me, front, false);
        log(if GetForegroundWindow() == window { "pushed" } else { "pushed in vain" });
    }
}

fn told(window: HWND, id: usize, code: u32) {
    // SAFETY: asks and writes controls of this thread's own window.
    unsafe {
        let ask = |id: usize, m: u32| SendDlgItemMessageW(window, id as i32, m, WPARAM(0), LPARAM(0)).0;
        match (id, code) {
            (NAME | NOTES, EN_CHANGE) => log(&format!("text {id} {}", text_of(window, id).len())),
            (PASSWORD, EN_CHANGE) => log("password"),
            (REMEMBER, _) => log(&format!("remember {}", ask(REMEMBER, BM_GETCHECK))),
            (RED | BLUE, BN_CLICKED) => log(&format!("color {id}")),
            (COUNTRY, CBN_SELCHANGE) => log(&format!("country {}", ask(COUNTRY, CB_GETCURSEL))),
            (FRUITS, LBN_SELCHANGE) => log(&format!("fruit {}", ask(FRUITS, LB_GETCURSEL))),
            (SAVE, _) => {
                PRESSED.set(PRESSED.get() + 1);
                let words = format!("Saved {} times", PRESSED.get());
                let _ = SetDlgItemTextW(window, COUNT as i32, &HSTRING::from(&words));
                log("save");
                if PUSHY.get() {
                    push(window);
                }
            }
            (DELETE, BN_CLICKED) => dialog(window),
            (NEVER, _) => log("never"),
            (MENU_NEW, _) => log("menu new"),
            (MENU_SAVE, _) => log("menu save"),
            (MENU_CLOSED, _) => log("menu closed"),
            (MENU_DEEP, _) => log("menu deep"),
            _ => {}
        }
    }
}

unsafe extern "system" fn hears(it: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Windows calls this with a live window of this thread.
    unsafe {
        match message {
            WM_COMMAND => told(it, w.0 & 0xffff, (w.0 >> 16) as u32 & 0xffff),
            WM_ACTIVATE => log(if w.0 & 0xffff == 0 { "inactive" } else { "active" }),
            WM_NOTIFY => {
                let about = &*(l.0 as *const NMHDR);
                if about.idFrom == ROWS && about.code == LVN_GETDISPINFOW {
                    let ask = &mut *(l.0 as *mut NMLVDISPINFOW);
                    if ask.item.mask.contains(LVIF_TEXT) && ask.item.cchTextMax > 0 {
                        let words: Vec<u16> = format!("Row {}\0", ask.item.iItem + 1).encode_utf16().collect();
                        std::ptr::copy_nonoverlapping(words.as_ptr(), ask.item.pszText.0, words.len());
                    }
                }
            }
            WM_APP => hang(w.0, l.0 == 1),
            PUSHES => PUSHY.set(true),
            GOES => {
                let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
                let _ = SetWindowPos(it, Some(HWND(w.0 as *mut _)), 0, 0, 0, 0, how);
            }
            WM_CLOSE => {
                let _ = DestroyWindow(it);
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(it, message, w, l),
        }
    }
    LRESULT(0)
}

fn menu() -> HMENU {
    // SAFETY: menus of this thread, given to its window.
    unsafe {
        let (bar, file, more) =
            (CreateMenu().expect("a bar"), CreatePopupMenu().expect("a menu"), CreatePopupMenu().expect("a menu"));
        let _ = AppendMenuW(more, MF_STRING, MENU_DEEP, w!("&Deep"));
        let _ = AppendMenuW(file, MF_STRING, MENU_NEW, w!("&New\tCtrl+N"));
        let _ = AppendMenuW(file, MF_STRING, MENU_SAVE, w!("&Save"));
        let _ = AppendMenuW(file, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(file, MF_STRING | MF_GRAYED, MENU_CLOSED, w!("&Close all"));
        let _ = AppendMenuW(file, MF_POPUP, more.0 as usize, w!("&More"));
        let _ = AppendMenuW(bar, MF_POPUP, file.0 as usize, w!("&File"));
        bar
    }
}

pub fn run(how: How) {
    let class = HSTRING::from("nova-specimen-old");
    // SAFETY: registers a class whose name lives on, and asks for the list with rows.
    unsafe {
        let all = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_LISTVIEW_CLASSES | ICC_STANDARD_CLASSES,
        };
        let _ = InitCommonControlsEx(&all);
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(hears),
            lpszClassName: PCWSTR(class.as_ptr()),
            hbrBackground: GetSysColorBrush(COLOR_3DFACE),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        });
    }
    let it = window(&how, &class, WS_OVERLAPPEDWINDOW, Some(menu()));
    let (stat, edit, button) = (w!("STATIC"), w!("EDIT"), w!("BUTTON"));
    let tab = WS_TABSTOP.0;
    let line = WS_BORDER.0 | tab | ES_AUTOHSCROLL as u32;
    part(it, stat, "Name", 0, [16, 16, 80, 20], 0);
    part(it, edit, "Ada", line, [100, 14, 180, 24], NAME);
    part(it, stat, "Password", 0, [16, 48, 80, 20], 0);
    part(it, edit, "swordfish-77", line | ES_PASSWORD as u32, [100, 46, 180, 24], PASSWORD);
    part(it, stat, "Notes", 0, [16, 80, 80, 20], 0);
    let many = WS_BORDER.0 | tab | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32 | WS_VSCROLL.0;
    part(it, edit, "", many, [100, 78, 180, 60], NOTES);
    part(it, stat, "Number", 0, [16, 146, 80, 20], 0);
    part(it, edit, "A-1001", line | ES_READONLY as u32, [100, 144, 180, 24], LOCKED);
    part(it, button, "&Remember me", BS_AUTOCHECKBOX as u32 | tab, [16, 176, 140, 22], REMEMBER);
    part(it, button, "Red", BS_AUTORADIOBUTTON as u32 | WS_GROUP.0 | tab, [16, 202, 70, 22], RED);
    part(it, button, "Blue", BS_AUTORADIOBUTTON as u32, [90, 202, 70, 22], BLUE);
    part(it, stat, "Country", 0, [16, 234, 80, 20], 0);
    part(it, w!("COMBOBOX"), "", CBS_DROPDOWNLIST as u32 | WS_VSCROLL.0 | tab, [100, 230, 180, 200], COUNTRY);
    for country in ["Austria", "Norway", "Portugal"] {
        self::message(it, COUNTRY, CB_ADDSTRING, 0, country);
    }
    part(it, stat, "Fruits", 0, [300, 16, 80, 20], 0);
    let list = WS_BORDER.0 | WS_VSCROLL.0 | tab | LBS_NOTIFY as u32;
    part(it, w!("LISTBOX"), "", list, [300, 38, 180, 120], FRUITS);
    for n in 1..=how.rows.min(5000) {
        self::message(it, FRUITS, LB_ADDSTRING, 0, &format!("Fruit {n}"));
    }
    let style = WS_BORDER.0 | tab | LVS_REPORT | LVS_OWNERDATA | LVS_SINGLESEL;
    let rows = part(it, w!("SysListView32"), "Rows", style, [300, 176, 280, 200], ROWS);
    // SAFETY: a column and a number of rows for a list of this thread.
    unsafe {
        let mut words: Vec<u16> = "Row\0".encode_utf16().collect();
        let column = LVCOLUMNW {
            mask: LVCF_TEXT | LVCF_WIDTH,
            cx: 200,
            pszText: PWSTR(words.as_mut_ptr()),
            ..Default::default()
        };
        SendMessageW(rows, LVM_INSERTCOLUMNW, Some(WPARAM(0)), Some(LPARAM(&raw const column as isize)));
        SendMessageW(rows, LVM_SETITEMCOUNT, Some(WPARAM(how.rows)), None);
    }
    part(it, button, "&Save", BS_PUSHBUTTON as u32 | tab, [16, 280, 90, 30], SAVE);
    part(it, button, "Delete...", BS_PUSHBUTTON as u32 | tab, [116, 280, 90, 30], DELETE);
    part(it, button, "Never", BS_PUSHBUTTON as u32 | tab | WS_DISABLED.0, [216, 280, 70, 30], NEVER);
    part(it, stat, "Saved 0 times", 0, [16, 324, 200, 20], COUNT);
    live(it);
}
