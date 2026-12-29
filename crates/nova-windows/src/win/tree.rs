//! The tree of the lent window, through the accessibility interface that Windows has for screen readers.
//!
//! Only this window and what it owns is ever asked for. What stands in a password field is not asked for at all.
#![allow(non_upper_case_globals, reason = "Windows names its kinds of controls so")]

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Ole::{SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetUBound, SafeArrayUnaccessData};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::core::{BSTR, Interface, Ref, implement};

use super::list::{self, Kind, is_password};
use super::old;
use crate::Room;
use crate::line::{Line, No, Shared, Step};
use crate::reach::{Part, Role};

/// How long one question to the program may take. It hangs, or is very busy.
const ANSWERS: u32 = 3000;
/// Two names of the same: the program did not answer in that time. Which one comes is up to the part of Windows between.
pub const TOO_LATE: [u32; 2] = [0x8013_1505, 0x8007_05B4];
/// A look at a very large window ends here, with what it has.
const LOOKS: Duration = Duration::from_secs(5);
/// With fewer parts than that a window is not large but slow, on a computer that is full, and gets twice as long again.
const LARGE: usize = 200;
/// So many lines of a list are read. Asking an old list for all of its thousands takes minutes.
const ROWS: usize = 200;
/// So many fields are asked for what stands in them.
const VALUES: usize = 150;

pub struct Eyes {
    uia: IUIAutomation,
    ask: IUIAutomationCacheRequest,
    worth: IUIAutomationCondition,
    walk: IUIAutomationTreeWalker,
}

/// What was seen, and the elements themselves in the same order.
#[derive(Default)]
pub struct Seen {
    pub parts: Vec<Part>,
    pub elements: Vec<IUIAutomationElement>,
    pub cut: bool,
}

impl Eyes {
    pub fn new() -> windows::core::Result<Self> {
        // SAFETY: COM on this thread; it is never left, because the thread ends with its program.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            let patient: IUIAutomation2 = uia.cast()?;
            // Otherwise every press would give the element the keyboard first, and bring its window to the front.
            patient.SetAutoSetFocus(false)?;
            patient.SetConnectionTimeout(ANSWERS)?;
            patient.SetTransactionTimeout(ANSWERS)?;
            let ask = uia.CreateCacheRequest()?;
            for property in [
                UIA_RuntimeIdPropertyId,
                UIA_ControlTypePropertyId,
                UIA_NamePropertyId,
                UIA_BoundingRectanglePropertyId,
                UIA_IsEnabledPropertyId,
                UIA_IsOffscreenPropertyId,
                UIA_IsPasswordPropertyId,
                UIA_HasKeyboardFocusPropertyId,
                UIA_NativeWindowHandlePropertyId,
                UIA_IsInvokePatternAvailablePropertyId,
                UIA_IsTogglePatternAvailablePropertyId,
                UIA_IsSelectionItemPatternAvailablePropertyId,
                UIA_IsExpandCollapsePatternAvailablePropertyId,
                UIA_IsValuePatternAvailablePropertyId,
                UIA_IsTextPatternAvailablePropertyId,
                UIA_ValueIsReadOnlyPropertyId,
                UIA_ToggleToggleStatePropertyId,
                UIA_SelectionItemIsSelectedPropertyId,
                UIA_ExpandCollapseExpandCollapseStatePropertyId,
            ] {
                ask.AddProperty(property)?;
            }
            let worth = uia.ControlViewCondition()?;
            let walk = uia.ControlViewWalker()?;
            Ok(Self { uia, ask, worth, walk })
        }
    }

    /// `all`: also the lines of lists that are scrolled away.
    pub fn look(&self, line: &Line, windows: &[HWND], all: bool) -> Step<Seen> {
        let until = Instant::now() + LOOKS;
        let has_bar = windows.first().is_some_and(|w| old::bar(*w).is_some());
        let mut look = Look {
            eyes: self,
            line,
            until,
            seen: Seen::default(),
            menus: windows
                .iter()
                .skip(1)
                .filter(|it| list::is_menu(&list::class(**it)))
                .map(|it| list::room(*it))
                .collect(),
            known: HashSet::new(),
            values: 0,
            has_bar,
            all,
            goes_on: false,
            page: false,
            page_until: None,
        };
        for (n, window) in windows.iter().enumerate() {
            // SAFETY: asks about a window that may be gone; then it is an error.
            let root = unsafe { self.uia.ElementFromHandleBuildCache(*window, &self.ask) };
            let root = match root {
                Ok(root) => root,
                Err(_) if n > 0 => continue,
                Err(why) => return Err(no(why)),
            };
            let room = list::room(*window);
            look.one(&root, vec![n as i32], usize::from(n > 0), room, if n > 0 { "dialog" } else { "window" })?;
        }
        Ok(look.seen)
    }

    /// Whether it is still there and still the same. An element keeps its place when a program writes something else on
    /// it, so its name counts, too.
    pub fn still(&self, element: &IUIAutomationElement, part: &Part) -> Step<bool> {
        // SAFETY: two questions about an element that may be gone.
        let (name, on) = unsafe { (element.CurrentName(), element.CurrentIsEnabled()) };
        let (Ok(name), Ok(on)) = (name, on) else {
            return Err(part.no("is gone. Look again."));
        };
        let name = even(&name);
        if name != part.name {
            let now = crate::words::short(&name);
            return Err(part.no(&format!("is something else now: \"{now}\". Look again.")));
        }
        Ok(on.as_bool())
    }

    /// Invoke only queues a press. A busy page can still get it later, so never send it again.
    pub fn listen(&self, line: &Line, it: &IUIAutomationElement, press: impl FnOnce() -> Step<()>) -> Step<()> {
        let n = line.shared.board().act.presses;
        let ear: IUIAutomationEventHandler = Ear(line.shared.clone(), n).into();
        let event = UIA_Invoke_InvokedEventId;
        // SAFETY: only this element. The same thread takes the listener off below.
        unsafe { self.uia.AddAutomationEventHandler(event, it, TreeScope_Element, None, &ear) }.map_err(no)?;
        let once = || {
            line.go()?;
            press()?;
            let until = Instant::now() + Duration::from_millis(450);
            loop {
                if line.wait(Duration::from_millis(10), |b| (b.heard == n).then_some(()))?.is_some() || changed(it) {
                    return Ok(());
                }
                if Instant::now() >= until {
                    return Err("The page has not answered to this press yet, so look before you press again.".into());
                }
            }
        };
        let done = once();
        // SAFETY: as above.
        let _ = unsafe { self.uia.RemoveAutomationEventHandler(event, it, &ear) };
        done
    }
}

