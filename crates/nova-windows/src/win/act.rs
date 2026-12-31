//! Working in the window without anybody noticing: no key, no mouse, nothing comes to the front.

use std::cell::{OnceCell, RefCell};
use std::iter::successors;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BSTR, Interface, w};

use super::list::{self, Kind, kind};
use super::tree::{self, Eyes};
use super::{front, held, mouse, old, picture};
use crate::line::{Line, No, Step};
use crate::reach::{NEEDS_PERSON, Part, Picture, Press, Reach, Role, code};
use crate::words::{even, number, pick};

/// A window needs so long to show what a press did.
const REACTS: Duration = Duration::from_millis(60);

/// What Windows calls the keys that are named in `reach`.
const CODES: [VIRTUAL_KEY; 15] = [
    VK_RETURN, VK_TAB, VK_ESCAPE, VK_BACK, VK_DELETE, VK_SPACE, VK_UP, VK_DOWN, VK_LEFT, VK_RIGHT, VK_HOME, VK_END,
    VK_PRIOR, VK_NEXT, VK_F2,
];

/// The lent window for one program.
pub struct Win {
    pub line: Line,
    pub root: HWND,
    eyes: OnceCell<Eyes>,
    elements: RefCell<Vec<IUIAutomationElement>>,
}

/// Said when nothing in the background works. The agent can ask for the mouse then.
fn needs_mouse(part: &Part) -> No {
    No::Why(format!(
        "{} cannot be pressed by its name in the background. Take a picture() and press its place in it: press({{ x, y }}). \
         Only when that does nothing, it needs the person's mouse: mouse({}).",
        part.name_or_role(),
        if part.name.is_empty() { "its number".into() } else { format!("\"{}\"", crate::words::short(&part.name)) },
    ))
}

impl Win {
    pub fn new(line: Line, root: HWND) -> Self {
        Self { line, root, eyes: OnceCell::new(), elements: RefCell::default() }
    }

    fn eyes(&self) -> Step<&Eyes> {
        if self.eyes.get().is_none() {
            let eyes = Eyes::new().map_err(tree::no)?;
            let _ = self.eyes.set(eyes);
        }
        self.eyes.get().ok_or("The window cannot be read.".into())
    }

    fn element(&self, part: &Part) -> Step<IUIAutomationElement> {
        self.elements.borrow().get(part.at).cloned().ok_or("Look again.".into())
    }

    /// Makes sure right before a step that the thing is what the agent means, and can take it.
    fn ready(&self, part: &Part) -> Step<IUIAutomationElement> {
        list::wait_for(self.root, &self.line)?;
        let it = self.element(part)?;
        if !self.eyes()?.still(&it, part)? {
            let why =
                if self.asleep() { "a dialog of this window waits for an answer first" } else { "it is switched off" };
            return Err(No::Why(format!("Nothing was done to {}: {why}.", part.name_or_role())));
        }
        self.line.go()?;
        Ok(it)
    }

    fn asleep(&self) -> bool {
        // SAFETY: a question about a window that may be gone.
        !unsafe { IsWindowEnabled(self.root) }.as_bool()
    }

    /// Does one thing, and sees to it that the person's own window stays in front.
    fn quietly(&self, does: impl FnOnce() -> Step<()>) -> Step<()> {
        let front = front::Keep::new(&self.line.shared, self.root);
        does()?;
        self.line.pause(REACTS)?;
        // What a press set off can take a while, and the next look has to see the end of it.
        for _ in 0..20 {
            if list::answers(self.root, 200) || !list::is_there(self.root) {
                break;
            }
            self.line.pause(Duration::from_millis(50))?;
        }
        front.back();
        Ok(())
    }

    fn own(it: &IUIAutomationElement) -> HWND {
        // SAFETY: it is already with us.
        unsafe { it.CachedNativeWindowHandle() }.unwrap_or_default()
    }

    fn pattern<T: Interface>(it: &IUIAutomationElement, id: UIA_PATTERN_ID) -> Option<T> {
        // SAFETY: a question about an element that may be gone.
        unsafe { it.GetCurrentPatternAs::<T>(id) }.ok()
    }

