//! New's place picks (Fable decision, Nov 23; review 13 §3-6): the computer, the project, the workspace and the branch,
//! one quiet row over New's chat box (Max, Nov 27 2026: nothing hangs under any box; the model is the box's tail and a
//! started thread's place is in Details). Plain items, no fill at rest, no hairline, after T3 Code's BranchToolbar (MIT,
//! T3 Tools Inc.). Review 13 §3: an item shows its whole word or its icon alone, never a cut word. Short of room, items
//! go to their icon in a fixed order: the project first, then the computer and the workspace, then the branch. The
//! tooltip carries the full name.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{canvas, div, AnyElement, App, Div, Hsla, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::{fade_listener, hover_mix, hover_state, mix};
use nova_kit::overlays::{AnchorSlot, Rect, Tooltip};
use nova_kit::typeface::text_width;
use nova_kit::{icon, label, u, ActiveTheme, Role};

/// The row's height, and each item's: the kit's one pick size, New's Coding thread and Chat channel pills' (walk r5,
/// owner Nov 29, 05: "keep stuff universal sizes"; it was 24 with meta type).
pub const H: f32 = nova_kit::controls::segmented::PICK_H;
/// The row's distance over New's chat box.
pub const GAP: f32 = 6.0;
/// The strip's inset from the box's edges, each side.
pub const INSET: f32 = 4.0;
/// An item's padding each side, and the room between items.
pub const PAD: f32 = nova_kit::controls::segmented::PICK_PAD;
pub const ITEM_GAP: f32 = 4.0;
/// The lead icon, its gap to the word, the word's gap to the chevron, the chevron.
pub const ICON: f32 = nova_kit::controls::segmented::PICK_ICON;
pub const ICON_GAP: f32 = nova_kit::controls::segmented::PICK_ICON_GAP;
pub const CHEVRON_GAP: f32 = 2.0;
pub const CHEVRON: f32 = 12.0;
/// Every word in the strip: the pick words, ranked by colour alone.
pub const WORD: Role = nova_kit::controls::segmented::PICK_WORD;
/// An item shrunk to its icon.
pub const ICON_ONLY: f32 = ICON + 2.0 * PAD;
/// The four icons, one each, and one git glyph in the strip (review 13 §5: the workspace's git-fork beside the
/// branch's git-branch read as two GitHub icons).
pub const COMPUTER_ICON: &str = "laptop";
pub const CLOUD_ICON: &str = "cloud-computer";
pub const FOLDER_ICON: &str = "folder";
/// The folder item's lead under the box (Max, Nov 26): a quiet open folder, never a project tile.
pub const FOLDER_OPEN_ICON: &str = "folder-open";
pub const WORKSPACE_ICON: &str = "layers";
pub const BRANCH_ICON: &str = "git-branch";
/// The workspace words: New's two picks, and a thread's own worktree.
pub const LOCAL: &str = "Local";
pub const NEW_WORKTREE: &str = "New worktree";
pub const WORKTREE: &str = "Worktree";

/// The model control drawn in a row (a Pilot's Details, Settings): the same parts at a row's size, where the strip's
/// are slimmer.
pub const ROW_LOGO: f32 = 16.0;
pub const ROW_LOGO_GAP: f32 = 8.0;
pub const ROW_LEVEL_GAP: f32 = 6.0;
pub const ROW_CHEVRON_GAP: f32 = 6.0;
pub const ROW_CHEVRON: f32 = 14.0;
/// What Details' Context block offers.
pub const COMPACT: &str = "Compact context";

pub use nova_kit::controls::composer::{context_tone, ContextUse, CONTEXT_HIGH, CONTEXT_WARN};

/// When an item goes to its icon as the strip runs short of room (review 13 §3); lower goes first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Give {
    /// The project: first.
    FolderToIcon,
    /// The computer ("This computer", or another one's name).
    ComputerToIcon,
    /// The workspace word.
    WorkspaceToIcon,
    /// The branch's name.
    BranchToIcon,
}

/// Which items keep their words in `avail` px: each `(give, whole, icon)` is an item's rank and its two widths; the
/// lowest rank goes to its icon first until the row fits. `fixed` is the room the rest of the row takes.
pub fn fit(avail: f32, fixed: f32, items: &[(Give, f32, f32)]) -> Vec<bool> {
    let mut words = vec![true; items.len()];
    let gaps = ITEM_GAP * items.len().saturating_sub(1) as f32;
    let need = |words: &[bool]| fixed + gaps + items.iter().zip(words).map(|(i, &w)| if w { i.1 } else { i.2 }).sum::<f32>();
    let mut order: Vec<usize> = (0..items.len()).collect();
    nova_data::sequence_core::sort::by_key(&mut order, |&k| items[k].0);
    for k in order {
        if need(&words) <= avail {
            break;
        }
        words[k] = false;
    }
    words
}

/// A strip's width as last drawn, kept per strip so the next frame lays out to it (one frame behind a resize, which
/// the probe answers with a refresh).
fn last_width(sel: &'static str, window: &mut Window, cx: &mut App) -> Rc<Cell<f32>> {
    window.use_keyed_state(gpui::ElementId::Name(format!("strip-width-{sel}").into()), cx, |_, _| Rc::new(Cell::new(f32::MAX))).read(cx).clone()
}

