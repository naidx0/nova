//! The macOS screen: the window list from Core Graphics, xcap for the picture, Accessibility (AXUIElement) for focus,
//! hit tests, named controls, AXPress and the password-field check, enigo for the pointer and keys. Coordinates are
//! points; a Retina capture is twice the window's size, which the core's view already maps. Needs this app to have
//! Accessibility, and Screen Recording for screenshots (System Settings > Privacy & Security); without them a call says
//! which, and asks macOS once to show the grant.
//!
//! Adapted from Pointcast (MIT License, Copyright (c) 2026 Pointcast contributors; THIRD_PARTY_NOTICES.md): its macOS
//! Accessibility backend (`src-tauri/src/computer/macos.rs`), its enigo input (`computer/input.rs`) and its element at a
//! point (`element.rs`). Its modules are private, so the code is copied and adapted, not linked.
use super::*;
use core_foundation::array::{CFArray, CFArrayRef};
use core_foundation::base::{CFRelease, CFType, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringRef};
use enigo::{Axis, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};
use std::ffi::c_void;
use std::time::{Duration, Instant};

type AxRef = *const c_void;

#[repr(C)]
#[derive(Default)]
struct Pair {
    a: f64,
    b: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CgPoint {
    x: f64,
    y: f64,
}

/// kAXValueCGPointType and kAXValueCGSizeType.
const POINT_TYPE: u32 = 1;
const SIZE_TYPE: u32 = 2;
/// How long one question to an app may take before it counts as no answer.
const TIMEOUT_S: f32 = 0.5;
/// One walk of a window's controls: at most this many nodes, this deep, for this long.
const MAX_NODES: usize = 2000;
const MAX_DEPTH: usize = 40;
const WALK: Duration = Duration::from_millis(1500);
/// The longest a focus request waits for the window to come to the front.
const FOCUS_WAIT: Duration = Duration::from_millis(500);
/// The longest control name kept.
const NAME_KEEP: usize = 120;

const NO_ACCESS: &str = "Computer use needs Accessibility: turn this app on in System Settings > Privacy & Security > Accessibility.";
const NO_RECORDING: &str = "Screenshots need Screen Recording: turn this app on in System Settings > Privacy & Security > Screen Recording, then reopen it.";

/// macOS is asked to show each grant once per run of the app.
static ASKED_ACCESS: AtomicBool = AtomicBool::new(false);
static ASKED_RECORDING: AtomicBool = AtomicBool::new(false);

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    static kAXTrustedCheckOptionPrompt: CFStringRef;
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> bool;
    fn AXUIElementCreateSystemWide() -> AxRef;
    fn AXUIElementCreateApplication(pid: i32) -> AxRef;
    fn AXUIElementCopyAttributeValue(el: AxRef, attr: CFStringRef, out: *mut CFTypeRef) -> i32;
    fn AXUIElementSetAttributeValue(el: AxRef, attr: CFStringRef, value: CFTypeRef) -> i32;
    fn AXUIElementCopyActionNames(el: AxRef, out: *mut CFArrayRef) -> i32;
    fn AXUIElementPerformAction(el: AxRef, action: CFStringRef) -> i32;
    fn AXUIElementCopyElementAtPosition(app: AxRef, x: f32, y: f32, out: *mut AxRef) -> i32;
    fn AXUIElementGetPid(el: AxRef, out: *mut i32) -> i32;
    fn AXUIElementSetMessagingTimeout(el: AxRef, seconds: f32) -> i32;
    fn AXValueGetValue(value: CFTypeRef, kind: u32, out: *mut c_void) -> u8;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> CFArrayRef;
    fn CGSessionCopyCurrentDictionary() -> CFDictionaryRef;
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
    fn CGEventCreate(source: *const c_void) -> *const c_void;
    fn CGEventGetLocation(event: *const c_void) -> CgPoint;
}

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

// NSRunningApplication (the bundle id, the name, activation) is AppKit's.
#[link(name = "AppKit", kind = "framework")]
extern "C" {}

pub struct MacScreen;

/// This process may use Accessibility. Asks nothing.
pub fn trusted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

/// What this process may not do yet. Asks nothing. Screen Recording is read once per process by macOS, so a grant
/// shows after the app reopens.
pub fn missing() -> Vec<super::Grant> {
    let mut out = Vec::new();
    if !trusted() {
        out.push(super::Grant::Accessibility);
    }
    if !unsafe { CGPreflightScreenCaptureAccess() } {
        out.push(super::Grant::ScreenRecording);
    }
    out
}

fn access() -> Result<(), String> {
    if trusted() {
        return Ok(());
    }
    if !ASKED_ACCESS.swap(true, Ordering::SeqCst) {
        let prompt = unsafe { CFString::wrap_under_get_rule(kAXTrustedCheckOptionPrompt) };
        let opts =
            CFDictionary::from_CFType_pairs(&[(prompt, CFBoolean::true_value().as_CFType())]);
        unsafe { AXIsProcessTrustedWithOptions(opts.as_concrete_TypeRef()) };
    }
    Err(NO_ACCESS.into())
}

