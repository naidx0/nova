//! Working in a window of a Mac by what its program tells a screen reader: its parts are read, pressed and written in the
//! background. No mouse, and nothing comes to the front.

use std::cell::RefCell;
use std::ffi::{c_char, c_void};
use std::sync::LazyLock;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol};
use objc2_core_graphics::CGEvent;
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};

use super::see::{self, Seen};
use crate::line::{Line, No, Step};
use crate::reach::{NEEDS_PERSON, Part, Picture, Press, Reach, Role, code};
use crate::words::{number, pick, short};
use crate::{Room, WindowId};

/// An element as the system hands it out. It can be gone at any time; then every question to it fails.
type It = Retained<NSObject>;
type Names = NSArray<NSString>;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementCreateApplication(process: i32) -> *mut NSObject;
    fn AXUIElementSetMessagingTimeout(it: &NSObject, seconds: f32) -> i32;
    fn AXUIElementCopyAttributeValue(it: &NSObject, what: &NSString, to: *mut *mut NSObject) -> i32;
    fn AXUIElementCopyMultipleAttributeValues(it: &NSObject, what: &Names, how: u32, to: *mut *mut NSObject) -> i32;
    fn AXUIElementIsAttributeSettable(it: &NSObject, what: &NSString, can: *mut u8) -> i32;
    fn AXUIElementSetAttributeValue(it: &NSObject, what: &NSString, to: &NSObject) -> i32;
    fn AXUIElementPerformAction(it: &NSObject, what: &NSString) -> i32;
    fn AXIsProcessTrustedWithOptions(how: &NSDictionary<NSString, NSNumber>) -> bool;
    fn AXValueGetValue(it: &NSObject, kind: u32, to: *mut c_void) -> bool;
    safe fn AXUIElementGetTypeID() -> usize;
    safe fn AXValueGetTypeID() -> usize;
    fn AXValueCreate(kind: u32, from: *const c_void) -> *mut NSObject;
    fn CFGetTypeID(it: &NSObject) -> usize;
    fn dlsym(among: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// More parts than this no agent reads. The rest is said to be left out.
const MOST: usize = 5_000;
const REACTS: Duration = Duration::from_millis(60);
/// All that is asked of each element, in one question.
const ASKED: &str = "AXRole AXSubrole AXTitle AXDescription AXValue AXPlaceholderValue AXEnabled AXFocused AXSelected \
                     AXExpanded AXPosition AXSize AXTitleUIElement AXChildren";

/// What a Mac calls the keys that are named in `reach`.
const CODES: [u16; 15] = [36, 48, 53, 51, 117, 49, 126, 125, 123, 124, 115, 119, 116, 121, 120];

/// Whether the person lets Nova work in other programs. `asks`: the system asks them.
pub fn may(asks: bool) -> bool {
    let how = NSString::from_str("AXTrustedCheckOptionPrompt");
    // SAFETY: a question.
    unsafe { AXIsProcessTrustedWithOptions(&NSDictionary::from_slices(&[&*how], &[&*NSNumber::new_bool(asks)])) }
}

fn get(it: &NSObject, what: &str) -> Option<It> {
    let mut to = std::ptr::null_mut();
    // SAFETY: what comes is ours to let go, and none comes when it says no.
    unsafe {
        AXUIElementCopyAttributeValue(it, &NSString::from_str(what), &mut to);
        Retained::from_raw(to)
    }
}

fn set(it: &NSObject, what: &str, to: &NSObject) -> bool {
    // SAFETY: one that is gone says so.
    unsafe { AXUIElementSetAttributeValue(it, &NSString::from_str(what), to) == 0 }
}

fn words(it: &NSObject) -> String {
    let number = || Some(it.downcast_ref::<NSNumber>()?.stringValue().to_string());
    it.downcast_ref::<NSString>().map(NSString::to_string).or_else(number).unwrap_or_default()
}

fn text(it: &NSObject, what: &str) -> String {
    get(it, what).map(|it| words(&it)).unwrap_or_default()
}

fn list(it: Option<It>) -> Vec<It> {
    let all = it.and_then(|it| it.downcast::<NSArray>().ok());
    // SAFETY: a list of the system holds objects.
    all.map_or(vec![], |all| unsafe { Retained::cast_unchecked::<NSArray<NSObject>>(all) }.to_vec())
}

/// Two numbers: a place, or a size.
fn pair(it: &It, kind: u32) -> Option<(f64, f64)> {
    let mut two = [0f64; 2];
    // SAFETY: it looks at the kind before it writes, and both kinds are two of these.
    let done = unsafe { CFGetTypeID(it) == AXValueGetTypeID() && AXValueGetValue(it, kind, two.as_mut_ptr().cast()) };
    done.then_some((two[0], two[1]))
}

/// `seconds`: one that hangs is not waited for.
fn program(process: i32, seconds: f32) -> Option<It> {
    // SAFETY: what comes is ours to let go, and the time is a wish.
    unsafe {
        let it = Retained::from_raw(AXUIElementCreateApplication(process))?;
        AXUIElementSetMessagingTimeout(&it, seconds);
        Some(it)
    }
}

fn windows(program: &NSObject) -> impl Iterator<Item = It> + use<> {
    list(get(program, "AXWindows")).into_iter()
}

/// The number of a window, by which it was lent. The system has no public way to ask, so this one may be missing some day,
/// and then no window is found.
fn number_of(it: &NSObject) -> Option<WindowId> {
    type Tells = unsafe extern "C" fn(&NSObject, *mut u32) -> i32;
    static TELLS: LazyLock<Option<Tells>> = LazyLock::new(|| {
        // SAFETY: among all that is loaded (-2). What has this name has this form.
        unsafe { std::mem::transmute(dlsym(-2isize as *mut c_void, c"_AXUIElementGetWindow".as_ptr())) }
    });
    let mut number = 0;
    // SAFETY: a question.
    (unsafe { (*TELLS)?(it, &mut number) } == 0).then_some(WindowId(number as usize))
}

/// What a program calls its windows, when Nova may ask it.
pub fn titles(process: i32) -> Vec<(WindowId, String)> {
    let all = may(false).then_some(process).and_then(|it| program(it, 0.2)).map(|it| windows(&it));
    all.into_iter().flatten().filter_map(|it| Some((number_of(&it)?, text(&it, "AXTitle")))).collect()
}

/// Whether it was put into the Dock, and is not only on another desktop.
pub fn is_small(it: &Seen) -> bool {
    let all = may(false).then_some(it.process).and_then(|it| program(it, 0.2)).map(|it| windows(&it));
    let one = all.into_iter().flatten().find(|one| number_of(one) == Some(it.id));
    one.is_some_and(|it| text(&it, "AXMinimized") == "1")
}

/// So many letters from there.
fn range(from: usize, long: usize) -> Option<It> {
    // SAFETY: the fourth kind is two of these, and what comes is ours to let go.
    unsafe { Retained::from_raw(AXValueCreate(4, [from as isize, long as isize].as_ptr().cast())) }
}

fn room(at: Option<&It>, size: Option<&It>) -> Room {
    let two = at.and_then(|it| pair(it, 1)).zip(size.and_then(|it| pair(it, 2)));
    let ((x, y), (wide, high)) = two.unwrap_or_default();
    Room { left: x as i32, top: y as i32, right: (x + wide) as i32, bottom: (y + high) as i32 }
}

fn place(it: &NSObject) -> Room {
    room(get(it, "AXPosition").as_ref(), get(it, "AXSize").as_ref())
}

fn role_of(role: &str, under: &str, writes: bool) -> Role {
    match (role, under) {
        (_, "AXSecureTextField") => Role::Thing("password"),
        (_, "AXTabButton") => Role::Thing("tab"),
        ("AXButton" | "AXMenuButton" | "AXDisclosureTriangle", _) => Role::Thing("button"),
        ("AXCheckBox", _) => Role::Thing("checkbox"),
        ("AXRadioButton", _) => Role::Thing("radio"),
        ("AXLink", _) => Role::Thing("link"),
        ("AXTextField" | "AXTextArea", _) if writes => Role::Thing("field"),
        ("AXComboBox" | "AXPopUpButton", _) => Role::Thing("choice"),
        ("AXSlider" | "AXIncrementor", _) => Role::Thing("slider"),
        ("AXTable" | "AXOutline" | "AXList", _) => Role::Thing("list"),
        ("AXRow", _) => Role::Thing("option"),
        ("AXMenuItem" | "AXMenuBarItem", _) => Role::Thing("menu item"),
        ("AXStaticText" | "AXTextField" | "AXTextArea" | "AXHeading", _) => Role::Words,
        ("AXCell", _) => Role::Cell,
        ("AXToolbar", _) => Role::Group("toolbar"),
        ("AXSheet" | "AXWindow", _) => Role::Group("dialog"),
        ("AXImage", _) => Role::Group("image"),
        ("AXGroup" | "AXTabGroup" | "AXRadioGroup", _) => Role::Group("group"),
        ("AXWebArea", _) => Role::Group("document"),
        _ => Role::Other,
    }
}

pub(super) fn describe(parts: &mut [Part]) {
    for n in 0..parts.len() {
        let part = &parts[n];
        if !part.name.is_empty() || !matches!(part.role, Role::Thing(_)) {
            continue;
        }
        let mut inside = parts[n + 1..].iter().take_while(|p| p.deep > part.deep && p.role != Role::Thing("option"));
        let label = inside.find_map(|p| {
            let text = match p.role {
                Role::Words | Role::Cell if p.value.is_empty() => &p.name,
                Role::Words | Role::Cell | Role::Thing("field") if part.role == Role::Thing("option") => &p.value,
                _ => return None,
            };
            (!p.hidden && !text.trim().is_empty()).then_some(text)
        });
        if let Some(label) = label {
            parts[n].name = label.clone();
        } else if part.role == Role::Thing("button") {
            parts[n].name = "Unlabelled".into();
        }
    }
}

pub(super) fn button(subrole: &str) -> &'static str {
    match subrole {
        "AXCloseButton" => "Close",
        "AXMinimizeButton" => "Minimize",
        "AXZoomButton" => "Zoom",
        "AXFullScreenButton" => "Full screen",
        "AXIncrementPage" => "Page forward",
        "AXDecrementPage" => "Page back",
        "AXIncrementArrow" => "Increase",
        "AXDecrementArrow" => "Decrease",
        "AXSortButton" => "Sort",
        _ => "",
    }
}