/// Some documents keep the invariant locale even after loading.
pub fn language(line: &Line, it: &IUIAutomationElement, until: Instant) -> Step<bool> {
    const INVARIANT: i32 = 127;
    // SAFETY: the document or button may be gone. The caller checks again before pressing.
    while unsafe { it.CurrentCulture() } == Ok(INVARIANT) {
        if Instant::now() >= until {
            return Ok(false);
        }
        line.pause(Duration::from_millis(10))?;
    }
    Ok(true)
}

/// Hears that something was really pressed.
#[implement(IUIAutomationEventHandler)]
struct Ear(Arc<Shared>, u64);

impl IUIAutomationEventHandler_Impl for Ear_Impl {
    fn HandleAutomationEvent(&self, _: Ref<IUIAutomationElement>, _: UIA_EVENT_ID) -> windows::core::Result<()> {
        self.0.note(|board| board.heard = board.heard.max(self.1));
        Ok(())
    }
}

/// Chromium answers a toggle or a choice with its new state instead of an Invoke event.
fn changed(it: &IUIAutomationElement) -> bool {
    // SAFETY: compare with the last look. No answer proves nothing.
    let now = |p| unsafe { it.GetCurrentPropertyValue(p) }.ok();
    let changed = |p| number(it, p).zip(now(p).and_then(|v| i32::try_from(&v).ok())).is_some_and(|(a, b)| a != b);
    flag(it, UIA_IsTogglePatternAvailablePropertyId) && changed(UIA_ToggleToggleStatePropertyId)
        || flag(it, UIA_IsExpandCollapsePatternAvailablePropertyId)
            && changed(UIA_ExpandCollapseExpandCollapseStatePropertyId)
        || (flag(it, UIA_IsSelectionItemPatternAvailablePropertyId)
            && !flag(it, UIA_SelectionItemIsSelectedPropertyId)
            && now(UIA_SelectionItemIsSelectedPropertyId).is_some_and(|v| bool::try_from(&v) == Ok(true)))
}

struct Look<'a> {
    eyes: &'a Eyes,
    line: &'a Line,
    until: Instant,
    seen: Seen,
    /// Where the menus are that hang open now.
    menus: Vec<Room>,
    known: HashSet<Vec<i32>>,
    values: usize,
    has_bar: bool,
    all: bool,
    /// The list that was just read has more lines.
    goes_on: bool,
    page: bool,
    page_until: Option<Instant>,
}