/// What an AX error code means.
fn ax_error(code: i32, doing: &str) -> String {
    match code {
        -25211 => NO_ACCESS.into(),
        -25204 => format!("The app did not answer while {doing}."),
        -25205 | -25206 => format!("That control can't do that ({doing})."),
        -25202 => format!("That control is gone ({doing}): list the elements again."),
        _ => format!("macOS refused {doing} (AX error {code})."),
    }
}

fn owned(r: CFTypeRef) -> Option<CFType> {
    (!r.is_null()).then(|| unsafe { CFType::wrap_under_create_rule(r) })
}

fn key(name: &str) -> CFString {
    CFString::new(name)
}

fn attr(el: &CFType, name: &str) -> Option<CFType> {
    let mut v: CFTypeRef = std::ptr::null();
    let err = unsafe {
        AXUIElementCopyAttributeValue(el.as_CFTypeRef(), key(name).as_concrete_TypeRef(), &mut v)
    };
    if err == 0 {
        owned(v)
    } else {
        None
    }
}

fn set(el: &CFType, name: &str, v: &CFType) -> i32 {
    unsafe {
        AXUIElementSetAttributeValue(
            el.as_CFTypeRef(),
            key(name).as_concrete_TypeRef(),
            v.as_CFTypeRef(),
        )
    }
}

fn perform(el: &CFType, action: &str) -> i32 {
    unsafe { AXUIElementPerformAction(el.as_CFTypeRef(), key(action).as_concrete_TypeRef()) }
}

fn text(el: &CFType, name: &str) -> String {
    attr(el, name)
        .and_then(|v| v.downcast_into::<CFString>())
        .map(|s| s.to_string())
        .unwrap_or_default()
}

/// A boolean attribute, as a CFBoolean or a number.
fn flag(v: CFType) -> Option<bool> {
    if let Some(b) = v.clone().downcast_into::<CFBoolean>() {
        return Some(b.into());
    }
    v.downcast_into::<CFNumber>()
        .and_then(|n| n.to_i64())
        .map(|n| n != 0)
}

fn pair(el: &CFType, name: &str, kind: u32) -> Option<(f64, f64)> {
    let v = attr(el, name)?;
    let mut p = Pair::default();
    let ok = unsafe { AXValueGetValue(v.as_CFTypeRef(), kind, &mut p as *mut Pair as *mut c_void) };
    (ok != 0).then_some((p.a, p.b))
}

fn list(v: CFType) -> Vec<CFType> {
    let Some(arr) = v.downcast_into::<CFArray>() else {
        return vec![];
    };
    arr.iter()
        .filter(|p| !p.is_null())
        .map(|p| unsafe { CFType::wrap_under_get_rule(*p) })
        .collect()
}

fn children(el: &CFType) -> Vec<CFType> {
    attr(el, "AXChildren").map(list).unwrap_or_default()
}

fn actions(el: &CFType) -> Vec<String> {
    let mut names: CFArrayRef = std::ptr::null();
    let err = unsafe { AXUIElementCopyActionNames(el.as_CFTypeRef(), &mut names) };
    let got = if err == 0 {
        owned(names as CFTypeRef)
    } else {
        None
    };
    got.map(list)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|a| a.downcast_into::<CFString>())
        .map(|s| s.to_string())
        .collect()
}

fn pid_of(el: &CFType) -> Option<u32> {
    let mut pid = 0i32;
    let err = unsafe { AXUIElementGetPid(el.as_CFTypeRef(), &mut pid) };
    (err == 0 && pid > 0).then_some(pid as u32)
}

fn app_element(pid: u32) -> Option<CFType> {
    let app = owned(unsafe { AXUIElementCreateApplication(pid as i32) })?;
    unsafe { AXUIElementSetMessagingTimeout(app.as_CFTypeRef(), TIMEOUT_S) };
    Some(app)
}

fn system() -> Option<CFType> {
    let wide = owned(unsafe { AXUIElementCreateSystemWide() })?;
    unsafe { AXUIElementSetMessagingTimeout(wide.as_CFTypeRef(), TIMEOUT_S) };
    Some(wide)
}