pub(super) fn key_code(key: &str, focused: bool, front: bool) -> Step<u16> {
    code(key, &CODES).filter(|_| focused && front).ok_or_else(|| {
        if matches!(key, "PageDown" | "PageUp") {
            let way = if key == "PageDown" { "down" } else { "up" };
            return No::Why(format!("{key} cannot be pressed in the background. Use scroll('{way}')."));
        }
        let words = "cannot be pressed in the background here. Use press(), menu(\"File > Save\"), or type().";
        No::Why(format!("\"{}\" {words}", short(key)))
    })
}

/// Whether a line of a menu goes by this key: it says the sign on it, or its number where there is none.
pub(super) fn has_key(sign: &str, number: &str, key: &str) -> bool {
    match code(key, &CODES) {
        Some(code) => number == code.to_string(),
        None => !sign.is_empty() && sign.eq_ignore_ascii_case(key),
    }
}

/// The lent window for one program.
pub struct Mac {
    line: Line,
    process: i32,
    program: It,
    window: It,
    asked: Retained<Names>,
    all: RefCell<Vec<It>>,
}

impl Mac {
    pub fn new(line: Line) -> Step<(Self, Seen)> {
        let about = see::one(line.shared.window).ok_or("The window is closed.")?;
        let process = about.process;
        let program = program(process, 2.0).ok_or("Its program is closed.")?;
        // Those that are built like a browser say what is in them only to whoever asks.
        let yes = NSNumber::new_bool(true);
        let _ = set(&program, "AXManualAccessibility", &yes) || set(&program, "AXEnhancedUserInterface", &yes);
        // Never another one of the same name: a program tells only of those on the desktop that the person is at.
        let window = windows(&program).find(|it| number_of(it) == Some(about.id)).ok_or(
            "Nova cannot reach this window now. It may be on another desktop of this Mac: its person has to go there first.",
        )?;
        let asked: Vec<_> = ASKED.split(' ').map(NSString::from_str).collect();
        let asked = NSArray::from_retained_slice(&asked);
        Ok((Self { line, process, program, window, asked, all: RefCell::default() }, about))
    }