    fn press_part(&self, it: &IUIAutomationElement, part: &Part) -> Step<()> {
        let own = Self::own(it);
        if kind(own) == Kind::Button {
            return old::press(own, &self.line);
        }
        // An old tab that is chosen in another way tells its program nothing. And a program of Windows Forms that opens a
        // dialog while a stranger waits for its menu hears nothing more.
        let at = part.room.middle();
        let under = || old::under(self.root, at).map(|(it, _)| list::class(it).to_lowercase()).unwrap_or_default();
        let by_place = match part.role {
            Role::Thing("tab") if part.seen => under().contains("systabcontrol32"),
            Role::Thing("menu item") if part.seen => under().starts_with("windowsforms10."),
            _ => false,
        };
        if by_place {
            return old::press_at(self.root, at, Press { right: false, times: 1 }, &self.line);
        }
        let done = |result: windows::core::Result<()>| match result {
            Ok(()) => Ok(()),
            // It was heard, and the program is busy with it: a dialog is open, for example.
            Err(why) if tree::TOO_LATE.contains(&(why.code().0 as u32)) => Ok(()),
            Err(why) => Err(tree::no(why)),
        };
        // SAFETY: one press on an element that may be gone; then it says so.
        unsafe {
            if matches!(part.role, Role::Thing("option" | "tab" | "radio" | "tree item"))
                && let Some(it) = Self::pattern::<IUIAutomationSelectionItemPattern>(it, UIA_SelectionItemPatternId)
            {
                self.line.go()?;
                return done(it.Select());
            }
            if let Some(it) = Self::pattern::<IUIAutomationTogglePattern>(it, UIA_TogglePatternId) {
                self.line.go()?;
                return done(it.Toggle());
            }
            if let Some(it) = Self::pattern::<IUIAutomationInvokePattern>(it, UIA_InvokePatternId) {
                self.line.go()?;
                return done(it.Invoke());
            }
            if let Some(it) = Self::pattern::<IUIAutomationSelectionItemPattern>(it, UIA_SelectionItemPatternId) {
                self.line.go()?;
                return done(it.Select());
            }
            if let Some(it) = Self::pattern::<IUIAutomationExpandCollapsePattern>(it, UIA_ExpandCollapsePatternId) {
                let open = it.CurrentExpandCollapseState() == Ok(ExpandCollapseState_Collapsed);
                self.line.go()?;
                return done(if open { it.Expand() } else { it.Collapse() });
            }
            if let Some(it) = Self::pattern::<IUIAutomationLegacyIAccessiblePattern>(it, UIA_LegacyIAccessiblePatternId)
                && it.CurrentDefaultAction().is_ok_and(|action| !action.is_empty())
            {
                self.line.go()?;
                return done(it.DoDefaultAction());
            }
        }
        Err(needs_mouse(part))
    }

    /// Where keys belong: a control of its own, or whatever has the keyboard in this window.
    fn ear(&self, part: Option<&Part>) -> Step<HWND> {
        if let Some(part) = part {
            let own = Self::own(&self.ready(part)?);
            if !own.is_invalid() {
                return Ok(own);
            }
            // A line of a list has none, and its list hears the keys.
            if part.seen
                && tree::browser(self.root).is_none()
                && let Some((it, _)) = old::under(self.root, part.room.middle())
            {
                return Ok(it);
            }
        }
        let mut about = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        // SAFETY: asks another thread's window for what has its keyboard.
        unsafe {
            let thread = GetWindowThreadProcessId(self.root, None);
            let _ = GetGUIThreadInfo(thread, &mut about);
        }
        if list::belongs(about.hwndFocus, self.root) {
            return Ok(about.hwndFocus);
        }
        Ok(tree::browser(self.root).unwrap_or(self.root))
    }

    /// Takes the line of this name without opening anything. `None` when none of them can be asked.
    fn choose_from(&self, lines: impl Iterator<Item = IUIAutomationElement>, option: &str) -> Step<Option<()>> {
        // SAFETY: questions about elements that may be gone; then it is not the one.
        let named = lines.map(|it| (unsafe { it.CurrentName() }.unwrap_or_default().to_string(), it));
        let Some(line) = pick(option, named)? else { return Ok(None) };
        self.line.go()?;
        // SAFETY: one step each on an element that may be gone; then it says so.
        unsafe {
            if let Some(far) = Self::pattern::<IUIAutomationVirtualizedItemPattern>(&line, UIA_VirtualizedItemPatternId)
            {
                let _ = far.Realize();
            }
            let choice = Self::pattern::<IUIAutomationSelectionItemPattern>(&line, UIA_SelectionItemPatternId);
            choice.map(|it| it.Select().map_err(tree::no)).transpose()
        }
    }