impl Look<'_> {
    fn is_over(&self) -> bool {
        let now = Instant::now();
        now >= self.until && (self.seen.parts.len() >= LARGE || now >= self.until + 2 * LOOKS)
    }

    /// `place` is its number for programs that give it none: the way to it from the top.
    fn one(
        &mut self,
        it: &IUIAutomationElement,
        place: Vec<i32>,
        deep: usize,
        clip: Room,
        top: &'static str,
    ) -> Step<()> {
        self.line.go()?;
        // SAFETY: everything asked here is already with us.
        let (key, kind, name, room, off, password, own) = unsafe {
            (
                key(it),
                it.CachedControlType().unwrap_or_default(),
                even(&it.CachedName().unwrap_or_default()),
                it.CachedBoundingRectangle().map(Room::from).unwrap_or_default(),
                it.CachedIsOffscreen().is_ok_and(|b| b.as_bool()),
                it.CachedIsPassword().is_ok_and(|b| b.as_bool()),
                it.CachedNativeWindowHandle().unwrap_or_default(),
            )
        };
        let key = if key.is_empty() { place.clone() } else { key };
        // What is around a window is the person's: closing it, moving it. An old menu is read without opening it.
        let around = matches!(kind, UIA_TitleBarControlTypeId | UIA_ScrollBarControlTypeId)
            || kind == UIA_MenuBarControlTypeId && self.has_bar;
        if around || !self.known.insert(key.clone()) {
            return Ok(());
        }
        // A dialog belongs to its window and stands where it wants, also beside it.
        let clip = if deep > 0 && list::is_top(own) { list::room(own) } else { clip };
        // The line of an open menu belongs to the word above it, and lies in the menu.
        let menu = self.menus.iter().find(|menu| kind == UIA_MenuItemControlTypeId && menu.holds(room.middle()));
        let clip = menu.copied().unwrap_or(clip);
        let has = |property| flag(it, property);
        let field = has(UIA_IsValuePatternAvailablePropertyId) && !has(UIA_ValueIsReadOnlyPropertyId);
        let mut role = if deep == 0 || top == "dialog" && self.seen.parts.last().is_none_or(|p| p.deep >= deep) {
            Role::Group(top)
        } else if list::kind(own) == Kind::Field {
            Role::Thing("field")
        } else {
            role(kind, &has)
        };
        let hidden = {
            let mut board = self.line.shared.board();
            // SAFETY: only compares and asks for a style.
            if password || is_password(own) {
                board.hidden.insert(key.clone());
            }
            board.hidden.contains(&key)
        };
        if hidden {
            role = Role::Thing("password");
        }
        // What a field with a list holds shows only while it is open.
        let folded =
            role == Role::Thing("choice") && number(it, UIA_ExpandCollapseExpandCollapseStatePropertyId) != Some(1);
        let whole = hidden || folded || role == Role::Thing("slider") || list::kind(own) == Kind::Field;
        // Chromium exposes the buttons before it listens to them. The fuller tree brings the page language.
        let parent_page = self.page;
        // SAFETY: questions about the document in this window. It may go away.
        self.page = parent_page
            || kind == UIA_DocumentControlTypeId && unsafe { it.CurrentFrameworkId() }.is_ok_and(|s| s == "Chrome");
        if !parent_page && self.page && !self.line.shared.board().mute.contains(&key) {
            let until = *self.page_until.get_or_insert_with(|| Instant::now() + Duration::from_millis(350));
            if !language(self.line, it, until)? {
                self.line.shared.board().mute.insert(key.clone());
            }
        }
        let children = if whole { vec![] } else { self.children(it, kind, room.cut(clip))? };
        if role == Role::Thing("field") && !children.is_empty() && kind == UIA_DocumentControlTypeId {
            role = Role::Group("document");
        }
        let seen = room.cut(clip).any() && !(off && room.cut(clip) != room);
        let mut part = Part {
            page: self.page,
            key,
            deep,
            role,
            name,
            hidden,
            room,
            seen,
            states: states(it, role, &has),
            field: field || matches!(role, Role::Thing("field" | "password" | "slider")),
            at: self.seen.elements.len(),
            value: String::new(),
        };
        if std::mem::take(&mut self.goes_on) {
            part.states.push("goes on");
        }
        let tells = match role {
            Role::Thing("field" | "choice" | "slider") | Role::Group("progress") => true,
            // What is chosen in it can be scrolled away.
            Role::Thing("list") => true,
            Role::Thing("option") => has(UIA_IsValuePatternAvailablePropertyId),
            _ => false,
        };
        if !hidden && tells && self.values < VALUES {
            self.values += 1;
            part.value = if role == Role::Thing("list") { chosen(it) } else { value(it, 400) };
        }
        // A window that folds something in keeps its size at zero.
        let inner = if matches!(role, Role::Other | Role::Thing(_) | Role::Group(_)) && room.any() {
            room.cut(clip)
        } else {
            clip
        };
        self.seen.parts.push(part);
        self.seen.elements.push(it.clone());
        for (n, child) in children.iter().enumerate() {
            let place = place.iter().copied().chain([n as i32]).collect();
            self.one(child, place, deep + 1, inner, top)?;
        }
        self.page = parent_page;
        Ok(())
    }

    fn children(
        &mut self,
        it: &IUIAutomationElement,
        kind: UIA_CONTROLTYPE_ID,
        clip: Room,
    ) -> Step<Vec<IUIAutomationElement>> {
        if self.is_over() {
            self.seen.cut = true;
            return Ok(vec![]);
        }
        let long = matches!(
            kind,
            UIA_ListControlTypeId | UIA_DataGridControlTypeId | UIA_TableControlTypeId | UIA_TreeControlTypeId
        );
        if long {
            return self.lines(it, clip);
        }
        let mut found = vec![];
        // SAFETY: questions about elements that may be gone; then there are none.
        unsafe {
            if let Ok(all) = it.FindAllBuildCache(TreeScope_Children, &self.eyes.worth, &self.eyes.ask) {
                for n in 0..all.Length().unwrap_or(0) {
                    found.extend(all.GetElement(n).ok());
                }
            }
        }
        Ok(found)
    }

    /// The lines of a list, one by one: those in sight, or the first ones. An old list has thousands, and each question
    /// about one takes milliseconds.
    fn lines(&mut self, it: &IUIAutomationElement, clip: Room) -> Step<Vec<IUIAutomationElement>> {
        let eyes = self.eyes;
        let mut found = vec![];
        let mut shown = false;
        // SAFETY: questions about elements that may be gone; then there are none.
        unsafe {
            let first = eyes.walk.GetFirstChildElementBuildCache(it, &eyes.ask).ok();
            // What stands above the lines, as the names of the columns do, comes first in any case.
            let head = first.filter(|f| f.CachedControlType() == Ok(UIA_HeaderControlTypeId));
            let top = if self.all { None } else { eyes.first_in_sight(it) };
            let mut next = match (top, &head) {
                (Some(top), _) => Some(top),
                (None, Some(head)) => eyes.walk.GetNextSiblingElementBuildCache(head, &eyes.ask).ok(),
                (None, None) => eyes.walk.GetFirstChildElementBuildCache(it, &eyes.ask).ok(),
            };
            found.extend(head);
            while let Some(line) = next {
                self.line.go()?;
                let room = line.CachedBoundingRectangle().map(Room::from).unwrap_or_default();
                let seen = room.cut(clip).any();
                if found.len() >= ROWS || self.is_over() || (shown && !seen && !self.all) {
                    self.goes_on = true;
                    break;
                }
                // The bar beside the lines is always in sight.
                shown |= seen && line.CachedControlType() != Ok(UIA_ScrollBarControlTypeId);
                next = eyes.walk.GetNextSiblingElementBuildCache(&line, &eyes.ask).ok();
                found.push(line);
            }
        }
        Ok(found)
    }
}