    fn part(&self, it: &It, deep: usize, clip: Room, at: usize) -> (Part, Vec<It>) {
        let mut to = std::ptr::null_mut();
        // SAFETY: what comes is ours to let go. What it does not have is something else than what is looked for.
        let all = unsafe {
            AXUIElementCopyMultipleAttributeValues(it, &self.asked, 0, &mut to);
            list(Retained::from_raw(to))
        };
        let words = |n: usize| all.get(n).map(|it| words(it)).unwrap_or_default();
        let is = |n: usize| all.get(n)?.downcast_ref::<NSNumber>().map(NSNumber::as_bool);
        let (kind, mut writes) = (words(0), 0);
        if matches!(&*kind, "AXTextField" | "AXTextArea" | "AXComboBox" | "AXSlider" | "AXIncrementor") {
            // SAFETY: a question.
            unsafe { AXUIElementIsAttributeSettable(it, &NSString::from_str("AXValue"), &mut writes) };
        }
        let subrole = words(1);
        let role = role_of(&kind, &subrole, writes != 0);
        let (thing, hidden) = (matches!(role, Role::Thing(_)), role == Role::Thing("password"));
        let value = if hidden { String::new() } else { words(4) };
        let name = [2, 3]
            .into_iter()
            .map(words)
            .chain(
                all.get(12)
                    .into_iter()
                    // SAFETY: an absent attribute can be an AX error instead of an element.
                    .filter(|it| unsafe { CFGetTypeID(it) == AXUIElementGetTypeID() })
                    .map(|it| text(it, "AXValue") + &text(it, "AXTitle")),
            )
            .chain([5].into_iter().map(words))
            .find(|it| !it.trim().is_empty())
            .unwrap_or_else(|| button(&subrole).into());
        let room = room(all.get(10), all.get(11));
        let chosen = match (role, &*value) {
            (Role::Thing("checkbox" | "radio"), "0") => Some("off"),
            (Role::Thing("checkbox" | "radio"), "1") => Some("on"),
            (Role::Thing("checkbox" | "radio"), _) => Some("partly on"),
            (Role::Thing("option" | "tab"), one) if one == "1" || is(8) == Some(true) => Some("chosen"),
            _ => None,
        };
        let open = is(9).map(|open| if open { "open" } else { "closed" });
        let off = (thing && is(6) == Some(false)).then_some("switched off");
        let typed = (is(7) == Some(true)).then_some("has the keyboard");
        let hash = it.hash();
        let part = Part {
            key: vec![(hash >> 32) as i32, hash as i32],
            name: if role == Role::Words { value.clone() } else { name },
            value: if matches!(role, Role::Thing("field" | "choice" | "slider")) { value } else { String::new() },
            seen: room.cut(clip).any(),
            states: [chosen, open, off, typed].into_iter().flatten().collect(),
            field: writes != 0,
            deep,
            role,
            hidden,
            room,
            at,
        };
        (part, list(all.into_iter().nth(13)))
    }