    fn choose_open(&self, it: &IUIAutomationElement, part: &Part, option: &str) -> Step<()> {
        // The list itself knows also the lines that it does not show and those of one that is folded in.
        let lines = Self::pattern::<IUIAutomationItemContainerPattern>(it, UIA_ItemContainerPatternId);
        let next = |last: Option<&IUIAutomationElement>| {
            // SAFETY: a question about elements that may be gone; then there are no more.
            let next = unsafe { lines.as_ref()?.FindItemByProperty(last, UIA_PROPERTY_ID(0), &VARIANT::default()) };
            next.ok().filter(|_| !self.line.over())
        };
        let all = successors(next(None), |last| next(Some(last))).take(5000);
        // A browser has them all the time.
        if self.choose_from(all, option)?.is_some()
            || self.choose_from(self.eyes()?.lines_inside(it).into_iter(), option)?.is_some()
        {
            return Ok(());
        }
        let folds = Self::pattern::<IUIAutomationExpandCollapsePattern>(it, UIA_ExpandCollapsePatternId);
        // SAFETY: a question about an element that may be gone.
        let closed = |f: &IUIAutomationExpandCollapsePattern| unsafe { f.CurrentExpandCollapseState() } == Ok(ExpandCollapseState_Collapsed);
        let opened = folds.as_ref().is_some_and(closed);
        if let Some(folds) = folds.as_ref().filter(|_| opened) {
            // SAFETY: as above.
            unsafe { folds.Expand() }.map_err(tree::no)?;
        }
        let mut found = Ok(None);
        for _ in 0..20 {
            let parts = self.look(false)?;
            // Its own lines when it holds them, or those of the list that has just opened.
            let from = parts.iter().position(|p| p.key == part.key).ok_or("It is gone. Look again.")?;
            let is_line = |p: &&Part| p.role == Role::Thing("option");
            let mut options: Vec<&Part> =
                parts[from + 1..].iter().take_while(|p| p.deep > parts[from].deep).filter(is_line).collect();
            if options.is_empty() && opened {
                options = parts.iter().filter(is_line).collect();
            }
            found = pick(option, options.into_iter().map(|p| (p.name.clone(), p.clone())));
            if !matches!(found, Ok(None)) || !opened {
                break;
            }
            self.line.pause(Duration::from_millis(100))?;
        }
        let done = match found {
            Ok(Some(one)) => self.element(&one).and_then(|it| self.press_part(&it, &one)),
            Ok(None) if folds.is_some() => Err(part.no(
                "opens its list only when the window is in front, so the person has to choose. Use yourTurn(\"why\").",
            )),
            Ok(None) => Err(part.no("has nothing to choose from.")),
            Err(no) => Err(no),
        };
        if let Some(folds) = folds.as_ref().filter(|f| opened && !closed(f)) {
            // SAFETY: as above.
            let _ = unsafe { folds.Collapse() };
        }
        done
    }
}

impl Reach for Win {
    fn lives(&self) -> bool {
        list::is_there(self.root)
    }

    fn look(&self, all: bool) -> Step<Vec<Part>> {
        list::wait_for(self.root, &self.line)?;
        let windows = list::family(self.root);
        let mut seen = self.eyes()?.look(&self.line, &windows, all)?;
        // A modern program makes its tree only when somebody asks for the first time.
        for _ in 0..10 {
            if seen.parts.len() > 12 || tree::browser(self.root).is_none() {
                break;
            }
            self.line.pause(Duration::from_millis(200))?;
            seen = self.eyes()?.look(&self.line, &windows, all)?;
        }
        if seen.cut {
            self.line.shared.note(|b| {
                let words = "The window is large: only a part of it was read.";
                if !b.lines.iter().any(|l| l == words) {
                    b.lines.push(words.into());
                }
            });
        }
        let things = seen.parts.iter().filter(|p| p.seen && matches!(p.role, Role::Thing(_)));
        self.line.shared.board().rooms = things.map(|p| p.room).collect();
        *self.elements.borrow_mut() = seen.elements;
        Ok(seen.parts)
    }

    fn read(&self, part: &Part) -> Step<String> {
        if part.hidden {
            return Ok("(hidden)".into());
        }
        let it = self.element(part)?;
        let own = Self::own(&it);
        if kind(own) == Kind::Field && !list::is_password(own) {
            return old::text(own);
        }
        // SAFETY: a question about an element that may be gone. It can have become a password since the look.
        if unsafe { it.CurrentIsPassword() }.map_or(true, |p| p.as_bool()) {
            return Ok("(hidden)".into());
        }
        let words = tree::value(&it, 20_000);
        Ok(if words.is_empty() { part.name.clone() } else { words })
    }

