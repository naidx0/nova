//! The work pane's panels by name (click the plus and choose which ones you want):
//! the header's + lists them, a pick opens the pane beside the chat on it (T3 Code's right panel, MIT, T3 Tools Inc.:
//! its + adds a surface and shows it), a pick of the one showing shuts it, and each thread keeps its choice.

use std::cell::Cell;

use gpui::{App, Entity, SharedString, Window};
use nova_shell::Route;

use super::{data, update, PaneState, Tab};
use crate::pages::foundations::settings;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    /// The diff.
    Changes,
    /// What the thread made, and the files it opens.
    Files,
    /// The editor on the thread's code.
    Code,
    /// The live browser.
    Browser,
    Preview,
}

impl Panel {
    pub const ALL: [Panel; 5] = [Panel::Changes, Panel::Files, Panel::Code, Panel::Browser, Panel::Preview];

    /// Its menu row's id and its stored word.
    pub fn key(self) -> &'static str {
        match self {
            Panel::Changes => "changes",
            Panel::Files => "files",
            Panel::Code => "code",
            Panel::Browser => "browser",
            Panel::Preview => "preview",
        }
    }

    pub fn words(self) -> &'static str {
        match self {
            Panel::Changes => "Changes",
            Panel::Files => "Files",
            Panel::Code => "Code",
            Panel::Browser => "Browser",
            Panel::Preview => "Preview",
        }
    }

    /// The pane tab's own glyph; Code wears the kit's braces (the file with brackets did not fit that word).
    pub fn glyph(self) -> &'static str {
        match self {
            Panel::Code => "braces",
            p => super::widgets::tab_glyph(p.words()).unwrap_or("layout"),
        }
    }

    pub fn parse(key: &str) -> Option<Panel> {
        Panel::ALL.into_iter().find(|p| p.key() == key)
    }
}

/// The panel the pane shows; none while it is shut, or on a tab the + does not list (the pull request, the terminal,
/// a remote screen).
pub fn showing(s: &PaneState) -> Option<Panel> {
    if !s.open {
        return None;
    }
    match s.tab {
        Tab::Changes => Some(Panel::Changes),
        Tab::Files if s.outputs_list => Some(Panel::Files),
        Tab::Files if s.picked == Some(Panel::Code) || data::Kind::of(&s.file) == data::Kind::Code => Some(Panel::Code),
        Tab::Files => Some(Panel::Files),
        Tab::Remote if !s.remote_desktop => Some(Panel::Browser),
        Tab::Preview => Some(Panel::Preview),
        Tab::Remote | Tab::Pr | Tab::Terminal => None,
    }
}

/// One click: the pane opens on `p` beside the chat, or shuts when `p` is what it shows.
pub fn pick(s: &mut PaneState, p: Panel) {
    if showing(s) == Some(p) {
        s.open = false;
        return;
    }
    s.open = true;
    s.picked = Some(p);
    match p {
        Panel::Changes => s.tab = Tab::Changes,
        Panel::Files => {
            s.tab = Tab::Files;
            s.outputs_list = true;
        }
        Panel::Code => {
            // The editor on the thread's code: the open code file, else the first editor tab's.
            if data::Kind::of(&s.file) != data::Kind::Code {
                if let Some(f) = s.editors.first().cloned() {
                    s.open_file(f);
                }
            }
            s.tab = Tab::Files;
            s.outputs_list = false;
        }
        Panel::Browser => {
            s.tab = Tab::Remote;
            s.remote_desktop = false;
        }
        Panel::Preview => s.tab = Tab::Preview,
    }
}

/// The thread (or channel) a route's pane belongs to: its choice is kept under this key.
pub fn thread_key(route: &Route) -> Option<SharedString> {
    match route {
        Route::Thread(_, t) => Some(t.clone()),
        Route::Channel(c) => Some(c.clone()),
        Route::Surface(host, _) => thread_key(host),
        _ => None,
    }
}

/// The settings key of `thread`'s choice.
fn stored_key(thread: &str) -> String {
    format!("panel.{thread}")
}

/// What `thread` last showed: `Some(None)` when the person shut the pane, `None` before any choice.
pub fn stored(thread: &str) -> Option<Option<Panel>> {
    settings::get(&stored_key(thread)).map(|v| Panel::parse(&v))
}

/// Opens a thread's pane as it was left.
pub fn restore(s: &mut PaneState, choice: Option<Panel>) {
    s.open = false;
    if let Some(p) = choice {
        pick(s, p);
    }
}

/// Keeps what the pane shows for its thread once it changes from how it opened: a panel, or shut; a tab the + does
/// not list leaves the last choice.
pub fn keep(st: &Entity<PaneState>, cx: &mut App) {
    let (key, now, was) = {
        let s = st.read(cx);
        (s.panel_key.clone(), (s.open, showing(s)), s.panel_was)
    };
    if was == Some(now) {
        return;
    }
    st.update(cx, |s, _| s.panel_was = Some(now));
    let (Some(key), Some(_)) = (key, was) else { return };
    match now {
        (_, Some(p)) => settings::set(&stored_key(&key), p.key()),
        (false, None) => settings::set(&stored_key(&key), "none"),
        (true, None) => {}
    }
}

/// The + menu's id: its rows are `panels-<key>`.
pub const MENU: &str = "panels";