    /// Makes sure right before a step that the thing is what the agent means, and can take it.
    fn ready(&self, part: &Part) -> Step<It> {
        let it = self.all.borrow().get(part.at).cloned().ok_or("Look again.")?;
        let now = self.part(&it, part.deep, part.room, part.at).0;
        if now.role != part.role || part.states.contains(&"switched off") {
            return Err(part.no("is gone or switched off. Nothing was done to it. Look again."));
        }
        self.line.go()?;
        Ok(it)
    }

    fn does(&self, it: &It, part: &Part, what: &str) -> Step<()> {
        self.line.shared.step(true);
        // SAFETY: one step on an element that may be gone; then it says so. A menu or a question that opens now answers only
        // when it closes, so that is not waited for.
        let how = unsafe {
            AXUIElementSetMessagingTimeout(it, 0.4);
            AXUIElementPerformAction(it, &NSString::from_str(what))
        };
        self.line.shared.step(false);
        // The second: it was heard, and the program is busy with it. A dialog is open, for example.
        if matches!(how, 0 | -25204) { self.line.pause(REACTS) } else { Err(part.no(NEEDS_PERSON)) }
    }

    fn press_part(&self, it: &It, part: &Part) -> Step<()> {
        if part.role == Role::Thing("option") && set(it, "AXSelected", &NSNumber::new_bool(true)) {
            return self.line.pause(REACTS);
        }
        self.does(it, part, "AXPress")
    }
}