/// What leads an item: an icon.
pub enum Lead {
    Icon(&'static str),
}

pub type Press = Rc<dyn Fn(Rect, &mut Window, &mut App)>;

/// One item: `sel` is its test selector (its icon's is `<sel>-icon`, its chevron's `<sel>-chevron`).
pub struct Item {
    pub sel: &'static str,
    pub lead: Lead,
    pub word: SharedString,
    /// Picked (text2), unpicked (text3), another computer (text1).
    pub ink: Hsla,
    pub give: Give,
    pub tip: Option<SharedString>,
    /// What a press opens, from the item's rect. `None`: the item is locked and shows no chevron.
    pub press: Option<Press>,
    /// A locked item that could change on New keeps its chevron's room, so locking moves nothing (T3 Code's
    /// BranchToolbar); the chevron itself shows at this opacity (it fades out over POP_OUT as New becomes a thread).
    pub room: Option<f32>,
}

impl Item {
    pub fn new(sel: &'static str, lead: Lead, word: impl Into<SharedString>, ink: Hsla, give: Give) -> Item {
        Item { sel, lead, word: word.into(), ink, give, tip: None, press: None, room: None }
    }
    pub fn tip(mut self, tip: Option<SharedString>) -> Item {
        self.tip = tip;
        self
    }
    pub fn press(mut self, press: Option<Press>) -> Item {
        self.press = press;
        self
    }
    /// Locked, but keeps its chevron's room (its chevron at `fade`).
    pub fn room(mut self, fade: f32) -> Item {
        self.room = Some(fade);
        self
    }
}

/// The row: `left` from the left edge. One line, no wrap, no fill, no cut word: items go to their icons in [`Give`]'s
/// order to fit the row's width (review 13 §3).
pub fn strip(sel: &'static str, left: Vec<Item>, window: &mut Window, cx: &mut App) -> Div {
    let cell = last_width(sel, window, cx);
    let avail = cell.get();
    let widths: Vec<(Give, f32, f32)> = left.iter().map(|it| it.widths(window)).collect();
    let words = fit(avail, 2.0 * INSET, &widths);
    let probe = {
        let cell = cell.clone();
        canvas(
            move |b, window, _| {
                let w = f32::from(b.size.width) / nova_kit::units::zoom();
                if (cell.get() - w).abs() > 0.5 {
                    cell.set(w);
                    window.refresh();
                }
            },
            |_, _, _, _| (),
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    };
    let mut d = div()
        .debug_selector(move || sel.into())
        .relative()
        .flex_none()
        .w_full()
        .h(u(H))
        .px(u(INSET))
        .flex()
        .flex_row()
        .flex_nowrap()
        .items_center()
        .gap(u(ITEM_GAP))
        .overflow_hidden()
        .child(probe);
    for (it, word) in left.into_iter().zip(words) {
        d = d.child(item(it, word, window, cx));
    }
    d
}

/// An item's fill at hover mix `h`: none at rest, the grey pill when hovered.
pub fn fill(t: &nova_kit::Theme, h: f32) -> Hsla {
    mix(gpui::transparent_black(), t.hover, h)
}

#[cfg(test)]
fn rest_fill(t: &nova_kit::Theme) -> Hsla {
    fill(t, 0.0)
}

#[cfg(test)]
fn rest_fill_on_hover(t: &nova_kit::Theme) -> Hsla {
    fill(t, 1.0)
}

impl Item {
    fn chevron_room(&self) -> f32 {
        if self.press.is_some() || self.room.is_some() {
            CHEVRON_GAP + CHEVRON
        } else {
            0.0
        }
    }
    /// Its rank, its width with its whole word, and at its icon alone.
    fn widths(&self, window: &Window) -> (Give, f32, f32) {
        let chev = self.chevron_room();
        // A pixel over the shaped width: the layout rounds, and a word one pixel short of its room would cut.
        let whole = 2.0 * PAD + ICON + ICON_GAP + text_width(&self.word, WORD, window).ceil() + 1.0 + chev;
        (self.give, whole, ICON_ONLY + chev)
    }
}

fn item(it: Item, word: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let sel = it.sel;
    let hover = hover_state(gpui::ElementId::Name(format!("strip-hover-{sel}").into()), window, cx);
    let h = if it.press.is_some() { hover_mix(&hover, window, cx) } else { 0.0 };
    let ink = mix(it.ink, t.text1, h);
    let Lead::Icon(name) = it.lead;
    let lead = div().debug_selector(move || format!("{sel}-icon").into()).flex_none().child(icon(name, ICON, ink));
    // The full name on hover, always; an item at its icon alone needs it most.
    let tip = it.tip.clone().unwrap_or_else(|| it.word.clone());
    let words = word.then(|| {
        label(it.word.clone(), WORD, ink)
            .debug_selector(move || format!("{sel}-word").into())
            .flex_none()
            .whitespace_nowrap()
            .ml(u(ICON_GAP))
    });
    let slot = AnchorSlot::new();
    let mut d = div()
        .id(gpui::ElementId::Name(format!("strip-{sel}").into()))
        .debug_selector(move || sel.into())
        .relative()
        .flex_none()
        .h(u(H))
        .px(u(PAD))
        .flex()
        .flex_row()
        .flex_nowrap()
        .items_center()
        .rounded_full()
        .bg(fill(&t, h))
        .child(lead)
        .children(words)
        .tooltip(Tooltip::text(tip));
    if let Some(press) = it.press {
        let at = slot.clone();
        d = d
            .cursor_pointer()
            .on_hover(fade_listener(hover))
            .active(|d| d.opacity(0.72))
            .on_click(move |_, w, cx| {
                if let Some(r) = at.rect(cx) {
                    press(r, w, cx)
                }
            })
            .child(div().debug_selector(move || format!("{sel}-chevron").into()).flex_none().ml(u(CHEVRON_GAP)).child(icon("chevron-down", CHEVRON, t.text3)))
            .child(slot.probe());
    } else if let Some(fade) = it.room {
        d = d.child(
            div()
                .debug_selector(move || format!("{sel}-room").into())
                .flex_none()
                .ml(u(CHEVRON_GAP))
                .size(u(CHEVRON))
                .opacity(fade.clamp(0., 1.))
                .child(icon("chevron-down", CHEVRON, t.text3)),
        );
    }
    d.into_any_element()
}

/// What a coding strip knows, for New and for a thread alike.
pub struct Facts {
    /// Another computer's name; `None` is this one. `cloud`: it is a cloud computer.
    pub away: Option<SharedString>,
    pub cloud: bool,
    /// The folder's name, its path and its tile; `None`: no folder yet (a chat).
    pub folder: Option<(SharedString, SharedString, Option<nova_kit::project_tile::ProjectTile>)>,
    /// `None`: the folder is not a repository; else the workspace's word.
    pub workspace: Option<&'static str>,
    pub branch: Option<SharedString>,
}

/// The presses a strip's items open; `None` locks that item (no chevron).
#[derive(Default)]
pub struct Presses {
    /// `Some(fade)`: a thread, whose locked folder, workspace and branch keep their chevron's room.
    pub locked: Option<f32>,
    pub computer: Option<Press>,
    pub folder: Option<Press>,
    pub workspace: Option<Press>,
    pub branch: Option<Press>,
}

/// New's picks; a `locked` row (a thread) reads its folder and branch.
pub fn coding(sel: &'static str, f: Facts, p: Presses, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let started = p.locked.is_some();
    let mut left = Vec::new();
    let away = f.away.is_some() || f.cloud;
    // Review 13 §6 (Nov 24): no "Local". On New in a repository the workspace item names the place itself ("This
    // computer" or another computer's name) unless it reads New worktree; the computer item shows on its own only when
    // the place is away and nothing else names it, or when there is no workspace item to name it.
    let names_place = !started && f.folder.is_some() && f.workspace == Some(LOCAL);
    // With no other computer to pick (no press), this one goes without saying (walk-r2 lane L, owner Nov 28).
    let own_computer = !started && !names_place && (away || ((f.workspace.is_none() || f.folder.is_none()) && p.computer.is_some()));
    if own_computer {
        left.push(computer(f.away.clone(), f.cloud, p.computer, cx));
    }
    match f.folder.clone() {
        Some((name, path, _)) => {
            let item = Item::new("strip-folder", Lead::Icon(FOLDER_OPEN_ICON), name, t.text3, Give::FolderToIcon).tip(Some(path)).press(if started { None } else { p.folder });
            left.push(lock(item, p.locked));
        }
        None if !started => left.push(Item::new("strip-folder", Lead::Icon(FOLDER_OPEN_ICON), super::add::NO_FOLDER, t.text3, Give::FolderToIcon).press(p.folder)),
        None => {}
    }
    if !started && f.folder.is_some() {
        if let Some(word) = f.workspace {
            let item = if names_place {
                let word: SharedString = f.away.clone().unwrap_or_else(|| super::run_on::here().into());
                Item::new("strip-workspace", Lead::Icon(if f.cloud { CLOUD_ICON } else { COMPUTER_ICON }), word, if away { t.text1 } else { t.text2 }, Give::WorkspaceToIcon)
            } else {
                Item::new("strip-workspace", Lead::Icon(WORKSPACE_ICON), word, t.text2, Give::WorkspaceToIcon)
            };
            left.push(item.press(p.workspace));
        }
    }
    if let Some(b) = f.branch.clone().filter(|_| f.folder.is_some() && f.workspace.is_some()) {
        // The branch stays under the box once the thread has started (main or not matters), locked.
        let item = Item::new("strip-branch", Lead::Icon(BRANCH_ICON), b, t.text2, Give::BranchToIcon).press(p.branch);
        left.push(lock(item, p.locked));
    }
    strip(sel, left, window, cx)
}

/// What the box's tail names: the model, the runner that runs it (a logo key and its name), and its level, if any.
#[derive(Clone)]
pub struct ModelFacts {
    pub name: SharedString,
    pub runner: Option<(&'static str, SharedString)>,
    pub level: Option<SharedString>,
    /// The shown level's id: the model menu checks that row.
    pub level_id: Option<SharedString>,
}

impl ModelFacts {
    /// `runner` is the agent id the menu's row carried ("antigravity"). TODO(backend-runner): the Backend lane gives
    /// each model its runner; until then a thread with no agent id reads the model's maker as its runner.
    pub fn of(name: &str, runner: Option<&str>, effort: Option<usize>) -> ModelFacts {
        // Strip the " (default)" tail so the model name stays clean and its effort level always fits
        // beside it (BRAND 14: never print "Default"; Max Nov 25).
        let clean = name.strip_suffix(super::dm::DEFAULT_TAIL).unwrap_or(name);
        let key = runner.and_then(nova_kit::logos::key).or_else(|| nova_kit::catalog::model_icon(clean).and_then(nova_kit::logos::key));
        let (clean, own) = split_effort(clean);
        let clean = clean.as_str();
        let runner = key.map(|k| {
            let reg = nova_data::sequence_core::providers::registry();
            let named = reg.providers.iter().find(|p| p.id == k).map(|p| SharedString::from(p.name.clone()));
            (k, named.unwrap_or_else(|| SharedString::from(crate::pages::foundations::model_menu::agent_label(k))))
        });
        let levels = crate::pages::foundations::composer::levels_of(clean);
        if let Some(word) = own {
            let id = levels.iter().find(|l| l.label == word).map(|l| l.id.clone());
            return ModelFacts { name: clean.to_string().into(), runner, level: Some(word), level_id: id };
        }
        let pick = effort.filter(|&e| e < levels.len()).or_else(|| levels.iter().position(|l| l.recommended)).unwrap_or(0);
        ModelFacts { name: clean.to_string().into(), runner, level: levels.get(pick).map(|l| l.label.clone()), level_id: levels.get(pick).map(|l| l.id.clone()) }
    }
}

/// A model's words split from the effort word its name may carry (walk 1739 K4: Antigravity lists "Haiku 5.5 High",
/// an unknown id reads "gemini-4-hydrogen-low"): the person-facing name, and that effort to be shown once. A raw id the
/// registry does not know reads as words.
pub fn split_effort(name: &str) -> (String, Option<SharedString>) {
    let name = name.trim();
    let raw = !name.contains(' ') && name.contains('-') && name == name.to_lowercase();
    let words = match raw.then(|| crate::pages::foundations::model_menu::model_label(name)).flatten() {
        Some(label) => label.to_string(),
        None if raw => humanize(name),
        None => name.to_string(),
    };
    let Some((rest, last)) = words.rsplit_once(' ') else { return (words, None) };
    let word = match last.trim_matches(|c| c == '(' || c == ')').to_lowercase().as_str() {
        "minimal" => "Minimal",
        "low" => "Low",
        "medium" => "Medium",
        "high" => "High",
        "xhigh" | "extra" => "Extra",
        "max" => "Max",
        _ => return (words, None),
    };
    // A model whose own name ends in the word ("Codex Max") keeps it unless the name before it offers that level.
    let offered = crate::pages::foundations::composer::levels_of(rest).iter().any(|l| l.label.as_ref() == word);
    if raw || offered {
        (rest.trim_end().to_string(), Some(word.into()))
    } else {
        (words, None)
    }
}

/// "gemini-4-hydrogen-low" reads "Gemini 4 Hydrogen Low"; neighbouring numbers join with a dot ("5-5" is "5.5").
fn humanize(id: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for part in id.split(['-', '_']).filter(|p| !p.is_empty()) {
        let num = part.chars().all(|c| c.is_ascii_digit());
        match out.last_mut() {
            Some(prev) if num && prev.chars().all(|c| c.is_ascii_digit() || c == '.') => {
                prev.push('.');
                prev.push_str(part);
            }
            _ => {
                let mut c = part.chars();
                out.push(c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default());
            }
        }
    }
    out.join(" ")
}

/// The model item's tooltip: "Opus 5.5, runs on Antigravity".
pub fn tip(f: &ModelFacts) -> SharedString {
    match &f.runner {
        Some((_, r)) => format!("{}, runs on {r}", f.name).into(),
        None => f.name.clone(),
    }
}

/// The runner's logo at `size`, filled with the theme's logo gradient like every vendor mark (Max, Nov 25: the Claude
/// mark was orange in the Pilot's Model row); shared by the strip and Details.
pub(crate) fn runner_logo_at(key: &'static str, size: f32, t: &nova_kit::Theme) -> Option<AnyElement> {
    nova_kit::logos::logo(key, size, t).map(|l| l.into_any_element())
}

fn lock(it: Item, locked: Option<f32>) -> Item {
    match locked {
        Some(fade) if it.press.is_none() => it.room(fade),
        _ => it,
    }
}

/// The computer item: "This computer" on New; another computer by its name (review 13 §6: a started thread shows it
/// only when it is not this one).
pub fn computer(away: Option<SharedString>, cloud: bool, press: Option<Press>, cx: &App) -> Item {
    let t = cx.theme();
    let lead = Lead::Icon(if cloud { CLOUD_ICON } else { COMPUTER_ICON });
    match away {
        Some(name) => Item::new("strip-computer", lead, name, t.text1, Give::ComputerToIcon).press(press),
        None => Item::new("strip-computer", lead, super::run_on::here(), t.text2, Give::ComputerToIcon).press(press),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::{add, data, data::ChatSource, view::ThreadView};
    use gpui::{px, size, AppContext as _, Bounds, Context, Pixels, Render, TestAppContext, VisualTestContext};

    fn init(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
    }

    fn draw(cx: &mut VisualTestContext) {
        for _ in 0..2 {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
    }

    fn b(cx: &mut VisualTestContext, sel: &str) -> Bounds<Pixels> {
        let sel = sel.to_string();
        cx.debug_bounds(Box::leak(sel.clone().into_boxed_str())).unwrap_or_else(|| panic!("{sel} is not drawn"))
    }

    /// The four coding states the strip can be in.
    #[derive(Clone, Copy, Debug)]
    enum State {
        NoFolder,
        Plain,
        Local,
        Worktree,
    }
    const STATES: [State; 4] = [State::NoFolder, State::Plain, State::Local, State::Worktree];

    fn facts(s: State, branch: &str) -> Facts {
        let folder = Some(("a-rather-long-project-folder".into(), "/work/a-rather-long-project-folder".into(), None));
        match s {
            State::NoFolder => Facts { away: None, cloud: false, folder: None, workspace: None, branch: None },
            State::Plain => Facts { away: None, cloud: false, folder, workspace: None, branch: None },
            State::Local => Facts { away: None, cloud: false, folder, workspace: Some(LOCAL), branch: Some(branch.to_string().into()) },
            State::Worktree => Facts { away: None, cloud: false, folder, workspace: Some(NEW_WORKTREE), branch: Some(branch.to_string().into()) },
        }
    }

    fn press() -> Option<Press> {
        Some(Rc::new(|_, _, _| {}))
    }

    /// The strip alone, `w` wide, with every item pressable (New's).
    struct Lone {
        w: f32,
        state: State,
    }
    impl Render for Lone {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let p = Presses { locked: None, computer: press(), folder: press(), workspace: press(), branch: press() };
            div().w(px(self.w)).child(coding("lone-strip", facts(self.state, "feat/a-long-branch-name-for-the-signup-form"), p, window, cx))
        }
    }

    fn lone(cx: &mut TestAppContext, w: f32, state: State) -> (gpui::Entity<Lone>, &mut VisualTestContext) {
        let (v, vcx) = cx.add_window_view(|_, _| Lone { w, state });
        vcx.simulate_resize(size(px(1600.), px(400.)));
        draw(vcx);
        (v, vcx)
    }

    fn new_view(cx: &mut TestAppContext, repo: bool) -> (gpui::Entity<ThreadView>, &mut VisualTestContext) {
        let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("new"), cx));
        view.update(vcx, |v, cx| {
            v.new_kind = add::NewKind::Code;
            v.new_folder = Some(("site".into(), "/work/site".into()));
            v.new_repo = repo;
            v.new_worktree = repo;
            v.new_branches = if repo { vec!["main".into(), "feat/signup-form".into()] } else { vec![] };
            cx.notify();
        });
        vcx.simulate_resize(size(px(1400.), px(900.)));
        draw(vcx);
        (view, vcx)
    }

    fn coding_view(cx: &mut TestAppContext) -> (gpui::Entity<ThreadView>, &mut VisualTestContext) {
        let key = crate::pages::surfaces::SAMPLE_THREAD;
        let (view, vcx) = cx.add_window_view(|_, cx| {
            let mut v = ThreadView::new(data::Fixtures.thread(key), cx);
            v.coding = true;
            v.origin = Some(crate::pages::surfaces::origin::Origin::sample());
            v
        });
        vcx.simulate_resize(size(px(1400.), px(900.)));
        draw(vcx);
        (view, vcx)
    }

    /// Walk-r2 lane L (owner, Nov 28: "it's just your computer, but for us: what project you want"): with no other
    /// computer to pick, New's line is the project pick alone, in its words; with one, the computer pick is back.
    struct Picks {
        computer: bool,
    }
    impl Render for Picks {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let p = Presses { locked: None, computer: if self.computer { press() } else { None }, folder: press(), workspace: press(), branch: press() };
            div().w(px(668.)).child(coding("picks-strip", facts(State::NoFolder, "main"), p, window, cx))
        }
    }

    #[gpui::test]
    fn new_offers_the_project_and_the_computer_only_when_there_is_another(cx: &mut TestAppContext) {
        init(cx);
        let (_v, vcx) = cx.add_window_view(|_, _| Picks { computer: false });
        draw(vcx);
        assert!(vcx.debug_bounds("strip-computer").is_none(), "one computer: no computer pick");
        assert!(vcx.debug_bounds("strip-folder-word").is_some(), "the project pick, in words");
        assert_eq!(super::super::add::NO_FOLDER, "Choose a project");
        let (_v, vcx) = cx.add_window_view(|_, _| Picks { computer: true });
        draw(vcx);
        assert!(vcx.debug_bounds("strip-computer").is_some(), "control: another computer to run on, its pick");
    }

    /// Rewritten (Max, Nov 27 2026: nothing under the box): New's picks stand in one row over its box; a started
    /// thread draws none, under or over its box. Was one_strip_draws_new_and_the_coding_thread. Contract change (owner's
    /// third walk, Nov 28: the picks "should be sitting under the chat box for sure"): New's picks sit under its box.
    #[gpui::test]
    fn new_picks_sit_under_the_box_and_a_thread_draws_none(cx: &mut TestAppContext) {
        init(cx);
        let (_v, vcx) = new_view(cx, true);
        let new = ["strip-folder", "strip-workspace", "strip-branch"].map(|s| b(vcx, s));
        assert!(vcx.debug_bounds("new-strip").is_some() && vcx.debug_bounds("new-worktree").is_none(), "New draws its picks, no segment");
        let boxed = b(vcx, "composer-new-box");
        for n in &new {
            assert_eq!(f32::from(n.size.height), H, "an item is {H} high on New");
            assert!(n.top() >= boxed.bottom(), "under the box: {n:?} {boxed:?}");
        }
        let (_v, vcx) = coding_view(cx);
        for sel in ["thread-strip", "strip-branch", "strip-folder", "strip-model", "origin-line"] {
            assert!(vcx.debug_bounds(sel).is_none(), "a started thread draws no {sel}");
        }
    }

    /// Walk r5 (owner, Nov 29, 05: "You can see the coding in chat channel one size and then the bottom under the Chat
    /// box. We have the project, workspace, branch, a different size ... keep stuff universal sizes"): New's place picks
    /// are the Coding thread and Chat channel pills' size: one height, one word size, one icon size.
    #[gpui::test]
    fn new_picks_are_the_kind_pills_size(cx: &mut TestAppContext) {
        init(cx);
        let (_v, vcx) = new_view(cx, true);
        let (pill, pick) = (b(vcx, "start-kind-seg0"), b(vcx, "strip-folder"));
        assert_eq!(pick.size.height, pill.size.height, "one height: {pick:?} {pill:?}");
        assert_eq!(WORD, nova_kit::controls::segmented::PICK_WORD, "one word size");
        assert_eq!(WORD.size, 13.0, "the pills' 13");
        assert_eq!(ICON, nova_kit::controls::segmented::PICK_ICON, "one icon size");
        for s in ["strip-folder-icon", "strip-workspace-icon", "strip-branch-icon"] {
            assert_eq!(f32::from(b(vcx, s).size.width), nova_kit::controls::segmented::PICK_ICON, "{s}");
        }
    }

    /// Review 13 §6: on this computer, folder, workspace, branch from the left. Away, the computer leads them. Rewritten
    /// Nov 27 2026: the model is the box's tail, not the row's right end.
    #[gpui::test]
    fn new_reads_folder_workspace_branch_and_its_model_is_in_the_box(cx: &mut TestAppContext) {
        init(cx);
        let (view, vcx) = new_view(cx, true);
        let strip = b(vcx, "new-strip");
        assert!(vcx.debug_bounds("strip-computer").is_none(), "this computer: no computer item");
        let parts = ["strip-folder", "strip-workspace", "strip-branch"].map(|s| b(vcx, s));
        for w in parts.windows(2) {
            assert!(w[0].right() <= w[1].left(), "in order: {:?} then {:?}", w[0], w[1]);
            assert!((f32::from(w[1].left() - w[0].right()) - ITEM_GAP).abs() < 0.5, "they sit {ITEM_GAP} apart");
        }
        assert!((f32::from(parts[0].left()) - f32::from(strip.left()) - INSET).abs() < 0.5, "the folder leads, {INSET} in");
        assert!(vcx.debug_bounds("strip-model").is_none(), "no model in the row");
        let (model, boxed) = (b(vcx, "composer-new-model"), b(vcx, "composer-new-box"));
        assert!(boxed.contains(&model.origin) && model.right() <= boxed.right(), "the model is in the box: {model:?} {boxed:?}");
        view.update(vcx, |v, cx| v.set_new_computer(Some(("ab".repeat(32), "Studio".into())), cx));
        draw(vcx);
        let (c, f) = (b(vcx, "strip-computer"), b(vcx, "strip-folder"));
        assert!((f32::from(c.left()) - f32::from(strip.left()) - INSET).abs() < 0.5 && c.right() <= f.left(), "away on a worktree: the computer leads");
    }

    /// Review 13 §6 (orchestrator, Nov 24): no "Local" on New. Working in the folder, the workspace item names the
    /// place itself (this computer, or the other one by its name), and no separate computer item repeats it.
    #[gpui::test]
    fn new_names_the_place_in_its_workspace_item_never_local(cx: &mut TestAppContext) {
        init(cx);
        assert!(!add::WORK_IN.contains(&"Local") && !add::WORK_IN.contains(&LOCAL), "no Local row");
        let (view, vcx) = new_view(cx, true);
        view.update(vcx, |v, cx| v.set_new_worktree(false, cx));
        draw(vcx);
        let word = b(vcx, "strip-workspace-word");
        let here = vcx.update(|w, _| nova_kit::typeface::text_width(super::super::run_on::here(), WORD, w));
        assert!((f32::from(word.size.width) - here).abs() < 1.0, "the workspace reads This computer: {word:?} vs {here}");
        assert!(vcx.debug_bounds("strip-computer").is_none(), "named once");
        view.update(vcx, |v, cx| v.set_new_computer(Some(("ab".repeat(32), "Studio".into())), cx));
        draw(vcx);
        let word = b(vcx, "strip-workspace-word");
        let studio = vcx.update(|w, _| nova_kit::typeface::text_width("Studio", WORD, w));
        assert!((f32::from(word.size.width) - studio).abs() < 1.0, "away: it reads the computer's name");
        assert!(vcx.debug_bounds("strip-computer").is_none(), "still named once");
        // The item's menu holds the computers and New worktree.
        let at = b(vcx, "strip-workspace");
        vcx.update(|w, cx| add::open_workspaces(nova_kit::overlays::Rect::new(f32::from(at.left()), f32::from(at.top()), 10., 10.), &view, w, cx));
        draw(vcx);
        assert!(vcx.update(|_, cx| nova_kit::overlays::is_open("new-workspace-menu", cx)), "its menu opens");
    }

    /// Rewritten Nov 27 2026 (the model item left the row for the box's tail, which draws no logo): the tail's words drop
    /// a " (default)" tail and keep the effort; the runner still names who runs it, for the menu. Replaces the model
    /// item's width, spacing, squeeze and logo tests, whose item is gone.
    #[test]
    fn the_tail_names_the_model_clean_with_its_effort() {
        let def = ModelFacts::of("Opus 5.5 (default)", Some("claude"), None);
        assert_eq!(def.name.as_ref(), "Opus 5.5", "the default tail is stripped");
        assert!(def.level.is_some(), "the effort level is kept");
        let f = ModelFacts::of("Opus 5.5", Some("antigravity"), None);
        assert_eq!(f.runner.as_ref().map(|r| r.0), Some("antigravity"), "Antigravity runs it");
        assert_eq!(tip(&f).as_ref(), "Opus 5.5, runs on Antigravity");
        assert_eq!(ModelFacts::of("Opus 5.5", None, None).runner.map(|r| r.0), Some("claude"), "control: with no runner, the maker");
    }

    /// Walk 1739 K4 (04, 14): the box said "Haiku 5.5 High Medium" (the name's own effort word, then the effort again)
    /// and "gemini-4-hydrogen-low High" (a raw id). The person-facing name, then the effort once.
    #[test]
    fn the_box_names_the_model_once_and_its_effort_once() {
        let f = ModelFacts::of("Haiku 5.5 High", Some("antigravity"), None);
        assert_eq!((f.name.as_ref(), f.level.as_ref().map(|l| l.as_ref())), ("Haiku 5.5", Some("High")), "one effort word, the one it runs at");
        let raw = ModelFacts::of("gemini-4-hydrogen-low", Some("antigravity"), None);
        assert_eq!((raw.name.as_ref(), raw.level.as_ref().map(|l| l.as_ref())), ("Gemini 4 Hydrogen", Some("Low")), "a raw id reads as words");
        let plain = ModelFacts::of("Opus 5.5", Some("claude"), Some(0));
        assert_eq!((plain.name.as_ref(), plain.level.as_ref().map(|l| l.as_ref())), ("Opus 5.5", Some("Low")), "control: a plain name keeps the chosen effort");
    }

    #[gpui::test]
    fn no_strip_item_has_a_fill_at_rest(cx: &mut TestAppContext) {
        init(cx);
        let t = cx.update(|cx| cx.theme().clone());
        assert_eq!(rest_fill(&t).a, 0.0, "no fill at rest");
        assert!(rest_fill_on_hover(&t).a > 0.0, "a grey pill on hover");
        let (_v, vcx) = new_view(cx, true);
        assert!(vcx.debug_bounds("new-worktree-seg0").is_none(), "the filled segment is gone");
    }

    #[gpui::test]
    fn the_strip_uses_four_distinct_icons_at_one_size(cx: &mut TestAppContext) {
        init(cx);
        let names: std::collections::BTreeSet<_> = [COMPUTER_ICON, WORKSPACE_ICON, BRANCH_ICON].into_iter().collect();
        assert_eq!(names.len(), 3, "each place glyph once");
        // Max, Nov 26: the folder leads with a quiet open folder, never a project tile.
        assert_eq!(FOLDER_OPEN_ICON, "folder-open");
        assert!(nova_kit::icons::path(FOLDER_OPEN_ICON).is_some(), "the open folder is drawn");
        let git: Vec<_> = [COMPUTER_ICON, CLOUD_ICON, WORKSPACE_ICON, BRANCH_ICON].into_iter().filter(|n| n.starts_with("git") || n.contains("github")).collect();
        assert_eq!(git, [BRANCH_ICON], "one git glyph, for the branch");
        for n in &names {
            assert!(nova_kit::icons::path(n).is_some(), "{n} is drawn");
        }
        let (_v, vcx) = new_view(cx, true);
        let (folder, glyph, word) = (b(vcx, "strip-folder"), b(vcx, "strip-folder-icon"), b(vcx, "strip-folder-word"));
        assert!(vcx.debug_bounds("strip-folder-tile").is_none(), "no project tile");
        assert!(glyph.left() >= folder.left() && glyph.right() <= word.left() && word.right() <= folder.right(), "the open folder leads its word inside the item: {glyph:?} {word:?} in {folder:?}");
        for s in ["strip-folder-icon", "strip-workspace-icon", "strip-branch-icon"] {
            let i = b(vcx, s);
            assert_eq!((f32::from(i.size.width), f32::from(i.size.height)), (ICON, ICON), "{s} at {ICON}");
        }
    }

    #[gpui::test]
    fn the_place_is_drawn_at_every_width_where_the_strip_names_it(cx: &mut TestAppContext) {
        init(cx);
        for state in STATES {
            // This computer is named by the computer item with no workspace, by the workspace item in the folder, and
            // not at all on a New worktree here (review 13 §6).
            let sel = match state {
                State::NoFolder | State::Plain => "strip-computer",
                State::Local => "strip-workspace",
                State::Worktree => continue,
            };
            for w in [1200.0, 720.0, 480.0, 320.0, 240.0] {
                let (_v, vcx) = lone(cx, w, state);
                let c = b(vcx, sel);
                assert!(f32::from(c.size.width) >= ICON_ONLY - 0.5, "{state:?} at {w}: the place keeps at least its icon ({c:?})");
                let i = b(vcx, &format!("{sel}-icon"));
                assert!(c.left() <= i.left() && i.right() <= c.right(), "{state:?} at {w}: its icon shows");
                vcx.update(|w, _| w.remove_window());
            }
        }
    }

    /// Review 13 §3 (rewrites the clip order): at every width each item shows its whole word or its icon alone, on one
    /// line inside the strip, and they go to their icons in a fixed order: the project, the computer, the workspace,
    /// the branch.
    #[gpui::test]
    fn the_strip_gives_way_whole_words_or_icons_in_order(cx: &mut TestAppContext) {
        init(cx);
        // In [`Give`]'s order.
        let order = ["strip-folder", "strip-workspace", "strip-branch"];
        let mut w = 1400.0;
        let mut seen_icon = [false; 3];
        while w >= 240.0 {
            let (_v, vcx) = lone(cx, w, State::Worktree);
            let strip = b(vcx, "lone-strip");
            let mut words = [false; 3];
            for (k, sel) in order.iter().enumerate() {
                let item = b(vcx, sel);
                assert!(item.top() == strip.top() && item.right() <= strip.right() + px(0.5), "{w}: {sel} on the line, inside the strip");
                if let Some(word) = vcx.debug_bounds(Box::leak(format!("{sel}-word").into_boxed_str())) {
                    assert!(word.right() <= item.right() + px(0.5), "{w}: {sel}'s word is whole inside it: {word:?} in {item:?}");
                    words[k] = true;
                } else {
                    assert!((f32::from(item.size.width) - ICON_ONLY - CHEVRON_GAP - CHEVRON).abs() < 0.5, "{w}: {sel} at its icon: {item:?}");
                    seen_icon[k] = true;
                }
            }
            for k in 1..3 {
                assert!(!(words[k - 1] && !words[k]), "{w}: {} went to its icon before {}: {words:?}", order[k], order[k - 1]);
            }
            vcx.update(|w, _| w.remove_window());
            w -= 40.0;
        }
        assert!(seen_icon.iter().all(|s| *s), "control: every item reached its icon somewhere: {seen_icon:?}");
    }

    /// Rewritten (Max, Nov 27 2026: "the model picker inside the chat box"): New, a coding thread and a Pilot chat hold
    /// their model in the box; a channel, a people DM and a group chat hold none. Was no_box_holds_a_model.
    #[gpui::test]
    fn the_model_is_in_the_box_where_a_thread_has_one(cx: &mut TestAppContext) {
        init(cx);
        // Contract change ("It doesn't make sense to change or configure the agent's model and
        // effort in the chat box if you already have it set up for them by default"): a Pilot chat holds none either.
        for (key, has) in [("site-launch", false), ("dm:Priya Shah", false), ("dm:group-team", false), ("dm:Lead", false)] {
            let (_v, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread(key), cx));
            draw(vcx);
            let model = vcx.debug_bounds(Box::leak(format!("composer-{key}-model").into_boxed_str()));
            assert_eq!(model.is_some(), has, "{key}: a model in its box {has}");
            if let Some(m) = model {
                let boxed = b(vcx, &format!("composer-{key}-box"));
                assert!(boxed.contains(&m.center()), "{key}: inside the box");
            }
            vcx.update(|w, _| w.remove_window());
        }
        let (_v, vcx) = new_view(cx, true);
        assert!(vcx.debug_bounds("composer-new-model").is_some() && vcx.debug_bounds("strip-model").is_none(), "New: in the box");
        let (_view, vcx) = coding_view(cx);
        let key = crate::pages::surfaces::SAMPLE_THREAD;
        let (m, boxed) = (b(vcx, &format!("composer-{key}-model")), b(vcx, &format!("composer-{key}-box")));
        assert!(boxed.contains(&m.center()), "a coding thread: in its box");
        // Contract change (walk r5, owner Nov 29: "It just says the model name and then it just says the effort level
        // ... neither of those do you see the logo"; walk r4 had led it with its provider's logo): the model is its
        // words alone, the name leading the control, no logo.
        assert!(vcx.debug_bounds(Box::leak(format!("composer-{key}-model-logo").into_boxed_str())).is_none(), "a coding thread: no logo in the box");
        let name = b(vcx, &format!("composer-{key}-model-name"));
        assert!(m.contains(&name.center()) && name.left() - m.left() <= gpui::px(nova_kit::controls::composer::TAIL_PAD + 0.5), "a coding thread: the model's name leads the control");
    }