    fn press(&self, part: &Part, how: Press) -> Step<()> {
        // A slow page can still be building after the first look. Wait before checking the target again.
        if part.page && self.line.shared.board().act.presses == 0 {
            tree::language(&self.line, &self.element(part)?, Instant::now() + Duration::from_secs(1))?;
        }
        let it = self.ready(part)?;
        if how.right || how.times != 1 {
            return Err(needs_mouse(part));
        }
        if part.role == Role::Thing("field") {
            return Err(part.no("needs no press: type into it."));
        }
        self.line.shared.acts(|act| act.presses += 1);
        let press = || self.quietly(|| self.press_part(&it, part));
        if part.page { self.eyes()?.listen(&self.line, &it, press) } else { press() }
    }

    fn press_at(&self, at: (i32, i32), how: Press, still: &dyn Fn(bool) -> Step<()>) -> Step<()> {
        list::wait_for(self.root, &self.line)?;
        still(false)?;
        let (left, top) = self.corner();
        self.line.shared.acts(|act| act.presses += 1);
        self.quietly(|| old::press_at(self.root, (left + at.0, top + at.1), how, &self.line))
    }

    fn write(&self, part: &Part, words: &str, add: bool) -> Step<()> {
        let it = self.ready(part)?;
        let mut own = Self::own(&it);
        // Of a field with a list only the field in it tells the program what was typed.
        if kind(own) == Kind::Choice {
            // SAFETY: a question about a window that may be gone.
            own = unsafe { FindWindowExW(Some(own), None, w!("Edit"), None) }.unwrap_or(own);
        }
        if kind(own) == Kind::Field {
            return self.quietly(|| old::write(own, words, add, part.hidden, &self.line));
        }
        if let Some(range) = Self::pattern::<IUIAutomationRangeValuePattern>(&it, UIA_RangeValuePatternId) {
            let number = number(words)?;
            self.line.go()?;
            // SAFETY: one step on an element that may be gone; then it says so.
            return self.quietly(|| unsafe { range.SetValue(number) }.map_err(tree::no));
        }
        let Some(field) = Self::pattern::<IUIAutomationValuePattern>(&it, UIA_ValuePatternId) else {
            return Err(part.no(NEEDS_PERSON));
        };
        let old = if part.hidden { String::new() } else { tree::value(&it, 100_000) };
        let before = if add { old.clone() } else { String::new() };
        let all = format!("{before}{words}");
        self.line.go()?;
        let types = || {
            self.line.types(words, part.hidden, |_, upto| {
                let now = BSTR::from(format!("{before}{upto}"));
                // SAFETY: as above.
                let done = unsafe { field.SetValue(&now) }.map_err(tree::no);
                // Half of a number or a date may be refused. What counts is the whole.
                if upto.len() < words.len() { Ok(()) } else { done }
            })
        };
        self.quietly(types)?;
        if part.hidden { Ok(()) } else { self.line.stands(&old, &all, || tree::value(&it, 100_000)) }
    }

    fn choose(&self, part: &Part, option: &str) -> Step<()> {
        let it = self.ready(part)?;
        let own = Self::own(&it);
        self.line.shared.acts(|act| act.presses += 1);
        match kind(own) {
            Kind::Choice => self.quietly(|| old::choose(own, option, true, &self.line)),
            Kind::List => self.quietly(|| old::choose(own, option, false, &self.line)),
            _ => self.quietly(|| self.choose_open(&it, part, option)),
        }
    }

    fn menu(&self, path: &[String]) -> Step<()> {
        list::wait_for(self.root, &self.line)?;
        if self.asleep() {
            return Err("Nothing was done: a dialog of this window waits for an answer first.".into());
        }
        let mut done = false;
        self.quietly(|| old::menu(self.root, path, &self.line).map(|it| done = it))?;
        if done {
            return Ok(());
        }
        // A menu that the program draws itself: opened step by step.
        for (step, name) in path.iter().enumerate() {
            let of_menu = |p: &&Part| p.role == Role::Thing("menu item") && even(&p.name) == even(name);
            let mut part = None;
            for tries in 0..if step == 0 { 1 } else { 8 } {
                if tries > 0 {
                    self.line.pause(Duration::from_millis(60))?;
                }
                let parts = self.look(false)?;
                part = parts.iter().rfind(|p| p.seen && of_menu(p)).or_else(|| parts.iter().rfind(of_menu)).cloned();
                if part.as_ref().is_some_and(|p| p.seen) {
                    break;
                }
            }
            let Some(part) = part else {
                return Err(No::Why(format!("There is no \"{name}\" in a menu of this window.")));
            };
            self.press(&part, Press { right: false, times: 1 })?;
        }
        Ok(())
    }