impl Reach for Mac {
    fn lives(&self) -> bool {
        see::one(self.line.shared.window).is_some()
    }

    fn look(&self, all_of_it: bool) -> Step<Vec<Part>> {
        let (mut parts, mut all) = (vec![], vec![]);
        let mut next = vec![(self.window.clone(), 0, place(&self.window))];
        while let Some((it, deep, clip)) = next.pop() {
            if parts.len() == MOST {
                self.line.say("The window is large: only a part of it was read.".into());
                break;
            }
            self.line.go()?;
            let (part, inside) = self.part(&it, deep, clip, all.len());
            // A group without a size of its own hides nothing.
            let any = part.room.any();
            if all_of_it || part.seen || !any {
                let clip = if any { part.room.cut(clip) } else { clip };
                next.extend(inside.into_iter().rev().map(|it| (it, deep + 1, clip)));
            }
            parts.push(part);
            all.push(it);
        }
        describe(&mut parts);
        *self.all.borrow_mut() = all;
        Ok(parts)
    }

    fn read(&self, part: &Part) -> Step<String> {
        let it = self.all.borrow().get(part.at).cloned().ok_or("Look again.")?;
        let now = self.part(&it, part.deep, part.room, part.at).0;
        Ok(if now.hidden {
            "(hidden)".into()
        } else {
            [now.value, now.name].into_iter().find(|it| !it.is_empty()).unwrap_or_default()
        })
    }

    fn press(&self, part: &Part, how: Press) -> Step<()> {
        let it = self.ready(part)?;
        if how.times != 1 {
            return Err(part.no(NEEDS_PERSON));
        }
        self.line.shared.acts(|act| act.presses += 1);
        if how.right { self.does(&it, part, "AXShowMenu") } else { self.press_part(&it, part) }
    }

    fn write(&self, part: &Part, words: &str, add: bool) -> Step<()> {
        let it = self.ready(part)?;
        if part.role == Role::Thing("slider") {
            let done = set(&it, "AXValue", &NSNumber::new_f64(number(words)?));
            return if done { Ok(()) } else { Err(part.no(NEEDS_PERSON)) };
        }
        let before = text(&it, "AXValue");
        let kept = if add { &*before } else { "" };
        let (all, [from, long]) = (format!("{kept}{words}"), [kept, &before].map(|it| it.encode_utf16().count()));
        // As if it was typed, so that the program hears of each letter. A page takes its words only all at once.
        set(&it, "AXFocused", &NSNumber::new_bool(true));
        let mut typed = range(from, long - from).is_some_and(|all| set(&it, "AXSelectedTextRange", &all));
        self.line.types(words, part.hidden, |piece, _| {
            typed = typed && set(&it, "AXSelectedText", &NSString::from_str(piece));
            Ok(())
        })?;
        self.line.pause(REACTS)?;
        self.line.go()?;
        if !(typed && (part.hidden || text(&it, "AXValue") == all)) && !set(&it, "AXValue", &NSString::from_str(&all)) {
            return Err(part.no(NEEDS_PERSON));
        }
        if part.hidden { Ok(()) } else { self.line.stands(&before, &all, || text(&it, "AXValue")) }
    }