    #[gpui::test]
    /// Max, Nov 26: Details names where a pinned Pilot runs. Rewritten Nov 27 2026: nothing under the box at all, and
    /// the Pilot's model is in its box as well as Details.
    fn a_pilot_dm_keeps_its_computer_in_details_even_away(cx: &mut TestAppContext) {
        init(cx);
        let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
        vcx.simulate_resize(size(px(1400.), px(900.)));
        draw(vcx);
        assert!(vcx.debug_bounds("thread-strip").is_none() && vcx.debug_bounds("strip-computer").is_none(), "nothing under the box");
        // Contract change (the owner): the Pilot's model is in Details only, not in its box.
        assert!(vcx.debug_bounds("composer-dm:Lead-model").is_none(), "the Pilot's model is not in the box");
        view.update(vcx, |v, cx| v.toggle_details(cx));
        draw(vcx);
        assert!(vcx.debug_bounds("dm-model-label").is_some(), "the model is in Details");
        assert!(vcx.debug_bounds("details-computer-name").is_some(), "and Details names the computer");
        view.update(vcx, |v, cx| v.set_run_on(Some(("studio".into(), "Studio".into())), cx));
        draw(vcx);
        assert_eq!(view.read_with(vcx, |v, cx| v.place_name(cx)), Some("Studio".into()), "the live pin still reads in Details");
        assert!(vcx.debug_bounds("strip-computer").is_none(), "away: still nothing under the box");
        assert!(vcx.debug_bounds("strip-folder").is_none() && vcx.debug_bounds("strip-branch").is_none(), "no folder or branch in this DM");
    }

