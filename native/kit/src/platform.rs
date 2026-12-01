//! Platform words and the signed-in person, decided in one place (orchestrator, Nov 5): "This PC" or
//! "This Mac", Windows Hello or Touch ID, Credential Manager or Keychain, Ctrl or the macOS glyphs
//! (through [`shortcut`]), clock times in the system's 12 or 24 hour style, and the person's name
//! and initials from the operating system. Screens never spell these words themselves.
//!
//! The platform follows [`crate::keys::set_mac`] (the chrome a scene draws, or the real OS), so a
//! Windows scene on a Mac and a Mac scene on Windows both read right.

use std::cell::Cell;
use std::sync::{Mutex, OnceLock};

use gpui::SharedString;

pub use crate::keys::{is_mac, shortcut};

/// The macOS window-vibrancy trial (Max, Nov 27 walk: "almost like a macOS native app... transparency... blend in
/// really smoothly"): the window is blurred behind and the sidebar's ground lets it through. Off unless
/// `SEQUENCE_VIBRANCY` is set, until its contrast and frame cost are judged on a real window.
pub fn vibrancy() -> bool {
    cfg!(target_os = "macos") && std::env::var_os("SEQUENCE_VIBRANCY").is_some()
}

/// The sidebar's ground: the theme's, or under [`vibrancy`] the same colour at the share that keeps its text at AA
/// over the blur.
pub fn sidebar_ground(t: &crate::Theme) -> gpui::Hsla {
    ground(t, vibrancy())
}

fn ground(t: &crate::Theme, vibrant: bool) -> gpui::Hsla {
    if vibrant {
        gpui::Hsla { a: VIBRANT_SIDEBAR, ..t.sidebar }
    } else {
        t.sidebar
    }
}

const VIBRANT_SIDEBAR: f32 = 0.82;

thread_local! {
    static MAC: Cell<Option<bool>> = const { Cell::new(None) };
}

/// The platform of the calling thread's windows ([`crate::keys::set_mac`]): the thread that draws a window sets it,
/// so one test's window never changes another's words (tests run on their own threads).
pub(crate) fn pin_mac(on: bool) {
    MAC.with(|m| m.set(Some(on)));
}

/// The calling thread's platform, else the OS the app runs on.
pub(crate) fn pinned_mac() -> bool {
    MAC.with(|m| m.get()).unwrap_or(cfg!(target_os = "macos"))
}

/// Key caps for a shortcut spec, one per key, in the words of [`shortcut`]: "cmd-shift-k" is
/// the three caps of "⌘⇧K" on macOS and Ctrl, Shift, K elsewhere.
pub fn shortcut_caps(spec: &str) -> Vec<SharedString> {
    shortcut_caps_on(spec, is_mac())
}

/// [`shortcut_caps`] for macOS (`mac`) or Windows.
pub fn shortcut_caps_on(spec: &str, mac: bool) -> Vec<SharedString> {
    let parts: Vec<&str> = spec.split('-').filter(|p| !p.is_empty()).collect();
    let Some((key, mods)) = parts.split_last() else {
        return Vec::new();
    };
    // A modifier's cap is its label in front of a stand-in key ("shift-x" is "⇧X" or "Shift+X").
    let tail = if mac { "X" } else { "+X" };
    let mut caps: Vec<SharedString> = mods
        .iter()
        .map(|m| {
            let s = crate::keys::format(&format!("{m}-x"), mac);
            SharedString::from(s.strip_suffix(tail).unwrap_or(&s).to_string())
        })
        .collect();
    caps.push(crate::keys::format(key, mac).into());
    caps
}