    fn choose(&self, part: &Part, option: &str) -> Step<()> {
        let it = self.ready(part)?;
        let folded = part.role == Role::Thing("choice");
        if folded {
            self.does(&it, part, "AXPress")?;
        }
        // Its own lines, or those of the menu that has just opened under it.
        let parts = self.look(true)?;
        let from = parts.iter().position(|p| p.key == part.key).ok_or("It is gone. Look again.")?;
        let inside = parts[from + 1..].iter().take_while(|p| p.deep > part.deep);
        let lines = inside.filter(|p| matches!(p.role, Role::Thing("option" | "menu item" | "radio")));
        let found = pick(option, lines.map(|p| (p.name.clone(), p)));
        if let Ok(Some(one)) = found {
            return self.press_part(&self.ready(one)?, one);
        }
        let _ = folded && self.does(&it, part, "AXCancel").is_ok();
        found.and(Err(part.no("has nothing to choose from.")))
    }

    fn menu(&self, path: &[String]) -> Step<()> {
        let mut at = get(&self.program, "AXMenuBar").ok_or("This program has no menu.")?;
        for name in path {
            // Between a line and those under it lies the menu itself.
            let under = |it: It| if text(&it, "AXRole") == "AXMenu" { list(get(&it, "AXChildren")) } else { vec![it] };
            let lines = list(get(&at, "AXChildren")).into_iter().flat_map(under).map(|it| (text(&it, "AXTitle"), it));
            at = pick(name, lines.filter(|it| !it.0.is_empty()))?.ok_or("This menu is empty.")?;
        }
        self.line.go()?;
        self.does(&at, &Part { name: path.join(" > "), ..Part::default() }, "AXPress")
    }

    fn key(&self, part: Option<&Part>, key: &str) -> Step<()> {
        let it = part.map(|part| self.ready(part)).transpose()?;
        // What Enter and Escape mean in most windows needs no keyboard: the field takes it, or the button that waits for it.
        let does = |it: It, what| self.does(&it, &Part::default(), what).is_ok();
        if match key {
            "Enter" if it.clone().is_some_and(|it| does(it, "AXConfirm")) => true,
            "Enter" => get(&self.window, "AXDefaultButton").is_some_and(|it| does(it, "AXPress")),
            "Escape" => get(&self.window, "AXCancelButton").is_some_and(|it| does(it, "AXPress")),
            _ => false,
        } {
            return Ok(());
        }
        // The system gives a key to the window that has the keyboard in that program, whichever that is.
        let focused = get(&self.program, "AXFocusedWindow").as_ref() == Some(&self.window);
        let code = key_code(key, focused, text(&self.program, "AXFrontmost") == "1")?;
        it.iter().for_each(|it| _ = set(it, "AXFocused", &NSNumber::new_bool(true)));
        self.line.go()?;
        // For this one program. The person's own keyboard has no part in it.
        for down in [true, false] {
            CGEvent::post_to_pid(self.process, CGEvent::new_keyboard_event(None, code, down).as_deref());
        }
        self.line.pause(REACTS)
    }

    /// The line of the menu that has this key does the same without any keyboard, so the program stays where it is.
    fn held_key(&self, part: Option<&Part>, key: &str, shift: bool) -> Step<()> {
        let it = part.map(|part| self.ready(part)).transpose()?;
        // A menu is for the window that has the keyboard in that program.
        if get(&self.program, "AXFocusedWindow").as_ref() != Some(&self.window) {
            return Err(
                "Nothing was done: another window of this program has its keyboard. Use press() or type().".into()
            );
        }
        it.iter().for_each(|it| _ = set(it, "AXFocused", &NSNumber::new_bool(true)));
        let bar = get(&self.program, "AXMenuBar").ok_or("This program has no menu.")?;
        // The first is that of the system.
        let mut next: Vec<_> = list(get(&bar, "AXChildren")).into_iter().skip(1).map(|it| (it, 0)).collect();
        while let Some((it, deep)) = next.pop() {
            self.line.go()?;
            if has_key(&text(&it, "AXMenuItemCmdChar"), &text(&it, "AXMenuItemCmdVirtualKey"), key)
                && text(&it, "AXMenuItemCmdModifiers") == if shift { "1" } else { "0" }
            {
                if text(&it, "AXEnabled") == "0" {
                    return Err(No::Why(format!("\"{}\" is switched off.", short(&text(&it, "AXTitle")))));
                }
                return self.does(&it, &Part { name: text(&it, "AXTitle"), ..Part::default() }, "AXPress");
            }
            if deep < 6 {
                next.extend(list(get(&it, "AXChildren")).into_iter().map(|it| (it, deep + 1)));
            }
        }
        Err("Nothing was done: no menu of this program has that key. Use press(), type() or menu().".into())
    }