    #[gpui::test]
    fn a_channel_and_a_people_dm_have_nothing_under_the_box(cx: &mut TestAppContext) {
        init(cx);
        for key in ["site-launch", "dm:Priya Shah", "dm:group-team"] {
            let (_v, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread(key), cx));
            draw(vcx);
            // Rewritten Nov 27 2026: no quiet row either (it held the folder and live work, now in Details and the box).
            assert!(vcx.debug_bounds("thread-strip").is_none(), "{key}: no row under the box");
            assert!(vcx.debug_bounds("new-strip").is_none() && vcx.debug_bounds("strip-computer").is_none() && vcx.debug_bounds("origin-line").is_none(), "{key}: no second line or computer chip");
            vcx.update(|w, _| w.remove_window());
        }
        let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("new"), cx));
        view.update(vcx, |v, cx| v.set_new_kind(add::NewKind::Channel, cx));
        draw(vcx);
        assert!(vcx.debug_bounds("strip-computer").is_none(), "a new channel: no computer chip");
    }

    /// Review 13 §4, §6 (rewrites sending_from_new_moves_no_strip_item). Rewritten Nov 27 2026: once the thread has
    /// started nothing stands under or over its box, its model keeps its place in the box, and its folder and branch
    /// are in Details. Was a_started_thread_keeps_the_branch_and_the_model_only.
    #[gpui::test]
    fn a_started_thread_keeps_its_model_in_the_box_and_its_place_in_details(cx: &mut TestAppContext) {
        init(cx);
        let (view, vcx) = coding_view(cx);
        view.update(vcx, |v, cx| {
            v.origin = Some(crate::pages::surfaces::origin::Origin { folder: Some(("site".into(), "/work/site".into())), worktree: Some(false), branch: Some("feat/signup-form".into()), ..Default::default() });
            cx.notify();
        });
        draw(vcx);
        let key = crate::pages::surfaces::SAMPLE_THREAD;
        for sel in ["thread-strip", "strip-computer", "strip-workspace", "strip-folder", "strip-branch"] {
            assert!(vcx.debug_bounds(sel).is_none(), "{sel} is not drawn by a started thread");
        }
        let (m, send) = (b(vcx, &format!("composer-{key}-model")), b(vcx, &format!("composer-{key}-send-slot")));
        assert!(m.right() <= send.left(), "the model stands before send");
        view.update(vcx, |v, cx| v.toggle_details(cx));
        draw(vcx);
        assert!(vcx.debug_bounds("details-workspace-folder").is_some() && vcx.debug_bounds("details-workspace-branch").is_some(), "Details names the folder and the branch");
    }

    /// The context reads a run's `usage` event; an unknown window or an empty context says nothing, so nothing is drawn
    /// for it (fail closed).
    #[test]
    fn the_context_reads_a_usage_event_and_refuses_an_unknown_window() {
        let ev = |used: u64, window: u64| serde_json::json!({ "type": "usage", "context_tokens": used, "context_window": window });
        let c = ContextUse::of(&ev(124_000, 200_000)).expect("a known window");
        assert_eq!((c.used, c.window, c.percent()), (124_000, 200_000, 62));
        // Contract change: the meter stands below the warning too, and there its tooltip is the count.
        assert_eq!((c.figure().as_str(), c.tip(true).as_str(), c.words().as_str()), ("62%", "124k of 200k tokens", "62% full, 124,000 of 200,000 tokens"));
        assert_eq!(ContextUse::of(&ev(124_000, 0)), None, "no window, nothing");
        assert_eq!(ContextUse::of(&ev(0, 200_000)), None, "nothing read yet");
        assert_eq!(ContextUse::of(&serde_json::json!({ "type": "text", "context_tokens": 5, "context_window": 9 })), None, "only a usage event");
        assert_eq!(ContextUse { used: 250_000, window: 200_000 }.percent(), 100, "never past full");
    }

    /// Third text until three quarters full, the warning colour from nine tenths, a blend between; in both themes (the
    /// warning mark's ink since Nov 27 2026; the ring's before).
    #[test]
    fn the_context_tone_stays_neutral_until_three_quarters_then_warms() {
        for t in [nova_kit::Theme::light(), nova_kit::Theme::dark()] {
            for share in [0.05, 0.62, CONTEXT_WARN] {
                assert_eq!(context_tone(share, &t), t.text3, "{:?}: neutral at {share}", t.mode);
            }
            for share in [CONTEXT_HIGH, 0.97, 1.0] {
                assert_eq!(context_tone(share, &t), t.warn, "{:?}: the warning colour at {share}", t.mode);
            }
            let between = context_tone(0.82, &t);
            assert!(between != t.text3 && between != t.warn, "{:?}: a blend between the marks", t.mode);
        }
    }

    /// Rewritten (Max, Nov 27 2026: "no context ring around the plus"): at rest a coding thread's box says nothing of its
    /// context; past the warning mark one small mark stands right of the model, its figure in the tooltip, and a press
    /// opens Details at Context. Was the_ring_hangs_under_the_box_only_when_the_agent_said.
    #[gpui::test]
    fn the_warning_mark_shows_only_past_the_mark_and_opens_details_at_context(cx: &mut TestAppContext) {
        init(cx);
        let key = crate::pages::surfaces::SAMPLE_THREAD;
        let (view, vcx) = coding_view(cx);
        assert_eq!(view.read_with(vcx, |v, _| v.context), Some(ContextUse { used: 124_000, window: 200_000 }), "the sample thread says how full it is");
        let warn = format!("composer-{key}-context-warn");
        assert!(vcx.debug_bounds(Box::leak(warn.clone().into_boxed_str())).is_none(), "62%: nothing on the box");
        assert!(vcx.debug_bounds(Box::leak(format!("composer-{key}-context-ring").into_boxed_str())).is_none(), "no ring on the plus");
        view.update(vcx, |v, cx| {
            v.context = Some(ContextUse { used: 172_000, window: 200_000 });
            cx.notify();
        });
        draw(vcx);
        let (mark, model, boxed) = (b(vcx, &warn), b(vcx, &format!("composer-{key}-model")), b(vcx, &format!("composer-{key}-box")));
        assert!(boxed.contains(&mark.center()) && mark.left() >= model.right(), "inside the box, right of the model: {mark:?} {model:?}");
        assert!(!view.read_with(vcx, |v, _| v.details_open), "control: Details is shut");
        vcx.simulate_click(mark.center(), gpui::Modifiers::none());
        draw(vcx);
        assert!(view.read_with(vcx, |v, _| v.details_open), "a press opens Details");
        assert!(vcx.debug_bounds("details-context").is_some(), "at its Context block");
        view.update(vcx, |v, cx| {
            v.context = None;
            cx.notify();
        });
        draw(vcx);
        assert!(vcx.debug_bounds(Box::leak(warn.into_boxed_str())).is_none() && vcx.debug_bounds(Box::leak(format!("composer-{key}-model").into_boxed_str())).is_some(), "no mark without a number; the model stays");
    }
}