/// Pointcast's plain words for an AX role.
fn ax_role(role: &str) -> &'static str {
    match role {
        "AXButton" => "button",
        "AXLink" => "link",
        "AXTextField" | "AXTextArea" | "AXSearchField" => "text field",
        "AXComboBox" | "AXPopUpButton" | "AXMenuButton" => "dropdown",
        "AXCheckBox" => "checkbox",
        "AXRadioButton" => "radio button",
        "AXMenuItem" | "AXMenuBarItem" => "menu item",
        "AXMenu" => "menu",
        "AXMenuBar" => "menu bar",
        "AXTabGroup" => "tab bar",
        "AXImage" => "image",
        "AXHeading" => "heading",
        "AXStaticText" => "text",
        "AXSlider" => "slider",
        "AXIncrementor" => "spinner",
        "AXProgressIndicator" | "AXBusyIndicator" => "progress bar",
        "AXList" => "list",
        "AXOutline" => "tree",
        "AXTable" | "AXGrid" => "table",
        "AXRow" => "row",
        "AXCell" => "cell",
        "AXColumn" => "column",
        "AXToolbar" => "toolbar",
        "AXScrollBar" => "scroll bar",
        "AXDisclosureTriangle" => "disclosure triangle",
        "AXSplitter" => "separator",
        "AXValueIndicator" => "handle",
        "AXColorWell" => "color well",
        "AXDateField" => "date field",
        "AXHelpTag" => "tooltip",
        "AXWindow" | "AXSheet" | "AXDrawer" => "window",
        "AXApplication" | "AXSystemWide" => "app",
        "AXGroup" | "AXRadioGroup" | "AXSplitGroup" | "AXLayoutArea" | "AXLayoutItem" => "group",
        "AXScrollArea" => "pane",
        "AXWebArea" => "document",
        _ => "control",
    }
}

fn tidy(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(NAME_KEEP)
        .collect()
}

/// A control as the core sees it. A label's words are its AXValue; a password field's value is never read.
fn element(el: &CFType) -> Element {
    let role = text(el, "AXRole");
    let secure = role == "AXSecureTextField" || text(el, "AXSubrole") == "AXSecureTextField";
    let label = role == "AXStaticText";
    let name = ["AXTitle", "AXDescription", "AXValue", "AXPlaceholderValue"]
        .iter()
        .filter(|a| **a != "AXValue" || label)
        .map(|a| text(el, a))
        .find(|s| !s.trim().is_empty())
        .unwrap_or_default();
    let (x, y) = pair(el, "AXPosition", POINT_TYPE).unwrap_or_default();
    let (w, h) = pair(el, "AXSize", SIZE_TYPE).unwrap_or_default();
    Element {
        name: tidy(&name),
        role: if secure {
            "password field".into()
        } else {
            ax_role(&role).into()
        },
        x: x.round() as i32,
        y: y.round() as i32,
        w: w.round() as i32,
        h: h.round() as i32,
        enabled: attr(el, "AXEnabled").and_then(flag).unwrap_or(true),
    }
}

/// The controls under a window in document order, within the node, depth and time limits; `f` stops the walk by
/// returning true.
fn walk(win: &CFType, mut f: impl FnMut(&CFType) -> bool) {
    let started = Instant::now();
    let mut stack: Vec<(CFType, usize)> = children(win).into_iter().rev().map(|k| (k, 1)).collect();
    let mut seen = 0;
    while let Some((el, depth)) = stack.pop() {
        if seen >= MAX_NODES || started.elapsed() > WALK {
            return;
        }
        seen += 1;
        if f(&el) {
            return;
        }
        if depth < MAX_DEPTH {
            stack.extend(children(&el).into_iter().rev().map(|k| (k, depth + 1)));
        }
    }
}

/// The app's window that is `w`: same frame (and title, when two share one).
fn ax_window(app: &CFType, w: &Win) -> Option<CFType> {
    let wins = attr(app, "AXWindows").map(list).unwrap_or_default();
    let near = |a: f64, b: i64| (a.round() as i64 - b).abs() <= 2;
    let same = |e: &CFType| match (
        pair(e, "AXPosition", POINT_TYPE),
        pair(e, "AXSize", SIZE_TYPE),
    ) {
        (Some((x, y)), Some((ww, hh))) => {
            near(x, w.x as i64)
                && near(y, w.y as i64)
                && near(ww, w.w as i64)
                && near(hh, w.h as i64)
        }
        _ => false,
    };
    let titled = |e: &CFType| !w.title.is_empty() && text(e, "AXTitle") == w.title;
    wins.iter()
        .find(|e| same(e) && titled(e))
        .or_else(|| wins.iter().find(|e| same(e)))
        .cloned()
}

fn window_of(w: &Win) -> Result<CFType, String> {
    access()?;
    let app = app_element(w.pid).ok_or("That app closed")?;
    ax_window(&app, w)
        .ok_or_else(|| format!("{} did not show that window to Accessibility", w.app()))
}

/// A window on screen as the window server lists it.
struct CgWin {
    id: u64,
    pid: u32,
    owner: String,
    title: String,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    layer: i64,
    alpha: f64,
}

impl CgWin {
    fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w as i32 && y < self.y + self.h as i32
    }
}

fn get(d: &CFDictionary, k: &str) -> Option<CFType> {
    let k = CFString::new(k);
    d.find(k.as_CFTypeRef())
        .map(|v| unsafe { CFType::wrap_under_get_rule(*v) })
}

fn num(d: &CFDictionary, k: &str) -> Option<f64> {
    get(d, k)
        .and_then(|v| v.downcast::<CFNumber>())
        .and_then(|n| n.to_f64())
}