impl Eyes {
    pub fn lines_inside(&self, it: &IUIAutomationElement) -> Vec<IUIAutomationElement> {
        // SAFETY: questions about elements that may be gone; then there are none.
        unsafe {
            let kind = VARIANT::from(UIA_ListItemControlTypeId.0);
            let all = self
                .uia
                .CreatePropertyCondition(UIA_ControlTypePropertyId, &kind)
                .and_then(|lines| it.FindAllBuildCache(TreeScope_Descendants, &lines, &self.ask));
            let Ok(all) = all else { return vec![] };
            (0..all.Length().unwrap_or(0).min(2000)).filter_map(|n| all.GetElement(n).ok()).collect()
        }
    }

    /// The upper line of an old list that is scrolled down, without asking for all above it.
    fn first_in_sight(&self, it: &IUIAutomationElement) -> Option<IUIAutomationElement> {
        // SAFETY: questions about a list that may be gone.
        unsafe {
            let own = it.CachedNativeWindowHandle().ok().filter(|own| !own.is_invalid())?;
            let top = old::top_line(own)?;
            // The first ones are walked to: that is as quick.
            if top < 20 {
                return None;
            }
            let kind = |kind: UIA_CONTROLTYPE_ID| {
                self.uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(kind.0))
            };
            let lines = self
                .uia
                .CreateOrCondition(&kind(UIA_ListItemControlTypeId).ok()?, &kind(UIA_DataItemControlTypeId).ok()?);
            // Nothing else is asked about the thousands that are not shown.
            let all = it.FindAll(TreeScope_Children, &lines.ok()?).ok()?;
            all.GetElement(top as i32).ok()?.BuildUpdatedCache(&self.ask).ok()
        }
    }
}