thread_local! {
    /// Where the + was drawn, for the menu to hang from.
    static SLOT: nova_kit::overlays::AnchorSlot = nova_kit::overlays::AnchorSlot::new();
    /// A scene asks the + menu open: it opens once the + has been drawn.
    static STAGED_OPEN: Cell<bool> = const { Cell::new(false) };
    /// The wait for the anchor's first layout before the staged menu opens: a few frames, not forever.
    static WAIT: nova_kit::motion::LayoutWait = const { nova_kit::motion::LayoutWait::new() };
}

/// A scene: the + menu opens once its button is drawn.
pub fn stage_open() {
    STAGED_OPEN.with(|o| o.set(true));
}

/// Every other scene: the + menu shut.
pub(super) fn unstage() {
    STAGED_OPEN.with(|o| o.set(false));
}

/// The + menu's rows, the one showing lit.
pub(crate) fn menu(st: &Entity<PaneState>, anchor: nova_kit::overlays::Rect, align: nova_kit::overlays::Align, window: &mut Window, cx: &mut App) {
    use nova_kit::overlays::{Lead, MenuEntry, MenuItem, Placement, Side};
    let now = showing(st.read(cx));
    let entries = Panel::ALL
        .into_iter()
        .map(|p| {
            let st = st.clone();
            MenuEntry::Item(MenuItem::new(p.key(), Lead::Icon(p.glyph()), p.words()).on_select(move |w, cx| update(&st, w, cx, |s| pick(s, p))))
        })
        .collect();
    let lit = now.and_then(|n| Panel::ALL.iter().position(|p| *p == n));
    let at = Placement::new(Side::Bottom, align).gap(nova_kit::units::sp_3);
    nova_kit::overlays::open_menu(MENU, anchor, at, super::widgets::PANE_MORE_W, entries, lit, None, window, cx);
}

/// The +'s name, on hover.
pub const NAME: &str = "Add panel";

/// The header's + (three buttons with distinct jobs, this one "Add panel"): it lists the panels by name (T3
/// Code's "Add panel surface"), its menu hung from its `align` edge.
pub fn plus(st: &Entity<PaneState>, align: nova_kit::overlays::Align, window: &mut Window, cx: &mut App) -> gpui::AnyElement {
    use gpui::prelude::FluentBuilder;
    use gpui::{div, InteractiveElement, IntoElement, ParentElement, Styled};
    use nova_kit::controls::Button;
    use nova_kit::overlays::KitTooltip;
    let slot = SLOT.with(Clone::clone);
    if STAGED_OPEN.with(Cell::get) && !nova_kit::overlays::is_open(MENU, cx) {
        match slot.rect(cx) {
            Some(anchor) => {
                STAGED_OPEN.with(|o| o.set(false));
                WAIT.with(|w| w.reset());
                let st = st.clone();
                window.defer(cx, move |w, cx| menu(&st, anchor, align, w, cx));
            }
            // An anchor never laid out (hidden, 0 high) gives up the staged menu after a few frames.
            None => {
                if !WAIT.with(|w| w.retry(window)) {
                    STAGED_OPEN.with(|o| o.set(false));
                    WAIT.with(|w| w.reset());
                }
            }
        }
    }
    let st = st.clone();
    // A scene's held tooltip (the header shot): the kit's own chip under the +, where the pointer's would hang.
    let held = crate::chat::obs::staged().and_then(|s| s.tip) == Some("hdr-panels");
    div()
        .id("hdr-panels-tip")
        .debug_selector(|| "hdr-panels".into())
        .relative()
        .kit_tooltip(NAME)
        .child(slot.probe())
        .child(Button::icon_only("hdr-panels", crate::chat::WORK_PANEL_GLYPH).icon_size(crate::chat::HEADER_ICON).on_click(move |_, w, cx| {
            let Some(anchor) = slot.rect(cx) else { return };
            menu(&st, anchor, align, w, cx);
        }))
        .when(held, |d| {
            let chip = (nova_kit::overlays::Tooltip::text(NAME))(window, cx);
            d.child(div().absolute().top_full().right_0().mt(nova_kit::u(nova_kit::units::sp_2)).child(gpui::deferred(chip).with_priority(nova_kit::units::layer::TIP)))
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pick_opens_its_panel_and_the_same_pick_shuts_it() {
        let mut s = PaneState::with(None, true);
        s.open = false;
        assert_eq!(showing(&s), None, "control: shut, it shows none");
        for p in Panel::ALL {
            pick(&mut s, p);
            assert_eq!(showing(&s), Some(p), "{p:?} opens");
        }
        pick(&mut s, Panel::Preview);
        assert!(!s.open, "the one showing shuts");
        pick(&mut s, Panel::Files);
        pick(&mut s, Panel::Code);
        assert_eq!(showing(&s), Some(Panel::Code), "Files and Code share a tab but not a pick");
        assert_eq!(data::Kind::of(&s.file), data::Kind::Code, "Code opens a code file");
    }

    #[test]
    fn a_choice_reads_back_from_its_word() {
        for p in Panel::ALL {
            assert_eq!(Panel::parse(p.key()), Some(p));
        }
        assert_eq!(Panel::parse("none"), None);
        let r = Route::Surface(Box::new(Route::Thread("site-launch".into(), "signup-form".into())), "browser".into());
        assert_eq!(thread_key(&r).as_deref(), Some("signup-form"), "a pane key keeps its thread's choice");
    }
}