/// Every window on screen, front to back (minimised ones are off screen and left out).
fn cg_windows() -> Vec<CgWin> {
    // kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements.
    let raw = unsafe { CGWindowListCopyWindowInfo(1 | 16, 0) };
    if raw.is_null() {
        return vec![];
    }
    let all: CFArray = unsafe { CFArray::wrap_under_create_rule(raw) };
    let txt = |d: &CFDictionary, k: &str| {
        get(d, k)
            .and_then(|v| v.downcast::<CFString>())
            .map(|s| s.to_string())
    };
    all.iter()
        .filter_map(|item| {
            let d: CFDictionary = unsafe { CFDictionary::wrap_under_get_rule((*item).cast()) };
            let b = get(&d, "kCGWindowBounds")?.downcast::<CFDictionary>()?;
            let at = |k: &str| num(&b, k).unwrap_or(0.0).round();
            Some(CgWin {
                id: num(&d, "kCGWindowNumber")? as u64,
                pid: num(&d, "kCGWindowOwnerPID")? as u32,
                owner: txt(&d, "kCGWindowOwnerName").unwrap_or_default(),
                title: txt(&d, "kCGWindowName").unwrap_or_default(),
                x: at("X") as i32,
                y: at("Y") as i32,
                w: at("Width").max(0.0) as u32,
                h: at("Height").max(0.0) as u32,
                layer: num(&d, "kCGWindowLayer").unwrap_or(0.0) as i64,
                alpha: num(&d, "kCGWindowAlpha").unwrap_or(1.0),
            })
        })
        .collect()
}

/// The executable's file name of a process.
fn exe_name(pid: u32) -> Option<String> {
    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let n = unsafe { libc::proc_pidpath(pid as i32, buf.as_mut_ptr().cast(), buf.len() as u32) };
    if n <= 0 {
        return None;
    }
    let path = String::from_utf8_lossy(&buf[..n as usize]).into_owned();
    Path::new(&path)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
}

/// The running app's bundle id and name (NSRunningApplication).
fn running_app(pid: u32) -> (String, String) {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    objc2::rc::autoreleasepool(|_| unsafe {
        let app: *mut AnyObject = msg_send![class!(NSRunningApplication), runningApplicationWithProcessIdentifier: pid as i32];
        if app.is_null() {
            return Default::default();
        }
        // An NSString is a CFString.
        let s = |o: *mut AnyObject| {
            if o.is_null() {
                String::new()
            } else {
                CFString::wrap_under_get_rule(o as CFStringRef).to_string()
            }
        };
        let id: *mut AnyObject = msg_send![app, bundleIdentifier];
        let name: *mut AnyObject = msg_send![app, localizedName];
        (s(id), s(name))
    })
}

/// Ask the app to activate with all its windows (NSRunningApplication).
fn activate(pid: u32) {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    objc2::rc::autoreleasepool(|_| unsafe {
        let app: *mut AnyObject = msg_send![class!(NSRunningApplication), runningApplicationWithProcessIdentifier: pid as i32];
        if !app.is_null() {
            // NSApplicationActivateAllWindows | NSApplicationActivateIgnoringOtherApps.
            let _: bool = msg_send![app, activateWithOptions: 3usize];
        }
    })
}

/// The app in front: as Accessibility names it, else the owner of the frontmost window.
fn front_pid() -> Option<u32> {
    system()
        .and_then(|s| attr(&s, "AXFocusedApplication"))
        .and_then(|a| pid_of(&a))
        .or_else(|| {
            cg_windows()
                .into_iter()
                .find(|c| c.layer == 0)
                .map(|c| c.pid)
        })
}

fn session() -> Option<CFDictionary> {
    let raw = unsafe { CGSessionCopyCurrentDictionary() };
    (!raw.is_null()).then(|| unsafe { CFDictionary::wrap_under_create_rule(raw) })
}

/// Secure keyboard entry is on for the app in front (a password field has the keys), or for an app macOS will not name.
fn secure_input_in(front: Option<u32>) -> bool {
    if unsafe { IsSecureEventInputEnabled() } == 0 {
        return false;
    }
    match session().and_then(|d| num(&d, "kCGSSessionSecureInputPID")) {
        Some(pid) => front == Some(pid as u32),
        None => true,
    }
}

fn enigo() -> Result<Enigo, String> {
    access()?;
    Enigo::new(&Settings {
        open_prompt_to_get_permissions: false,
        ..Settings::default()
    })
    .map_err(|e| format!("Synthetic input is not available: {e}"))
}

fn ok<T, E: std::fmt::Display>(r: Result<T, E>) -> Result<T, String> {
    r.map_err(|e| e.to_string())
}