/// What it is, in the words that a page has for it.
fn role(kind: UIA_CONTROLTYPE_ID, has: &impl Fn(UIA_PROPERTY_ID) -> bool) -> Role {
    let pressable = has(UIA_IsInvokePatternAvailablePropertyId)
        || has(UIA_IsTogglePatternAvailablePropertyId)
        || has(UIA_IsSelectionItemPatternAvailablePropertyId);
    let writes = has(UIA_IsValuePatternAvailablePropertyId) || has(UIA_IsTextPatternAvailablePropertyId);
    match kind {
        UIA_ButtonControlTypeId | UIA_SplitButtonControlTypeId => Role::Thing("button"),
        UIA_CheckBoxControlTypeId => Role::Thing("checkbox"),
        UIA_RadioButtonControlTypeId => Role::Thing("radio"),
        UIA_HyperlinkControlTypeId => Role::Thing("link"),
        UIA_EditControlTypeId | UIA_SpinnerControlTypeId => Role::Thing("field"),
        UIA_DocumentControlTypeId if writes => Role::Thing("field"),
        UIA_ComboBoxControlTypeId => Role::Thing("choice"),
        UIA_SliderControlTypeId => Role::Thing("slider"),
        UIA_ListControlTypeId => Role::Thing("list"),
        UIA_DataGridControlTypeId | UIA_TableControlTypeId => Role::Thing("table"),
        UIA_TreeControlTypeId => Role::Thing("tree"),
        UIA_ListItemControlTypeId | UIA_DataItemControlTypeId => Role::Thing("option"),
        UIA_TreeItemControlTypeId => Role::Thing("tree item"),
        UIA_TabItemControlTypeId => Role::Thing("tab"),
        UIA_MenuItemControlTypeId => Role::Thing("menu item"),
        UIA_HeaderControlTypeId => Role::Other,
        UIA_HeaderItemControlTypeId if pressable => Role::Thing("column"),
        UIA_HeaderItemControlTypeId => Role::Cell,
        UIA_TextControlTypeId if !pressable => Role::Words,
        _ if pressable => Role::Thing("pressable"),
        UIA_GroupControlTypeId => Role::Group("group"),
        UIA_ToolBarControlTypeId => Role::Group("toolbar"),
        UIA_MenuBarControlTypeId | UIA_MenuControlTypeId => Role::Group("menu"),
        UIA_WindowControlTypeId => Role::Group("dialog"),
        UIA_ImageControlTypeId => Role::Group("image"),
        UIA_StatusBarControlTypeId => Role::Group("status"),
        UIA_ProgressBarControlTypeId => Role::Group("progress"),
        UIA_DocumentControlTypeId => Role::Group("document"),
        _ => Role::Other,
    }
}

fn states(it: &IUIAutomationElement, role: Role, has: &impl Fn(UIA_PROPERTY_ID) -> bool) -> Vec<&'static str> {
    let mut states = vec![];
    if !matches!(role, Role::Thing(_)) {
        return states;
    }
    let number = |property| number(it, property);
    if has(UIA_IsTogglePatternAvailablePropertyId) {
        states.push(match number(UIA_ToggleToggleStatePropertyId) {
            Some(1) => "on",
            Some(2) => "partly on",
            _ => "off",
        });
    } else if role == Role::Thing("radio") {
        states.push(if has(UIA_SelectionItemIsSelectedPropertyId) { "on" } else { "off" });
    } else if has(UIA_SelectionItemIsSelectedPropertyId) {
        states.push("chosen");
    }
    if has(UIA_IsExpandCollapsePatternAvailablePropertyId) && role != Role::Thing("choice") {
        match number(UIA_ExpandCollapseExpandCollapseStatePropertyId) {
            Some(0) => states.push("closed"),
            Some(1 | 2) => states.push("open"),
            _ => {}
        }
    }
    // SAFETY: everything asked here is already with us.
    let (on, keys) = unsafe { (it.CachedIsEnabled(), it.CachedHasKeyboardFocus()) };
    if on.is_ok_and(|on| !on.as_bool()) {
        states.push("switched off");
    } else if role == Role::Thing("field") && has(UIA_ValueIsReadOnlyPropertyId) {
        states.push("read only");
    }
    if keys.is_ok_and(|keys| keys.as_bool()) {
        states.push("has the keyboard");
    }
    states
}