/// The text editing keys of one platform, as GPUI keystroke specs. The one place that chooses them
/// ([`edit_keys`]): Windows moves by word with Ctrl+Left/Right and deletes one with Ctrl+Backspace;
/// macOS moves by word with Option, to the line ends with Cmd+Left/Right and deletes to the line
/// start with Cmd+Backspace. Home and End work on both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditKeys {
    pub word_left: &'static str,
    pub word_right: &'static str,
    pub delete_word_left: &'static str,
    /// Line moves beside Home and End (macOS only): Cmd+Left/Right and their Shift forms.
    pub line_start: Option<&'static str>,
    pub line_end: Option<&'static str>,
    pub select_line_start: Option<&'static str>,
    pub select_line_end: Option<&'static str>,
    /// Delete back to the line start (macOS Cmd+Backspace).
    pub delete_line_left: Option<&'static str>,
    pub select_all: &'static str,
    pub paste: &'static str,
    pub copy: &'static str,
    pub cut: &'static str,
}

/// The editing keys for macOS (`mac`) or Windows.
pub const fn edit_keys(mac: bool) -> EditKeys {
    if mac {
        EditKeys {
            word_left: "alt-left",
            word_right: "alt-right",
            delete_word_left: "alt-backspace",
            line_start: Some("cmd-left"),
            line_end: Some("cmd-right"),
            select_line_start: Some("cmd-shift-left"),
            select_line_end: Some("cmd-shift-right"),
            delete_line_left: Some("cmd-backspace"),
            select_all: "cmd-a",
            paste: "cmd-v",
            copy: "cmd-c",
            cut: "cmd-x",
        }
    } else {
        EditKeys {
            word_left: "ctrl-left",
            word_right: "ctrl-right",
            delete_word_left: "ctrl-backspace",
            line_start: None,
            line_end: None,
            select_line_start: None,
            select_line_end: None,
            delete_line_left: None,
            select_all: "ctrl-a",
            paste: "ctrl-v",
            copy: "ctrl-c",
            cut: "ctrl-x",
        }
    }
}

/// The editing keys of the OS the app runs on (GPUI's platform, not the chrome a scene draws).
pub fn edit_keys_for(cx: &gpui::App) -> EditKeys {
    edit_keys(cx.platform_info().is_mac())
}

/// The workspace switcher's place at the head of the sidebar: `x` its left edge, `centre_y` its
/// line, `tile` the workspace tile, `max_w` its widest, `nav_y` the top of the first nav row under it,
/// `search_x` the left edge of the sidebar's 28 px search button (its top row, centred on y 25).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TitleRow {
    pub x: f32,
    pub centre_y: f32,
    pub tile: f32,
    pub max_w: f32,
    pub nav_y: f32,
    pub search_x: f32,
}

/// The sidebar's search button: 28 square, its right edge on the rows' right edge (10 in), centred
/// on the 51 px title row.
pub const SEARCH_X: f32 = crate::units::SIDEBAR_W - 10.0 - 28.0;
/// [`SEARCH_X`] at the sidebar's width now (it is draggable, W8).
pub fn search_x() -> f32 {
    crate::units::sidebar_open_w() - 10.0 - 28.0
}
/// On the centre line of the 56 top bar, so the search and history glyphs share the room name's centre.
pub const SEARCH_CENTRE_Y: f32 = crate::units::HEADER_H / 2.0;

/// [`TitleRow`] for macOS (`mac`) or Windows. Owner, Nov 5 22:51Z and 23:30Z: on Windows the
/// switcher sits on the search row, left of the search glyph, with no space planned for traffic
/// lights; on macOS it stays top left under the lights, in its own row (tile 26 at (18, 51), nav
/// from 91: Reason R2, no dead space between the title row and the switcher). Every edge is a whole pixel and the nav
/// starts 14 under the tile on both.
pub fn title_row_on(mac: bool) -> TitleRow {
    let (x, tile) = (18.0, 26.0);
    // macOS: the tile's top on the title row's bottom edge (Reason starts its nav right under the window controls).
    let centre_y = if mac { crate::units::HEADER_H + tile / 2.0 } else { SEARCH_CENTRE_Y };
    let max_w = if mac { crate::units::sidebar_open_w() - 2.0 * x } else { search_x() - 8.0 - x };
    // The nav starts 14 under the tile, and never inside the top bar.
    let nav_y = (centre_y + tile / 2.0 + 14.0).max(crate::units::HEADER_H);
    TitleRow { x, centre_y, tile, max_w, nav_y, search_x: search_x() }
}