/// A virtual-key code (`parse_keys`) as the Mac key.
fn mac_key(vk: u16) -> Result<Key, String> {
    const F: [Key; 20] = [
        Key::F1,
        Key::F2,
        Key::F3,
        Key::F4,
        Key::F5,
        Key::F6,
        Key::F7,
        Key::F8,
        Key::F9,
        Key::F10,
        Key::F11,
        Key::F12,
        Key::F13,
        Key::F14,
        Key::F15,
        Key::F16,
        Key::F17,
        Key::F18,
        Key::F19,
        Key::F20,
    ];
    Ok(match vk {
        0x10 => Key::Shift,
        0x11 => Key::Control,
        0x12 => Key::Option,
        CMD => Key::Meta,
        0x0D => Key::Return,
        0x09 => Key::Tab,
        0x1B => Key::Escape,
        0x08 => Key::Backspace,
        0x2E => Key::Delete,
        // The Mac keyboard's key where a PC's Insert is.
        0x2D => Key::Help,
        0x24 => Key::Home,
        0x23 => Key::End,
        0x21 => Key::PageUp,
        0x22 => Key::PageDown,
        0x26 => Key::UpArrow,
        0x28 => Key::DownArrow,
        0x25 => Key::LeftArrow,
        0x27 => Key::RightArrow,
        0x20 => Key::Space,
        0xBD => Key::Unicode('-'),
        0xBB => Key::Unicode('='),
        0xBC => Key::Unicode(','),
        0xBE => Key::Unicode('.'),
        0xBF => Key::Unicode('/'),
        0x30..=0x39 | 0x41..=0x5A => Key::Unicode((vk as u8 as char).to_ascii_lowercase()),
        0x70..=0x83 => F[(vk - 0x70) as usize],
        _ => return Err("That key is not on a Mac keyboard".into()),
    })
}

fn mouse_button(b: Button) -> enigo::Button {
    match b {
        Button::Left => enigo::Button::Left,
        Button::Right => enigo::Button::Right,
        Button::Middle => enigo::Button::Middle,
    }
}

/// Press the keys in order, then let them go in reverse, whatever happened: none is left held down.
fn chord(e: &mut Enigo, combo: &[u16], hold: Option<Duration>) -> Result<(), String> {
    let keys = combo
        .iter()
        .map(|k| mac_key(*k))
        .collect::<Result<Vec<_>, _>>()?;
    let mut down = vec![];
    let mut r = Ok(());
    for k in &keys {
        r = ok(e.key(*k, Direction::Press));
        if r.is_err() {
            break;
        }
        down.push(*k);
    }
    if r.is_ok() {
        if let Some(d) = hold {
            std::thread::sleep(d);
        }
    }
    for k in down.iter().rev() {
        let _ = e.key(*k, Direction::Release);
    }
    r
}

impl Screen for MacScreen {
    /// Locked when the screen is locked or another person has the console; a session macOS will not describe counts as
    /// locked.
    fn locked(&self) -> bool {
        let Some(d) = session() else {
            return true;
        };
        let f = |k: &str| get(&d, k).and_then(flag);
        f("CGSSessionScreenIsLocked") == Some(true) || f("kCGSSessionOnConsoleKey") == Some(false)
    }

    fn windows(&self) -> Result<Vec<Win>, String> {
        let mut apps: HashMap<u32, (String, String, String, Option<CFType>)> = HashMap::new();
        let mut out = vec![];
        for c in cg_windows() {
            if c.layer != 0 || c.alpha <= 0.0 || c.w == 0 || c.h == 0 {
                continue;
            }
            let (exe, publisher, product, app) = apps.entry(c.pid).or_insert_with(|| {
                let (bundle, name) = running_app(c.pid);
                let exe = exe_name(c.pid).unwrap_or_else(|| c.owner.clone());
                let name = if name.trim().is_empty() {
                    c.owner.clone()
                } else {
                    name
                };
                (
                    exe,
                    bundle,
                    name,
                    trusted().then(|| app_element(c.pid)).flatten(),
                )
            });
            let mut w = Win {
                id: c.id,
                pid: c.pid,
                exe: exe.clone(),
                publisher: publisher.clone(),
                product: product.clone(),
                title: c.title,
                x: c.x,
                y: c.y,
                w: c.w,
                h: c.h,
                minimized: false,
            };
            // Without Screen Recording the window server hides other apps' titles; Accessibility still says them, and the
            // hidden list matches titles.
            if w.title.is_empty() {
                if let Some(t) = app.as_ref().and_then(|a| ax_window(a, &w)) {
                    w.title = text(&t, "AXTitle");
                }
            }
            out.push(w);
        }
        Ok(out)
    }