    fn drag(&self, _: (i32, i32), _: (i32, i32), _: &dyn Fn(bool) -> Step<()>) -> Step<()> {
        Err("On a Mac nothing can be dragged in the background. Find another way, or use yourTurn(\"why\").".into())
    }

    fn scroll(&self, part: Option<&Part>, down: bool) -> Step<bool> {
        let parts = self.look(false)?;
        let bars = parts.iter().filter_map(|p| Some((p, get(self.all.borrow().get(p.at)?, "AXVerticalScrollBar")?)));
        let around = |p: &Part| part.is_none_or(|it| p.key == it.key || it.room.cut(p.room) == it.room);
        let bars = bars.filter(|(p, _)| p.seen && around(p));
        // Of one part the nearest around it, else the largest thing that can be scrolled.
        let found = bars.min_by_key(|(p, _)| if part.is_some() { p.room.area() } else { -p.room.area() });
        let (area, bar) = found.ok_or("Nothing here can be scrolled in the background.")?;
        let inside = parts[area.at + 1..].iter().find(|p| p.deep == area.deep + 1).map_or(0, |p| p.room.high());
        let page = f64::from(area.room.high()) * 0.9 / f64::from((inside - area.room.high()).max(1));
        let at = || text(&bar, "AXValue").parse().unwrap_or(0.0);
        let before: f64 = at();
        self.line.go()?;
        set(&bar, "AXValue", &NSNumber::new_f64((before + if down { page } else { -page }).clamp(0.0, 1.0)));
        self.line.pause(REACTS)?;
        Ok((at() - before).abs() > 0.001)
    }

    fn bring_into_sight(&self, part: &Part) -> Step<()> {
        self.does(&self.ready(part)?, part, "AXScrollToVisible")
    }

    fn picture(&self, part: Option<&Part>) -> Step<Picture> {
        // Before and after, as on Windows: a password that the window shows is black in both places.
        // Without the leave to look into it nobody knows them, and only the dots that the system draws hide one.
        let secrets = || {
            if may(false) { self.look(false) } else { Ok(vec![]) }
                .map(|all| all.into_iter().filter(|p| p.hidden).map(|p| p.room).collect::<Vec<_>>())
        };
        let mut black = secrets()?;
        let (whole, mut canvas) = (place(&self.window), see::picture(self.line.shared.window)?);
        black.extend(secrets()?);
        // A point of the screen is mostly two dots.
        let dots = f64::from(canvas.wide) / f64::from(whole.wide().max(1));
        canvas.covers(&black, whole, dots);
        canvas.taken(whole, part.map(|p| p.room), dots)
    }

    fn menus(&self) -> Vec<String> {
        let bar = get(&self.program, "AXMenuBar").and_then(|bar| get(&bar, "AXChildren"));
        // The first is that of the system.
        let names: Vec<String> = list(bar).iter().skip(1).map(|it| text(it, "AXTitle")).collect();
        if names.is_empty() { vec![] } else { vec![format!("Menus: {}", names.join(", "))] }
    }

    fn corner(&self) -> (i32, i32) {
        let room = place(&self.window);
        (room.left, room.top)
    }

    fn press_at(&self, _: (i32, i32), _: Press, _: &dyn Fn(bool) -> Step<()>) -> Step<()> {
        Err("On a Mac a place cannot be pressed in the background. Name a thing, or use yourTurn(\"why\").".into())
    }

    fn mouse(&self, _: (i32, i32), _: Press, _: &dyn Fn(bool) -> Step<()>) -> Step<()> {
        Err("On a Mac the person's mouse stays theirs. Find another way, or use yourTurn(\"why\").".into())
    }
}