    fn key(&self, part: Option<&Part>, key: &str) -> Step<()> {
        list::wait_for(self.root, &self.line)?;
        let ear = self.ear(part)?;
        // A list lets one write into a line only while it has the keyboard, and that comes with a press.
        if let Some(part) = part.filter(|p| key == "F2" && p.seen && p.role == Role::Thing("option")) {
            let once = Press { right: false, times: 1 };
            self.quietly(|| old::press_at(self.root, part.room.middle(), once, &self.line))?;
        }
        self.quietly(|| match code(key, &CODES.map(|it| it.0)) {
            Some(code) => old::key(ear, code, &self.line),
            None => old::letters(ear, key, &self.line),
        })
    }

    fn held_key(&self, part: Option<&Part>, key: &str, shift: bool) -> Step<()> {
        list::wait_for(self.root, &self.line)?;
        let ear = self.ear(part)?;
        // Letters and digits have the numbers of their signs.
        let code =
            code(key, &CODES.map(|it| it.0)).or_else(|| key.bytes().next().map(|it| it.to_ascii_uppercase().into()));
        let code = code.ok_or("There is no such key.")?;
        self.quietly(|| held::key(ear, code, shift, &self.line))
    }

    fn drag(&self, from: (i32, i32), to: (i32, i32), still: &dyn Fn(bool) -> Step<()>) -> Step<()> {
        list::wait_for(self.root, &self.line)?;
        still(false)?;
        let (left, top) = self.corner();
        let on = |at: (i32, i32)| (left + at.0, top + at.1);
        self.line.shared.acts(|act| act.presses += 1);
        self.quietly(|| held::drag(self.root, on(from), on(to), &self.line))
    }

    fn scroll(&self, part: Option<&Part>, down: bool) -> Step<bool> {
        list::wait_for(self.root, &self.line)?;
        let one;
        let part = match part {
            Some(part) => part,
            None => {
                // The largest thing that can be scrolled is what somebody means who names none.
                let parts = self.look(false)?;
                let scrolls = parts.into_iter().filter(|p| p.seen && self.scrolls(p));
                one = scrolls
                    .max_by_key(|p| p.room.area())
                    .ok_or("Nothing in this window can be scrolled in the background.")?;
                &one
            }
        };
        let it = self.element(part)?;
        let own = Self::own(&it);
        self.line.go()?;
        if let Some(moved) = old::scroll(own, down, &self.line)? {
            return Ok(moved);
        }
        let Some(bar) = Self::pattern::<IUIAutomationScrollPattern>(&it, UIA_ScrollPatternId) else {
            return Err(part.no("cannot be scrolled."));
        };
        // SAFETY: questions and one step on an element that may be gone; then it says so.
        unsafe {
            let before = bar.CurrentVerticalScrollPercent();
            let step = if down { ScrollAmount_LargeIncrement } else { ScrollAmount_LargeDecrement };
            self.quietly(|| bar.Scroll(ScrollAmount_NoAmount, step).map_err(tree::no))?;
            Ok(bar.CurrentVerticalScrollPercent() != before)
        }
    }

    fn bring_into_sight(&self, part: &Part) -> Step<()> {
        let it = self.ready(part)?;
        let Some(it) = Self::pattern::<IUIAutomationScrollItemPattern>(&it, UIA_ScrollItemPatternId) else {
            return Err(part.no("cannot be brought into sight by itself. Scroll its list."));
        };
        // SAFETY: one step on an element that may be gone; then it says so.
        self.quietly(|| unsafe { it.ScrollIntoView() }.map_err(tree::no))
    }

    fn picture(&self, part: Option<&Part>) -> Step<Picture> {
        list::wait_for(self.root, &self.line)?;
        picture::take(self.root, &self.line, || self.look(false), part.map(|p| p.room))
    }

    fn menus(&self) -> Vec<String> {
        old::menus(self.root)
    }

    fn corner(&self) -> (i32, i32) {
        let room = list::room(self.root);
        (room.left, room.top)
    }

    fn mouse(&self, at: (i32, i32), how: Press, still: &dyn Fn(bool) -> Step<()>) -> Step<()> {
        mouse::press(self.root, at, how, still, &self.line)
    }
}

impl Win {
    fn scrolls(&self, part: &Part) -> bool {
        let Ok(it) = self.element(part) else { return false };
        let own = Self::own(&it);
        // SAFETY: questions about a window and an element that may be gone.
        unsafe {
            old::scrolls(own)
                || Self::pattern::<IUIAutomationScrollPattern>(&it, UIA_ScrollPatternId)
                    .is_some_and(|bar| bar.CurrentVerticallyScrollable().is_ok_and(|can| can.as_bool()))
        }
    }
}