    fn capture(&self, target: &Win) -> Result<Frame, String> {
        if !unsafe { CGPreflightScreenCaptureAccess() } {
            if !ASKED_RECORDING.swap(true, Ordering::SeqCst) {
                unsafe { CGRequestScreenCaptureAccess() };
            }
            return Err(NO_RECORDING.into());
        }
        let w = xcap::Window::all()
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|w| w.id().ok() == Some(target.id as u32))
            .ok_or("That window closed")?;
        let img = w.capture_image().map_err(|e| e.to_string())?;
        let (fw, fh) = img.dimensions();
        Ok(Frame {
            rgba: img.into_raw(),
            w: fw,
            h: fh,
        })
    }

    fn focus(&self, w: &Win) -> Result<(), String> {
        access()?;
        let app = app_element(w.pid).ok_or("That app closed")?;
        let win = ax_window(&app, w);
        let yes = CFBoolean::true_value().as_CFType();
        if let Some(win) = &win {
            if attr(win, "AXMinimized").and_then(flag) == Some(true) {
                set(win, "AXMinimized", &CFBoolean::false_value().as_CFType());
            }
        }
        // Accessibility's frontmost, then the app asked to activate: macOS 14 and later can ignore either from an app in
        // the background, so the core checks what is in front afterwards.
        set(&app, "AXFrontmost", &yes);
        activate(w.pid);
        if let Some(win) = &win {
            perform(win, "AXRaise");
            set(win, "AXMain", &yes);
        }
        let until = Instant::now() + FOCUS_WAIT;
        while self.foreground() != Some(w.id) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    }

    /// The window under a point, as Accessibility hit-tests it (windows that let clicks through are not in the way),
    /// then the frontmost window of that app holding the point.
    fn hit(&self, x: i32, y: i32) -> Option<u64> {
        let wide = system()?;
        let mut at: AxRef = std::ptr::null();
        let err = unsafe {
            AXUIElementCopyElementAtPosition(wide.as_CFTypeRef(), x as f32, y as f32, &mut at)
        };
        let el = if err == 0 { owned(at)? } else { return None };
        let pid = pid_of(&el)?;
        cg_windows()
            .into_iter()
            .find(|c| c.pid == pid && c.alpha > 0.0 && c.contains(x, y))
            .map(|c| c.id)
    }

    fn foreground(&self) -> Option<u64> {
        let pid = front_pid()?;
        cg_windows()
            .into_iter()
            .find(|c| c.pid == pid && c.layer == 0 && c.alpha > 0.0)
            .map(|c| c.id)
    }

    fn cursor(&self) -> Option<(i32, i32)> {
        let e = unsafe { CGEventCreate(std::ptr::null()) };
        if e.is_null() {
            return None;
        }
        let p = unsafe { CGEventGetLocation(e) };
        unsafe { CFRelease(e) };
        Some((p.x.round() as i32, p.y.round() as i32))
    }

    fn send(&self, input: &Input) -> Result<(), String> {
        let mut e = enigo()?;
        match input {
            Input::Click {
                x,
                y,
                button,
                count,
                mods,
            } => {
                ok(e.move_mouse(*x, *y, Coordinate::Abs))?;
                let mods = mods
                    .iter()
                    .map(|k| mac_key(*k))
                    .collect::<Result<Vec<_>, _>>()?;
                let mut down = vec![];
                let mut r = Ok(());
                for k in &mods {
                    r = ok(e.key(*k, Direction::Press));
                    if r.is_err() {
                        break;
                    }
                    down.push(*k);
                }
                if r.is_ok() {
                    // One Enigo sends the clicks, so macOS counts them as a double or triple click.
                    for _ in 0..(*count).max(1) {
                        r = ok(e.button(mouse_button(*button), Direction::Click));
                        if r.is_err() {
                            break;
                        }
                    }
                }
                for k in down.iter().rev() {
                    let _ = e.key(*k, Direction::Release);
                }
                r
            }
            Input::Move { x, y } => ok(e.move_mouse(*x, *y, Coordinate::Abs)),
            Input::Drag { from, to } => {
                ok(e.move_mouse(from.0, from.1, Coordinate::Abs))?;
                ok(e.button(enigo::Button::Left, Direction::Press))?;
                // A few steps so apps that track the drag see it move; the button is let go whatever happened.
                let mut r = Ok(());
                for i in 1..=8 {
                    let t = i as f64 / 8.0;
                    let x = from.0 + ((to.0 - from.0) as f64 * t) as i32;
                    let y = from.1 + ((to.1 - from.1) as f64 * t) as i32;
                    r = ok(e.move_mouse(x, y, Coordinate::Abs));
                    if r.is_err() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(12));
                }
                let up = ok(e.button(enigo::Button::Left, Direction::Release));
                r.and(up)
            }
            Input::Scroll { x, y, dx, dy } => {
                ok(e.move_mouse(*x, *y, Coordinate::Abs))?;
                if *dy != 0 {
                    ok(e.scroll(*dy, Axis::Vertical))?;
                }
                if *dx != 0 {
                    ok(e.scroll(*dx, Axis::Horizontal))?;
                }
                Ok(())
            }
            Input::Text(t) => {
                // Lines are typed as text and joined with Return (enigo would put a zero-width space before a newline).
                for (i, line) in t.split('\n').enumerate() {
                    if i > 0 {
                        ok(e.key(Key::Return, Direction::Click))?;
                    }
                    let line = line.replace('\r', "");
                    if !line.is_empty() {
                        ok(e.text(&line))?;
                    }
                }
                Ok(())
            }
            Input::Keys { combo, repeat } => {
                for _ in 0..*repeat {
                    chord(&mut e, combo, None)?;
                }
                Ok(())
            }
            Input::Hold { combo, ms } => chord(&mut e, combo, Some(Duration::from_millis(*ms))),
        }
    }

    fn elements(&self, w: &Win) -> Result<Vec<Element>, String> {
        let win = window_of(w)?;
        let mut out = vec![];
        walk(&win, |el| {
            let e = element(el);
            // Controls scrolled out of the window are not on screen.
            let inside = e.x < w.x + w.w as i32
                && e.y < w.y + w.h as i32
                && e.x + e.w > w.x
                && e.y + e.h > w.y;
            if inside {
                out.push(e);
            }
            false
        });
        Ok(out)
    }

    fn focused_is_password(&self) -> bool {
        // Unknown counts as a password field: never type into what cannot be checked.
        let front = front_pid();
        if secure_input_in(front) {
            return true;
        }
        let focused = system()
            .and_then(|s| attr(&s, "AXFocusedUIElement"))
            .or_else(|| {
                front
                    .and_then(app_element)
                    .and_then(|a| attr(&a, "AXFocusedUIElement"))
            });
        match focused {
            Some(el) => {
                text(&el, "AXRole") == "AXSecureTextField"
                    || text(&el, "AXSubrole") == "AXSecureTextField"
            }
            None => true,
        }
    }

    fn press(&self, w: &Win, target: &Element) -> Result<bool, String> {
        let win = window_of(w)?;
        let mut found = None;
        walk(&win, |el| {
            let hit = element(el) == *target;
            if hit {
                found = Some(el.clone());
            }
            hit
        });
        let Some(el) = found else {
            return Ok(false);
        };
        if !actions(&el).iter().any(|a| a == "AXPress") {
            return Ok(false);
        }
        match perform(&el, "AXPress") {
            0 => Ok(true),
            err => Err(ax_error(err, "pressing it")),
        }
    }
}