/// The system's file manager: "Finder" or "File Explorer" ("Open in File Explorer").
pub fn file_manager() -> &'static str {
    file_manager_on(is_mac())
}

/// [`file_manager`] for macOS (`mac`) or Windows.
pub fn file_manager_on(mac: bool) -> &'static str {
    if mac {
        "Finder"
    } else {
        "File Explorer"
    }
}

/// "This Mac" or "This PC": the computer the app runs on, as a sandbox value.
pub fn this_device() -> &'static str {
    this_device_on(is_mac())
}

/// [`this_device`] for macOS (`mac`) or Windows.
pub fn this_device_on(mac: bool) -> &'static str {
    if mac {
        "This Mac"
    } else {
        "This PC"
    }
}

/// "Mac" or "PC", for sentences ("Runs while your PC sleeps").
pub fn computer() -> &'static str {
    computer_on(is_mac())
}

/// [`computer`] for macOS (`mac`) or Windows.
pub fn computer_on(mac: bool) -> &'static str {
    if mac {
        "Mac"
    } else {
        "PC"
    }
}

/// The system's biometric sign-in: "Touch ID" or "Windows Hello".
pub fn biometric() -> &'static str {
    biometric_on(is_mac())
}

/// [`biometric`] for macOS (`mac`) or Windows.
pub fn biometric_on(mac: bool) -> &'static str {
    if mac {
        "Touch ID"
    } else {
        "Windows Hello"
    }
}

/// Where the system keeps secrets: "Keychain" or "Credential Manager".
pub fn key_store() -> &'static str {
    key_store_on(is_mac())
}

/// [`key_store`] for macOS (`mac`) or Windows.
pub fn key_store_on(mac: bool) -> &'static str {
    if mac {
        "Keychain"
    } else {
        "Credential Manager"
    }
}

/// The signed-in person as the app shows them (sidebar footer, mentions, authorship).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Me {
    pub name: String,
    pub initials: String,
}

impl Me {
    pub fn named(name: &str) -> Me {
        let name = name.trim();
        let name = if name.is_empty() { "You" } else { name };
        Me { name: name.to_string(), initials: crate::marks::initials(name) }
    }
}

static ME_OVERRIDE: Mutex<Option<String>> = Mutex::new(None);
static CLOCK_OVERRIDE: Mutex<Option<bool>> = Mutex::new(None);

/// Scenes and tests: draw this person instead of the OS account (renders must not depend on who
/// runs them). `None` goes back to the OS.
pub fn set_me(name: Option<&str>) {
    *ME_OVERRIDE.lock().unwrap_or_else(|e| e.into_inner()) = name.map(str::to_string);
}

/// The signed-in person: the OS display name (Windows: the account's display name, macOS: the full
/// name), else the login name, else "You".
pub fn me() -> Me {
    if let Some(n) = ME_OVERRIDE.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return Me::named(&n);
    }
    static OS: OnceLock<String> = OnceLock::new();
    Me::named(OS.get_or_init(os_display_name))
}

fn login_name() -> String {
    std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_default()
}

#[cfg(windows)]
fn os_display_name() -> String {
    use windows::core::PWSTR;
    use windows::Win32::Security::Authentication::Identity::{GetUserNameExW, NameDisplay};
    let mut buf = [0u16; 256];
    let mut n = buf.len() as u32;
    // SAFETY: the buffer and its length are valid for the call; `n` comes back as the written length.
    let ok = unsafe { GetUserNameExW(NameDisplay, Some(PWSTR(buf.as_mut_ptr())), &mut n) };
    if ok && n > 0 {
        let s = String::from_utf16_lossy(&buf[..(n as usize).min(buf.len())]);
        if !s.trim().is_empty() {
            return s;
        }
    }
    login_name()
}

#[cfg(target_os = "macos")]
fn os_display_name() -> String {
    std::process::Command::new("id")
        .arg("-F")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(login_name)
}

#[cfg(not(any(windows, target_os = "macos")))]
fn os_display_name() -> String {
    login_name()
}