/// What stands in a field. Never to be called for a password.
pub fn value(it: &IUIAutomationElement, most: i32) -> String {
    // SAFETY: questions about an element that may be gone; then nothing stands in it.
    unsafe {
        if let Ok(value) = it.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            && let Ok(words) = value.CurrentValue()
        {
            return words.to_string();
        }
        if let Ok(range) = it.GetCurrentPatternAs::<IUIAutomationRangeValuePattern>(UIA_RangeValuePatternId)
            && let Ok(number) = range.CurrentValue()
        {
            return format!("{number}");
        }
        it.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
            .and_then(|text| text.DocumentRange()?.GetText(most))
            .map(|words| words.to_string())
            .unwrap_or_default()
    }
}

/// The names of what is chosen in a list, the first few.
fn chosen(it: &IUIAutomationElement) -> String {
    // SAFETY: questions about elements that may be gone; then nothing is chosen.
    unsafe {
        let all = it
            .GetCurrentPatternAs::<IUIAutomationSelectionPattern>(UIA_SelectionPatternId)
            .and_then(|list| list.GetCurrentSelection());
        let Ok(all) = all else { return String::new() };
        let names = (0..all.Length().unwrap_or(0).min(5)).filter_map(|n| all.GetElement(n).ok()?.CurrentName().ok());
        names.map(|name| even(&name)).collect::<Vec<_>>().join(", ")
    }
}

fn flag(it: &IUIAutomationElement, property: UIA_PROPERTY_ID) -> bool {
    // SAFETY: it is already with us.
    unsafe { it.GetCachedPropertyValue(property) }.is_ok_and(|v| bool::try_from(&v).unwrap_or(false))
}

fn number(it: &IUIAutomationElement, property: UIA_PROPERTY_ID) -> Option<i32> {
    // SAFETY: it is already with us.
    unsafe { it.GetCachedPropertyValue(property) }.ok().and_then(|v| i32::try_from(&v).ok())
}

fn key(it: &IUIAutomationElement) -> Vec<i32> {
    // SAFETY: a list of numbers that is ours, read inside its own bounds and given back.
    unsafe {
        let Ok(list) = it.GetRuntimeId() else { return vec![] };
        let mut key = vec![];
        let mut data = std::ptr::null_mut();
        if let Ok(last) = SafeArrayGetUBound(list, 1)
            && SafeArrayAccessData(list, &mut data).is_ok()
        {
            key = std::slice::from_raw_parts(data.cast::<i32>(), (last + 1).max(0) as usize).to_vec();
            let _ = SafeArrayUnaccessData(list);
        }
        let _ = SafeArrayDestroy(list);
        key
    }
}

fn even(words: &BSTR) -> String {
    // The key that opens it is not a part of its name.
    words.to_string().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Why a question had no answer, in words that help.
pub fn no(why: windows::core::Error) -> No {
    match why.code().0 as u32 {
        UIA_E_ELEMENTNOTAVAILABLE => "It is gone. Look again.".into(),
        UIA_E_ELEMENTNOTENABLED => "It is switched off.".into(),
        late if TOO_LATE.contains(&late) => "The program does not answer.".into(),
        _ => format!("The program refused it: {}.", why.message().trim_end_matches(['.', '\r', '\n', ' '])).into(),
    }
}

/// The window of a browser inside a program, or the program's own when it is one. Such a program makes its tree when the
/// first one asks, and hears keys only there.
pub fn browser(root: HWND) -> Option<HWND> {
    if list::class(root).starts_with("Chrome_WidgetWin") {
        return Some(root);
    }
    list::inside(Some(root)).into_iter().find(|it| list::class(*it) == "Chrome_WidgetWin_1")
}