/// The OS layer against a window the test makes in a child process (`osascript` running AppKit, so the window has its
/// own main thread): it is listed with its process, its controls are named, and its button is pressed through
/// Accessibility, which moves no pointer and types nothing. Nothing outside that window is touched. Without the
/// Accessibility grant, or on a locked screen, it says so in one line and returns. With `SEQ_CU_REAL=1` it also brings
/// the window forward, clicks the button with the real pointer and types into its field, like the Windows test: run
/// that by hand.
#[cfg(test)]
mod real {
    use super::*;

    const TITLE: &str = "Computer use test window";

    /// The child: a small window with a button and a field for 20 s at most. Its log gets `ready`, then `pressed` per
    /// press.
    const CHILD: &str = r#"
ObjC.import('Cocoa');
function run(argv) {
  const log = argv[0];
  const say = (s) => {
    const prev = $.NSString.stringWithContentsOfFileEncodingError(log, $.NSUTF8StringEncoding, null);
    $((prev.isNil() ? '' : prev.js) + s + '\n').writeToFileAtomicallyEncodingError(log, true, $.NSUTF8StringEncoding, null);
  };
  ObjC.registerSubclass({ name: 'SeqCuTarget', methods: { 'press:': { types: ['void', ['id']], implementation: () => say('pressed') } } });
  const app = $.NSApplication.sharedApplication;
  app.setActivationPolicy($.NSApplicationActivationPolicyAccessory);
  const win = $.NSWindow.alloc.initWithContentRectStyleMaskBackingDefer($.NSMakeRect(160, 160, 320, 160), $.NSWindowStyleMaskTitled, $.NSBackingStoreBuffered, false);
  win.title = argv[1];
  win.animationBehavior = 2; // NSWindowAnimationBehaviorNone: listed at its real size at once
  const button = $.NSButton.alloc.initWithFrame($.NSMakeRect(100, 20, 120, 32));
  button.title = 'Press me';
  button.bezelStyle = $.NSBezelStyleRounded;
  button.target = $.SeqCuTarget.alloc.init;
  button.action = 'press:';
  const field = $.NSTextField.alloc.initWithFrame($.NSMakeRect(40, 90, 240, 24));
  field.placeholderString = 'Notes';
  win.contentView.addSubview(button);
  win.contentView.addSubview(field);
  app.finishLaunching;
  win.orderFrontRegardless;
  say('ready');
  const end = $.NSDate.dateWithTimeIntervalSinceNow(20);
  while (end.timeIntervalSinceNow > 0) {
    const ev = app.nextEventMatchingMaskUntilDateInModeDequeue($.NSEventMaskAny, $.NSDate.dateWithTimeIntervalSinceNow(0.05), $.NSDefaultRunLoopMode, true);
    if (!ev.isNil()) app.sendEvent(ev);
  }
}
"#;