/// Scenes and tests: force the 24 hour (`Some(true)`) or 12 hour clock; `None` follows the OS.
pub fn set_clock_24(on: Option<bool>) {
    *CLOCK_OVERRIDE.lock().unwrap_or_else(|e| e.into_inner()) = on;
}

/// True when the system shows a 24 hour clock.
pub fn clock_24() -> bool {
    if let Some(v) = *CLOCK_OVERRIDE.lock().unwrap_or_else(|e| e.into_inner()) {
        return v;
    }
    static OS: OnceLock<bool> = OnceLock::new();
    *OS.get_or_init(os_clock_24)
}

#[cfg(windows)]
fn os_clock_24() -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_STIMEFORMAT};
    let mut buf = [0u16; 80];
    // SAFETY: a null locale name is LOCALE_NAME_USER_DEFAULT; the buffer is valid for its length.
    let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_STIMEFORMAT, Some(&mut buf)) };
    if n <= 0 {
        return true;
    }
    // The pattern uses "H" for a 24 hour field and "h" for a 12 hour one ("HH:mm:ss", "h:mm:ss tt").
    String::from_utf16_lossy(&buf[..(n as usize).saturating_sub(1)]).contains('H')
}

#[cfg(target_os = "macos")]
fn os_clock_24() -> bool {
    use core::ffi::{c_char, c_void};
    type Ref = *const c_void;
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFPreferencesAnyApplication: Ref;
        fn CFStringCreateWithCString(alloc: Ref, s: *const c_char, encoding: u32) -> Ref;
        fn CFPreferencesCopyAppValue(key: Ref, app: Ref) -> Ref;
        fn CFGetTypeID(r: Ref) -> usize;
        fn CFBooleanGetTypeID() -> usize;
        fn CFBooleanGetValue(b: Ref) -> u8;
        fn CFStringGetTypeID() -> usize;
        fn CFStringGetCString(s: Ref, buf: *mut c_char, buf_size: isize, encoding: u32) -> u8;
        fn CFRelease(r: Ref);
    }
    const UTF8: u32 = 0x0800_0100;
    // SAFETY: CoreFoundation calls on C string literals we allocate and release; copied values are type-checked
    // before reading and released before returning.
    unsafe {
        let pref_flag = |name: &core::ffi::CStr| -> bool {
            let key = CFStringCreateWithCString(core::ptr::null(), name.as_ptr(), UTF8);
            let v = CFPreferencesCopyAppValue(key, kCFPreferencesAnyApplication);
            CFRelease(key);
            if v.is_null() {
                return false;
            }
            let on = if CFGetTypeID(v) == CFBooleanGetTypeID() {
                CFBooleanGetValue(v) != 0
            } else if CFGetTypeID(v) == CFStringGetTypeID() {
                let mut buf = [0u8; 16];
                CFStringGetCString(v, buf.as_mut_ptr().cast(), buf.len() as isize, UTF8) != 0
                    && core::ffi::CStr::from_ptr(buf.as_ptr().cast()).to_str().ok() == Some("1")
            } else {
                false
            };
            CFRelease(v);
            on
        };
        if pref_flag(c"AppleICUForce24HourTime") {
            return true;
        }
        if pref_flag(c"AppleICUForce12HourTime") {
            return false;
        }
        let key = CFStringCreateWithCString(core::ptr::null(), c"AppleLocale".as_ptr(), UTF8);
        let v = CFPreferencesCopyAppValue(key, kCFPreferencesAnyApplication);
        CFRelease(key);
        let mut locale = String::new();
        if !v.is_null() {
            if CFGetTypeID(v) == CFStringGetTypeID() {
                let mut buf = [0u8; 64];
                if CFStringGetCString(v, buf.as_mut_ptr().cast(), buf.len() as isize, UTF8) != 0 {
                    if let Ok(s) = core::ffi::CStr::from_ptr(buf.as_ptr().cast()).to_str() {
                        locale.push_str(s);
                    }
                }
            }
            CFRelease(v);
        }
        // Regions that write a 12 hour clock by default.
        !["en_US", "en_CA", "en_AU", "en_NZ", "en_PH", "en_IN", "es_MX", "ko_KR", "ar"].iter().any(|r| locale.starts_with(r))
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn os_clock_24() -> bool {
    true
}

/// A clock time in the system's style: "14:05" (24 hour) or "2:05 PM" (12 hour).
pub fn clock(h: u32, m: u32) -> String {
    clock_in(h, m, clock_24())
}

/// [`clock`] in a given style.
pub fn clock_in(h: u32, m: u32, h24: bool) -> String {
    let (h, m) = (h % 24, m % 60);
    if h24 {
        format!("{h:02}:{m:02}")
    } else {
        let (h12, suffix) = match h {
            0 => (12, "AM"),
            1..=11 => (h, "AM"),
            12 => (12, "PM"),
            _ => (h - 12, "PM"),
        };
        format!("{h12}:{m:02} {suffix}")
    }
}

/// The day part of a time stamp older than a day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Day {
    Today,
    Yesterday,
    /// A weekday or date label, already capitalised ("Mon", "12 Oct").
    On(&'static str),
}

/// A time stamp: "Today 14:05", "Yesterday 9:00 AM", "Mon 14:05". `Today` and `Yesterday` are
/// always capitalised at the start of a label.
pub fn stamp(day: Day, h: u32, m: u32) -> String {
    let d = match day {
        Day::Today => "Today",
        Day::Yesterday => "Yesterday",
        Day::On(s) => s,
    };
    format!("{d} {}", clock(h, m))
}

/// A relative time under a day: "Now", "2m ago", "3h ago"; a day or more is "Yesterday" or "Nd ago".
pub fn ago(minutes: u32) -> String {
    match minutes {
        0 => "Now".to_string(),
        1..=59 => format!("{minutes}m ago"),
        60..=1439 => format!("{}h ago", minutes / 60),
        1440..=2879 => "Yesterday".to_string(),
        _ => format!("{}d ago", minutes / 1440),
    }
}

/// A duration in one style everywhere: "45s", "4m 12s", "1h 5m".
pub fn duration(secs: u32) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    match (h, m, s) {
        (0, 0, s) => format!("{s}s"),
        (0, m, 0) => format!("{m}m"),
        (0, m, s) => format!("{m}m {s}s"),
        (h, 0, _) => format!("{h}h"),
        (h, m, _) => format!("{h}h {m}m"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Contract change (owner, Nov 5 22:51Z, again 23:30Z: "Windows still shows the macOS format"): on Windows the
    // switcher sits on the search row, left of the search glyph, with no row kept for traffic lights; macOS keeps
    // it under the lights in its own row.
    #[test]
    fn the_workspace_switcher_sits_by_the_search_on_windows_and_under_the_lights_on_macos() {
        let (mac, win) = (title_row_on(true), title_row_on(false));
        assert_ne!(mac, win, "each platform has its own row");
        let (_, lights_y) = crate::theme::chrome::LIGHTS_CENTRE;
        let header = crate::units::HEADER_H;
        // macOS: its own row under the 51 px title row and the traffic lights; Reason R2: the tile 26 at (18, 51), flush
        // under the title row with no dead space above it.
        assert!(mac.centre_y - mac.tile / 2.0 >= header && mac.centre_y - 13.0 > lights_y + 6.0, "macOS: under the lights");
        // Contract change (Good Company BRAND 16): the top bar is 56, so the row sits flush under 56.
        assert_eq!((mac.x, mac.centre_y - mac.tile / 2.0, mac.tile, mac.nav_y), (18.0, 56.0, 26.0, 96.0));
        assert_eq!(mac.centre_y - mac.tile / 2.0, header, "no gap between the title row and the switcher");
        assert!(mac.x + mac.max_w <= crate::units::SIDEBAR_W - 18.0, "inside the sidebar's inset");
        // Windows: on the search row, centred on the search glyph, ending before it; the nav follows straight under.
        assert_eq!(win.centre_y, SEARCH_CENTRE_Y, "Windows: on the search's line");
        assert!(win.centre_y + win.tile / 2.0 <= header, "inside the 51 px title row");
        assert_eq!(win.x, mac.x, "the same left edge as the rows' marks");
        assert!(win.x + win.max_w <= win.search_x - 4.0, "Windows: it ends left of the search glyph");
        assert!(win.nav_y < mac.nav_y && win.nav_y >= header, "no empty row kept for the switcher on Windows");
        for r in [mac, win] {
            // Contract change (BRAND 16, a 56 top bar): at least 14 under the tile, and never inside the top bar.
            assert!(r.nav_y - (r.centre_y + r.tile / 2.0) >= 14.0, "the nav starts 14 under the tile");
            for v in [r.x, r.centre_y - r.tile / 2.0, r.nav_y, r.search_x] {
                assert_eq!(v.fract(), 0.0, "{v}: whole pixels, never a blurred half pixel");
            }
            assert_eq!(r.search_x + 28.0, crate::units::SIDEBAR_W - 10.0, "search ends on the rows' right edge");
        }
    }

    #[test]
    fn words_follow_the_platform() {
        assert_eq!((this_device_on(false), computer_on(false), biometric_on(false), key_store_on(false)), ("This PC", "PC", "Windows Hello", "Credential Manager"));
        assert_eq!((this_device_on(true), computer_on(true), biometric_on(true), key_store_on(true)), ("This Mac", "Mac", "Touch ID", "Keychain"));
        assert_eq!(this_device(), this_device_on(is_mac()), "the bare words follow keys::set_mac");
        assert_eq!((file_manager_on(false), file_manager_on(true)), ("File Explorer", "Finder"));
    }

    #[test]
    fn a_window_on_another_thread_never_changes_this_threads_words() {
        let os = cfg!(target_os = "macos");
        assert_eq!(this_device(), this_device_on(os), "a thread that drew no window reads the OS");
        std::thread::spawn(move || crate::keys::set_mac(!os)).join().unwrap();
        assert_eq!((is_mac(), this_device(), computer()), (os, this_device_on(os), computer_on(os)), "another thread's window");
        crate::keys::set_mac(!os);
        assert_eq!((is_mac(), this_device()), (!os, this_device_on(!os)), "this thread's own window");
        crate::keys::set_mac(os);
    }

    #[test]
    fn shortcut_caps_are_the_shortcut_label_one_key_at_a_time() {
        let caps = |spec, mac| shortcut_caps_on(spec, mac).iter().map(|c| c.to_string()).collect::<Vec<_>>();
        assert_eq!(caps("cmd-shift-k", false), ["Ctrl", "Shift", "K"]);
        assert_eq!(caps("cmd-shift-k", true), ["\u{2318}", "\u{21e7}", "K"]);
        assert_eq!(caps("alt-space", true), ["\u{2325}", "Space"]);
        assert_eq!(caps("ctrl-enter", true), ["\u{2303}", "\u{21a9}"]);
        assert!(caps("", false).is_empty());
        for spec in ["cmd-n", "cmd-shift-k", "alt-up", "ctrl-alt-delete", "shift-enter", "cmd-,", "escape", "fn-f1"] {
            assert_eq!(caps(spec, false).join("+"), crate::keys::format(spec, false), "{spec} on Windows");
            assert_eq!(caps(spec, true).concat(), crate::keys::format(spec, true), "{spec} on macOS");
        }
    }

    #[test]
    fn editing_keys_follow_each_platform() {
        let (mac, win) = (edit_keys(true), edit_keys(false));
        assert_eq!((win.word_left, win.word_right, win.delete_word_left), ("ctrl-left", "ctrl-right", "ctrl-backspace"));
        assert_eq!((win.line_start, win.delete_line_left), (None, None), "Home and End are the Windows line keys");
        assert_eq!((win.select_all, win.paste, win.copy, win.cut), ("ctrl-a", "ctrl-v", "ctrl-c", "ctrl-x"));
        assert_eq!((mac.word_left, mac.word_right, mac.delete_word_left), ("alt-left", "alt-right", "alt-backspace"));
        assert_eq!((mac.line_start, mac.line_end, mac.delete_line_left), (Some("cmd-left"), Some("cmd-right"), Some("cmd-backspace")));
        assert_eq!((mac.select_line_start, mac.select_line_end), (Some("cmd-shift-left"), Some("cmd-shift-right")));
        assert_eq!((mac.select_all, mac.paste, mac.copy, mac.cut), ("cmd-a", "cmd-v", "cmd-c", "cmd-x"));
    }

    #[test]
    fn clock_times_follow_the_12_or_24_hour_setting() {
        assert_eq!(clock_in(14, 5, true), "14:05");
        assert_eq!(clock_in(14, 5, false), "2:05 PM");
        assert_eq!(clock_in(0, 0, false), "12:00 AM");
        assert_eq!(clock_in(12, 30, false), "12:30 PM");
        assert_eq!(clock_in(9, 0, true), "09:00");
        set_clock_24(Some(false));
        assert_eq!(stamp(Day::Today, 9, 1), "Today 9:01 AM");
        assert_eq!(stamp(Day::Yesterday, 21, 0), "Yesterday 9:00 PM");
        set_clock_24(Some(true));
        assert_eq!(stamp(Day::On("Mon"), 14, 5), "Mon 14:05");
        set_clock_24(None);
    }

    #[test]
    fn relative_times_and_durations_have_one_style() {
        assert_eq!((ago(0).as_str(), ago(2).as_str(), ago(125).as_str(), ago(1500).as_str(), ago(4400).as_str()), ("Now", "2m ago", "2h ago", "Yesterday", "3d ago"));
        assert_eq!((duration(42).as_str(), duration(252).as_str(), duration(3600).as_str(), duration(3900).as_str(), duration(300).as_str()), ("42s", "4m 12s", "1h", "1h 5m", "5m"));
    }

    #[test]
    fn me_reads_the_os_or_the_override() {
        set_me(Some("Jordan Lee"));
        assert_eq!(me(), Me { name: "Jordan Lee".into(), initials: "JL".into() });
        set_me(Some("  "));
        assert_eq!(me().name, "You", "a blank name never draws an empty footer");
        set_me(None);
        let os = me();
        assert!(!os.name.trim().is_empty() && !os.initials.is_empty(), "the OS gives a name: {os:?}");
    }
}

#[cfg(test)]
mod vibrancy_tests {
    use super::*;
    use crate::Theme;
    use gpui::{Hsla, Rgba};

    fn over(top: Hsla, under: Rgba) -> Rgba {
        let (t, a) = (Rgba::from(top), top.a);
        Rgba { r: t.r * a + under.r * (1. - a), g: t.g * a + under.g * (1. - a), b: t.b * a + under.b * (1. - a), a: 1. }
    }

    fn lum(c: Rgba) -> f32 {
        let f = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
    }

    fn contrast(a: Rgba, b: Rgba) -> f32 {
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// O7 (Nov 27 walk): off, the sidebar keeps the theme's own ground; on, whatever the blur shows behind it (white
    /// or black at the extremes), its text-1 and text-2 hold AA and text-3 holds 3:1.
    #[test]
    fn the_vibrant_sidebar_keeps_its_text_readable_over_any_backdrop() {
        for t in [Theme::light(), Theme::dark()] {
            assert_eq!(ground(&t, false), t.sidebar, "{:?}: off is the theme's ground", t.mode);
            let g = ground(&t, true);
            assert!(g.a < 1. && g.a > 0.5, "{:?}: on lets the blur through", t.mode);
            for back in [Rgba { r: 1., g: 1., b: 1., a: 1. }, Rgba { r: 0., g: 0., b: 0., a: 1. }] {
                let under = over(g, back);
                for (name, ink, floor) in [("text1", t.text1, 4.5), ("text2", t.text2, 4.5), ("text3", t.text3, 3.)] {
                    let r = contrast(over(ink, under), under);
                    assert!(r >= floor, "{:?}: {name} on the vibrant sidebar over {back:?} is {r:.2}:1", t.mode);
                }
            }
        }
    }
}