    /// Wait up to `ms` for `f`, looking every 50 ms.
    fn until(ms: u64, mut f: impl FnMut() -> bool) -> bool {
        let end = Instant::now() + Duration::from_millis(ms);
        loop {
            if f() {
                return true;
            }
            if Instant::now() > end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn the_os_layer_sees_and_presses_only_a_window_the_test_made() {
        if !trusted() {
            eprintln!("skipped: this process has no Accessibility grant (System Settings > Privacy & Security > Accessibility)");
            return;
        }
        if MacScreen.locked() {
            eprintln!("skipped: the screen is locked");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("window.js");
        let logf = dir.path().join("window.log");
        std::fs::write(&script, CHILD).unwrap();
        let mut cmd = std::process::Command::new("/usr/bin/osascript");
        cmd.args(["-l", "JavaScript"])
            .arg(&script)
            .arg(&logf)
            .arg(TITLE);
        sequence_core::process::hide_console(&mut cmd);
        let mut child = cmd.spawn().unwrap();
        let read = || std::fs::read_to_string(&logf).unwrap_or_default();
        let s = MacScreen;
        let mut found = None;
        let listed = until(10_000, || {
            found = read()
                .contains("ready")
                .then(|| s.windows().ok())
                .flatten()
                .and_then(|ws| ws.into_iter().find(|w| w.pid == child.id()));
            found.is_some()
        });
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            assert!(listed, "the test window is listed: {}", read());
            let w = found.clone().unwrap();
            // Every call below names this window, which this test's own child made.
            assert_eq!(w.pid, child.id());
            // The 320 by 160 content and its title bar.
            assert!(w.w == 320 && w.h > 160, "{w:?}");
            assert_eq!(w.exe, "osascript");
            assert_eq!(
                w.title, TITLE,
                "the title, from Accessibility when Screen Recording is off"
            );
            let els = s.elements(&w).unwrap();
            let button = els
                .iter()
                .find(|e| e.role == "button" && e.name == "Press me")
                .unwrap_or_else(|| panic!("the button is named: {els:?}"))
                .clone();
            assert!(button.enabled);
            assert!(
                els.iter()
                    .any(|e| e.role == "text field" && e.name == "Notes"),
                "the field is named by its placeholder: {els:?}"
            );
            let (bx, by) = (button.x + button.w / 2, button.y + button.h / 2);
            assert!(
                w.x <= bx && bx < w.x + w.w as i32 && w.y <= by && by < w.y + w.h as i32,
                "{button:?} lies in {w:?}"
            );
            assert!(s.press(&w, &button).unwrap(), "AXPress pressed it");
            assert!(until(3000, || read().contains("pressed")), "{}", read());
            // Negative control: a control that is not in the window is not pressed.
            let gone = Element {
                name: "Not here".into(),
                ..button.clone()
            };
            assert!(!s.press(&w, &gone).unwrap());
            assert_eq!(read().matches("pressed").count(), 1);
            if unsafe { CGPreflightScreenCaptureAccess() } {
                let f = s.capture(&w).unwrap();
                assert!(f.w >= w.w && f.h >= w.h, "{}x{}", f.w, f.h);
            } else {
                eprintln!("capture not checked: no Screen Recording grant");
            }
            // Opt-in: these move the real pointer and type on the real keyboard.
            if std::env::var_os("SEQ_CU_REAL").is_none() {
                return;
            }
            let before = s.cursor();
            s.focus(&w).unwrap();
            assert_eq!(s.foreground(), Some(w.id));
            assert_eq!(
                s.hit(bx, by),
                Some(w.id),
                "the button's centre is the test window"
            );
            assert_ne!(s.hit(w.x - 50, w.y - 50), Some(w.id));
            s.send(&Input::Click {
                x: bx,
                y: by,
                button: Button::Left,
                count: 1,
                mods: vec![],
            })
            .unwrap();
            assert!(
                until(3000, || read().matches("pressed").count() == 2),
                "{}",
                read()
            );
            let field = els.iter().find(|e| e.name == "Notes").unwrap();
            s.send(&Input::Click {
                x: field.x + field.w / 2,
                y: field.y + field.h / 2,
                button: Button::Left,
                count: 1,
                mods: vec![],
            })
            .unwrap();
            assert!(!s.focused_is_password());
            s.send(&Input::Text("hi!".into())).unwrap();
            let typed = || {
                let win = window_of(&w).unwrap();
                let mut v = String::new();
                walk(&win, |el| {
                    let hit = text(el, "AXPlaceholderValue") == "Notes";
                    if hit {
                        v = text(el, "AXValue");
                    }
                    hit
                });
                v
            };
            assert!(until(3000, || typed().contains("hi!")), "{}", typed());
            if let Some((x, y)) = before {
                let _ = s.send(&Input::Move { x, y });
            }
        }));
        let _ = child.kill();
        let _ = child.wait();
        if let Err(e) = r {
            std::panic::resume_unwind(e);
        }
    }
}
