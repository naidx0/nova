//! Coding surfaces (201-216): the pane that opens beside a thread with its tabs (Changes, Preview,
//! Files, Terminal, Browser or Desktop) and the file and tool surfaces inside it; the browser beside
//! a DM (212); the canvas document (213).
//!
//! Routes: `Route::Thread(channel, thread)` opens a child thread: the sample's with its pane on Changes, a stored
//! one whole with the pane shut;
//! `Route::Surface(host, key)` opens `key` (see [`Open::parse`]) on a host page. The pane keeps its
//! state (tab, open file, view modes) in keyed element state, so it lives while the page is shown
//! and is dropped with everything it holds (webviews, terminals) when the page goes away.

pub mod browser_tabs;
mod canvas;
mod chat;
mod code;
mod data;
pub mod diff_view;
pub mod doc;
mod files;
pub mod made_page_shot;
pub(crate) mod frame;
pub use frame::tabs_renders;
pub use frame::BUTTON_GAP;
mod history;
mod media;
mod model;
pub use model::{last_turn as model_last_turn, VIEW_H as MODEL_VIEW_H, VIEW_W as MODEL_VIEW_W};
pub mod nova_css;
pub mod open_in;
pub mod origin;
pub mod panels;
mod parse;
mod pr;
mod preview;
pub(crate) mod real;
mod remote;
pub(crate) use remote::drive_control;
pub mod revert;
mod source;
pub mod stream;
mod terminal;
#[cfg(feature = "terminal")]
mod terminal_live;
mod tokens;
#[cfg(feature = "webview")]
pub(crate) mod web;
mod widgets;

use std::collections::HashSet;

use gpui::{App, ElementId, Entity, SharedString, Window};
use nova_kit::ActiveTheme;
use nova_shell::Route;

use data::Calculator;
pub use data::{DiskWorkspace, Workspace};
pub use frame::{chat_w, close_shown, over_chat, pane_rest, pull, widen_pane, CHAT_W, PANE_REST, PANE_SHARE_KEY, SNAPS, SNAP_PULL};
use tokens::SurfaceTokens;

use super::Page;

/// The pane tabs, in their drawn order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    /// R4: the pull request (sample) or the worktree's branch, first when the thread's work can land.
    Pr,
    Changes,
    Preview,
    Files,
    Terminal,
    /// The fifth tab: Browser, or Desktop when a pilot is using a remote screen (216).
    Remote,
}

/// What the Preview tab shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewOf {
    Desktop,
    Mobile,
    /// A generated tool (214).
    Tool,
}

/// What a route opens: a tab and, for files, the path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Open {
    /// R4: the PR tab.
    Pr,
    Changes,
    Preview(PreviewOf),
    File(SharedString),
    Terminal,
    Browser,
    /// A web page inside the Browser tab, by URL (a provider artifact link).
    Web(SharedString),
    Desktop,
    Canvas,
    /// The Files tab's list of what the thread made (T52).
    Outputs,
    /// A file in the project fixture with the tree beside it (the Files stage scene).
    Tree(SharedString),
    /// A changed file's diff in the Changes tab (T3 Code's work log, MIT, T3 Tools Inc.: "Edited <path>" opens its diff).
    Diff(SharedString),
}

impl Open {
    /// Surface keys: `changes`, `preview`, `preview/mobile`, `tool`, `file/<path>`, `terminal`,
    /// `browser`, `desktop`, `canvas`.
    pub fn parse(key: &str) -> Option<Open> {
        Some(match key {
            "changes" => Open::Changes,
            "pr" => Open::Pr,
            "preview" => Open::Preview(PreviewOf::Desktop),
            "preview/mobile" => Open::Preview(PreviewOf::Mobile),
            "tool" => Open::Preview(PreviewOf::Tool),
            "terminal" => Open::Terminal,
            "browser" => Open::Browser,
            "desktop" => Open::Desktop,
            "canvas" => Open::Canvas,
            "outputs" => Open::Outputs,
            k if k.starts_with("tree/") => Open::Tree(k["tree/".len()..].to_string().into()),
            k if k.starts_with("diff/") => Open::Diff(k["diff/".len()..].to_string().into()),
            k if k.starts_with("web/") => {
                let url = &k["web/".len()..];
                if url.starts_with("http://") || url.starts_with("https://") {
                    Open::Web(url.to_string().into())
                } else {
                    return None;
                }
            }
            k => Open::File(k.strip_prefix("file/")?.to_string().into()),
        })
    }

    pub fn key(&self) -> String {
        match self {
            Open::Changes => "changes".into(),
            Open::Pr => "pr".into(),
            Open::Preview(PreviewOf::Desktop) => "preview".into(),
            Open::Preview(PreviewOf::Mobile) => "preview/mobile".into(),
            Open::Preview(PreviewOf::Tool) => "tool".into(),
            Open::File(p) => format!("file/{p}"),
            Open::Terminal => "terminal".into(),
            Open::Browser => "browser".into(),
            Open::Web(url) => format!("web/{url}"),
            Open::Desktop => "desktop".into(),
            Open::Canvas => "canvas".into(),
            Open::Outputs => "outputs".into(),
            Open::Tree(p) => format!("tree/{p}"),
            Open::Diff(p) => format!("diff/{p}"),
        }
    }
}

/// The route of `open` on the fixture thread (# site-launch > signup-form).
/// The sample coding thread's key (201 and its states).
pub const SAMPLE_THREAD: &str = "signup-form";

pub fn thread_route(open: &Open) -> Route {
    let thread = Route::Thread("site-launch".into(), SAMPLE_THREAD.into());
    if *open == Open::Changes {
        thread
    } else {
        Route::Surface(Box::new(thread), open.key().into())
    }
}

/// The route of `open` on thread `id` of the person's store: the thread's own page with the pane on `open`.
pub fn real_route(id: i64, open: &Open) -> Route {
    Route::Surface(
        Box::new(Route::Channel(crate::real::thread_key(id).into())),
        open.key().into(),
    )
}

/// The store thread a route's pane works on: `Thread(_, t<id>)`, or a surface other than the canvas on `t<id>`.
fn thread_of(route: &Route) -> Option<i64> {
    match route {
        Route::Thread(_, t) => crate::real::thread_id(t),
        Route::Surface(host, key) => match host.as_ref() {
            Route::Channel(c) if key.as_ref() != "canvas" => crate::real::thread_id(c),
            h => thread_of(h),
        },
        _ => None,
    }
}

/// Moves the app to `route` from a click handler (the root view owns the route). Other pages can
/// link here the same way, e.g. `surfaces::go(surfaces::thread_route(&Open::Changes), w, cx)`.
pub fn go(route: Route, window: &mut Window, cx: &mut App) {
    if let Some(Some(nova)) = window.root::<crate::Nova>() {
        nova.update(cx, |v, cx| v.go_to(route, window, cx));
    }
}

/// The route of a reference scene: a surface key on the fixture thread, except the browser
/// beside the Lead DM (212, key `dm/browser`) and the canvas on # site-launch (213).
pub fn scene_route(key: &str) -> Route {
    // A scene that wants walk r6's run panel drafts stages them after this; every other coding scene draws without
    // (the run details, the header's + menu open, the Browser panel's fake).
    crate::chat::obs::stage(None);
    panels::unstage();
    stream::unstage();
    match key {
        "dm/browser" => Route::Surface(Box::new(Route::Dm("Lead".into())), "browser".into()),
        "canvas" => Route::Surface(
            Box::new(Route::Channel("site-launch".into())),
            "canvas".into(),
        ),
        // 201p and its states: where the sample pull request stands (every other key puts it back to ready).
        k => {
            use pr::Verdict as V;
            let (k, v) = match k {
                "pr/conflicts" => ("pr", V::Conflicts),
                "pr/failing" => ("pr", V::Failing),
                "pr/log" => ("pr", V::Failing),
                "pr/running" => ("pr", V::Running),
                "pr/review" => ("pr", V::ChangesRequested),
                "pr/draft" => ("pr", V::Draft),
                "pr/merged" => ("pr", V::Merged),
                k => (k, V::Ready),
            };
            // 209s: two files side by side (the key names the left file; the right is the form it feeds).
            // 201l: the failing check's log, open in the pane.
            pr::stage_log(key == "pr/log");
            // 201h: the Changes tab on its History.
            history::stage(k == "changes/history");
            // 201ra: a changed file's row asking "Revert this file?".
            revert::stage(k == "changes/ask");
            // 201w: the place under the chat box with its menu open.
            crate::chat::run_on::stage(k == "changes/runs-on");
            let k = if matches!(k, "changes/history" | "changes/runs-on" | "changes/ask") {
                "changes"
            } else {
                k
            };
            let split = k.strip_prefix("split/");
            code::stage_split(split.is_some());
            let held = split.map(|left| format!("file/{left}"));
            let k = held.as_deref().unwrap_or(k);
            // 202d: the sample's local app is not answering (every other key puts it back up).
            preview::stage_down(k == "preview/down");
            // 218: a Page in the preview.
            preview::stage_page(
                matches!(k, "page" | "page/media" | "page/pen"),
                k == "page/media",
            );
            // 220: the person drawing on the Page.
            preview::stage_pen(k == "page/pen");
            let k = if matches!(k, "preview/down" | "page" | "page/media" | "page/pen") {
                "preview"
            } else {
                k
            };
            pr::stage(v);
            thread_route(&Open::parse(k).unwrap_or(Open::Changes))
        }
    }
}

/// Everything the pane remembers while its page is shown.
pub struct PaneState {
    pub open: bool,
    pub tab: Tab,
    /// The fifth tab is Desktop (216) rather than Browser.
    pub remote_desktop: bool,
    pub preview: PreviewOf,
    pub change: usize,
    /// The changed file the Changes tab shows when one was asked for by path (a work log's edit row); a pick in the
    /// list clears it.
    pub change_path: Option<SharedString>,
    /// The changed file whose row asks "Revert this file?" (T3 Code's per-file revert).
    pub revert_ask: Option<SharedString>,
    /// The sample's reverted files: they leave its list (it has no repository to restore).
    pub reverted: HashSet<SharedString>,
    /// Where a revert runs when the pane has no store thread (tests point it at a fake git's folder).
    pub revert_folder: Option<std::path::PathBuf>,
    /// The file the Files tab shows.
    pub file: SharedString,
    /// Editor tabs for code files (209), the active one is `file` when it is code.
    pub editors: Vec<SharedString>,
    /// The file held on the right when the editor is split in two; the left side is `file`.
    pub split: Option<SharedString>,
    pub dirty: HashSet<SharedString>,
    /// Folders open in the file tree: the open file's folders, and any the user opened.
    pub open_dirs: HashSet<SharedString>,
    pub md_source: bool,
    pub json_raw: bool,
    /// A JSON list of records shows as a table unless the person picked Tree.
    pub json_tree: bool,
    /// A 3D model's turn (yaw, pitch) and the pointer while it is dragged.
    pub model_turn: (f32, f32),
    pub model_drag: Option<(f32, f32)>,
    /// A page file (html, svg) shows its source instead of the drawn page.
    pub page_source: bool,
    /// The person is drawing on the Page in the preview: the strokes so far, in the board's own points.
    pub pen: Option<Vec<Vec<(f32, f32)>>>,
    /// The drawing board's place in the window, as it was last painted (where a pointer's point lands).
    pub pen_board: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
    pub json_folded: HashSet<String>,
    pub slide: usize,
    pub term_tab: usize,
    pub calc: Calculator,
    /// Browser or desktop: the user took control from the pilot.
    pub taken_over: bool,
    pub playing: bool,
    /// The coding composer's slash menu (202).
    pub slash_open: bool,
    /// The Files tab's list of workspace files, opened from the path.
    pub picker_open: bool,
    /// The Files tab shows what the thread made (T52) instead of a file; the earlier threads' fold is open.
    pub outputs_list: bool,
    /// The file tree lists past its first 500 entries.
    pub tree_all: bool,
    /// The sample shows the project fixture with the tree beside the open file (the Files stage scene).
    pub beside: bool,
    pub earlier_open: bool,
    /// The Changes tab's History: the thread's checkpoints.
    pub history: history::History,
    /// Keyboard focus for the surfaces that take typing (canvas, terminal).
    pub focus: Option<gpui::FocusHandle>,
    pub tail: canvas::Tail,
    /// Terminal: the command being typed and the commands run in this session.
    pub input: String,
    pub ran: Vec<data::Block>,
    /// Scene renders and tests: the reference's sample thread. Off on the person's data and on an empty run, where each
    /// surface shows what is there or its empty state.
    pub sample: bool,
    /// The store thread, on the person's data.
    pub real: Option<real::Real>,
    /// The address the person typed in the live preview's URL bar, with the app address it was typed over: it holds
    /// until a turn announces another app.
    pub typed_url: Option<(String, String)>,
    /// The live preview's URL field, made on first draw.
    pub url_field: Option<Entity<nova_kit::controls::TextField>>,
    /// A web page opened inside the Browser tab (a provider artifact link); `None` is the Pilot-driven browser. It is the
    /// open browser tab's, when that tab shows a page in the web view ([`browser_tabs`]).
    pub browser_url: Option<SharedString>,
    /// The Browser panel's tabs and the open one.
    pub browser_tabs: browser_tabs::Tabs,
    /// The panel the person last picked from the header's + (Files and Code share a tab).
    pub picked: Option<panels::Panel>,
    /// The thread whose panel choice this pane keeps, and what it showed when last kept ([`panels::keep`]).
    pub panel_key: Option<SharedString>,
    pub panel_was: Option<(bool, Option<panels::Panel>)>,
    /// The Browser panel's live picture, while a browser streams to it.
    pub stream: Option<stream::Stream>,
    events: Option<gpui::Subscription>,
    /// The live shell, when one runs (feature `terminal`).
    #[cfg(feature = "terminal")]
    pub live: Option<std::rc::Rc<std::cell::RefCell<terminal_live::Live>>>,
    /// The lazy webviews and the surfaces that own them (feature `webview`).
    #[cfg(feature = "webview")]
    pub web: web::Slots,
}

impl PaneState {
    pub fn new(open: Option<Open>) -> Self {
        Self::with(open, true)
    }

    /// A pane on the sample thread, or with nothing open yet.
    pub fn with(open: Option<Open>, sample: bool) -> Self {
        let mut s = Self {
            open: true,
            tab: Tab::Changes,
            remote_desktop: false,
            preview: PreviewOf::Desktop,
            change: 0,
            change_path: None,
            revert_ask: revert::staged_ask(sample),
            reverted: HashSet::new(),
            revert_folder: None,
            file: if sample {
                "docs/launch-plan.md".into()
            } else {
                SharedString::default()
            },
            editors: if sample {
                vec![
                    "src/signup/useSignup.ts".into(),
                    "src/signup/SignupForm.tsx".into(),
                    "src/signup/fields.ts".into(),
                ]
            } else {
                Vec::new()
            },
            split: if sample && code::staged_split() {
                Some(code::SPLIT_RIGHT.into())
            } else {
                None
            },
            dirty: if sample {
                ["src/signup/SignupForm.tsx".into()].into_iter().collect()
            } else {
                HashSet::new()
            },
            open_dirs: HashSet::new(),
            md_source: false,
            json_raw: false,
            json_tree: false,
            model_turn: model::REST,
            model_drag: None,
            page_source: false,
            pen: None,
            pen_board: Default::default(),
            json_folded: HashSet::new(),
            slide: 2,
            term_tab: 0,
            calc: Calculator::FIXTURE,
            taken_over: false,
            playing: false,
            slash_open: false,
            picker_open: false,
            outputs_list: false,
            tree_all: false,
            beside: false,
            earlier_open: false,
            history: if sample && history::staged() {
                history::History {
                    open: true,
                    rows: Some(Ok(history::sample_points())),
                    ..Default::default()
                }
            } else {
                Default::default()
            },
            focus: None,
            tail: canvas::Tail::new(),
            input: String::new(),
            ran: Vec::new(),
            sample,
            real: None,
            typed_url: None,
            url_field: None,
            browser_url: None,
            browser_tabs: Default::default(),
            picked: None,
            panel_key: None,
            panel_was: None,
            stream: None,
            events: None,
            #[cfg(feature = "terminal")]
            live: None,
            #[cfg(feature = "webview")]
            web: web::Slots::default(),
        };
        match open.unwrap_or(Open::Changes) {
            Open::Changes => s.tab = Tab::Changes,
            Open::Diff(p) => {
                s.tab = Tab::Changes;
                s.change_path = Some(p);
            }
            Open::Pr => s.tab = Tab::Pr,
            Open::Preview(p) => {
                s.tab = Tab::Preview;
                s.preview = p;
                if p == PreviewOf::Desktop {
                    s.slash_open = true;
                }
            }
            Open::File(p) => s.open_file(p),
            Open::Terminal => s.tab = Tab::Terminal,
            Open::Browser => s.tab = Tab::Remote,
            Open::Web(url) => {
                s.tab = Tab::Remote;
                s.remote_desktop = false;
                s.open_web(url);
            }
            Open::Desktop => {
                s.tab = Tab::Remote;
                s.remote_desktop = true;
            }
            Open::Canvas => {}
            Open::Tree(p) => {
                s.beside = true;
                s.editors.clear();
                s.dirty.clear();
                s.open_dirs.insert("src".into());
                s.open_file(p);
            }
            Open::Outputs => {
                s.tab = Tab::Files;
                s.outputs_list = true;
            }
        }
        s
    }

    /// Opens the pane on `open` (a Pilot's `artifact {open: true}`, `thread://open`).
    pub fn show(&mut self, open: Open) {
        self.open = true;
        match open {
            Open::Changes => self.tab = Tab::Changes,
            Open::Diff(p) => {
                self.tab = Tab::Changes;
                self.change_path = Some(p);
            }
            Open::Pr => self.tab = Tab::Pr,
            Open::Preview(p) => {
                self.tab = Tab::Preview;
                self.preview = p;
            }
            Open::File(p) | Open::Tree(p) => self.open_file(p),
            Open::Terminal => self.tab = Tab::Terminal,
            Open::Browser => self.tab = Tab::Remote,
            Open::Web(url) => {
                self.tab = Tab::Remote;
                self.remote_desktop = false;
                self.open_web(url);
            }
            Open::Desktop => {
                self.tab = Tab::Remote;
                self.remote_desktop = true;
            }
            Open::Canvas => {}
            Open::Outputs => {
                self.tab = Tab::Files;
                self.outputs_list = true;
            }
        }
    }

    /// Shows `path` in the Files tab; code files also become the active editor tab.
    pub fn open_file(&mut self, path: SharedString) {
        self.tab = Tab::Files;
        self.outputs_list = false;
        let mut dir = String::new();
        for seg in path
            .split('/')
            .collect::<Vec<_>>()
            .split_last()
            .map(|(_, d)| d.to_vec())
            .unwrap_or_default()
        {
            if !dir.is_empty() {
                dir.push('/');
            }
            dir.push_str(seg);
            self.open_dirs.insert(dir.clone().into());
        }
        if data::Kind::of(&path) == data::Kind::Code && !self.editors.contains(&path) {
            self.editors.push(path.clone());
        }
        self.file = path;
    }

    /// Splits the editor: the file shown stays on the right while another is picked on the left. Again closes the
    /// split. Nothing to split with no file open.
    pub fn toggle_split(&mut self) {
        self.split = match (&self.split, self.file.is_empty()) {
            (None, false) => Some(self.file.clone()),
            _ => None,
        };
    }

    /// Closes an editor tab; the file shown moves to the neighbour (or the first open file).
    pub fn close_editor(&mut self, path: &str) {
        let Some(i) = self.editors.iter().position(|p| p.as_ref() == path) else {
            return;
        };
        self.editors.remove(i);
        self.dirty.remove(path);
        if self.file.as_ref() == path {
            if let Some(next) = self
                .editors
                .get(i.min(self.editors.len().saturating_sub(1)))
            {
                self.file = next.clone();
            }
        }
    }

    pub fn toggle_dir(&mut self, dir: SharedString) {
        if !self.open_dirs.remove(&dir) {
            self.open_dirs.insert(dir);
        }
    }
}

/// The pane's state entity for this page, created on first draw from the route's surface key. On the person's data
/// it opens the route's store thread, reads its changes and keeps them live on the bus.
fn state(route: &Route, window: &mut Window, cx: &mut App) -> Entity<PaneState> {
    let open = match route {
        Route::Surface(_, key) => Open::parse(key),
        _ => None,
    };
    let keyed = open.is_some();
    let source = nova_data::source(cx);
    let thread = thread_of(route);
    let (panel_key, route_key) = (panels::thread_key(route), format!("{route:?}"));
    window.use_keyed_state(
        ElementId::Name(format!("surface-pane:{route:?}").into()),
        cx,
        move |_, cx| {
            let mut s = PaneState::with(open, matches!(source, nova_data::Source::Sample));
            // Walk r6's run panel drafts show the thread as a stored one opens: its whole chat, the work pane shut.
            s.open &= crate::chat::obs::staged().is_none();
            s.focus = Some(cx.focus_handle());
            if let (nova_data::Source::Real(api), Some(id)) = (source, thread) {
                s.real = real::Real::open(api, id);
                // Walk r4 (18: "shouldn't default to this kind of view where it's like a 75-25 split", "shouldn't
                // default to changes"): a stored sub-thread opens as its whole chat, the work panel shut and one press
                // away; a pane key (a file, the preview) still opens its pane.
                if s.real.is_some() && !keyed {
                    s.open = false;
                }
            }
            if s.real.is_some() {
                if let Some(bus) = nova_data::bus(cx) {
                    s.events = Some(cx.subscribe(
                        &bus,
                        |s: &mut PaneState, _, ev: &nova_data::AppEvent, cx| real::heard(s, ev, cx),
                    ));
                }
                real::refresh(&mut s, cx);
            }
            // Max on r5: a thread opens its pane as the person left it from the header's +; a pane key still opens
            // what it names.
            if !keyed {
                if let Some(choice) = panel_key.as_deref().and_then(panels::stored) {
                    panels::restore(&mut s, choice);
                }
            }
            s.panel_key = panel_key;
            stream::take_staged(&route_key, &mut s);
            s
        },
    )
}

/// The folder the pane's files come from: the sample's, the thread's, or none.
fn workspace(st: &Entity<PaneState>, cx: &App) -> Box<dyn Workspace> {
    let s = st.read(cx);
    if s.sample && s.beside {
        return Box::new(DiskWorkspace::new(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("fixtures")
                .join("project"),
        ));
    }
    if s.sample {
        return Box::new(DiskWorkspace::fixture());
    }
    match s.real.as_ref().and_then(|r| r.folder.clone()) {
        Some(f) => Box::new(DiskWorkspace::folder(f)),
        None => Box::new(data::NoFolder),
    }
}

/// One line of a doc's hover preview: a heading, a paragraph or a bullet, its text as plain words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewLine {
    Heading(String),
    Text(String),
    Bullet(String),
}

/// The first `n` lines of the doc a chip opens (`file/<rel>`), read from the thread's folder (the sample's on
/// sample data), for the hover preview (owner, Nov 17: hover shows the real doc, not a skeleton). Empty when the
/// chip opens no file, the file is missing or it is not text.
pub fn doc_preview(open: &str, folder: Option<std::path::PathBuf>, n: usize) -> Vec<PreviewLine> {
    use parse::{Block, Inline};
    let Some(rel) = open.strip_prefix("file/") else {
        return Vec::new();
    };
    let ws: Box<dyn Workspace> = match folder {
        Some(f) => Box::new(DiskWorkspace::folder(f)),
        None => Box::new(DiskWorkspace::fixture()),
    };
    let Some(text) = ws.read(rel).ok().and_then(|b| String::from_utf8(b).ok()) else {
        return Vec::new();
    };
    let words = |v: &[Inline]| {
        v.iter()
            .map(|i| match i {
                Inline::Text(s) | Inline::Strong(s) | Inline::Code(s) => s.as_str(),
            })
            .collect::<String>()
    };
    let mut out = Vec::new();
    for b in parse::markdown(&text) {
        match b {
            Block::Heading(_, v) => out.push(PreviewLine::Heading(words(&v))),
            Block::Paragraph(v) => out.push(PreviewLine::Text(words(&v))),
            Block::Bullets(items) => {
                out.extend(items.iter().map(|v| PreviewLine::Bullet(words(v))))
            }
            Block::Code(c) => {
                out.extend(c.lines().next().map(|l| PreviewLine::Text(l.to_string())))
            }
        }
    }
    out.retain(|l| !matches!(l, PreviewLine::Heading(s) | PreviewLine::Text(s) | PreviewLine::Bullet(s) if s.trim().is_empty()));
    out.truncate(n);
    out
}

/// Updates the pane state and redraws.
pub(crate) fn update(
    s: &Entity<PaneState>,
    window: &mut Window,
    cx: &mut App,
    f: impl FnOnce(&mut PaneState),
) {
    s.update(cx, |st, cx| {
        f(st);
        cx.notify();
    });
    window.refresh();
}

/// The pane's changes: the sample's against its base copies, the store thread's as last read (`None` while the first
/// read runs).
pub(crate) fn changes_of(
    st: &Entity<PaneState>,
    ws: &dyn Workspace,
    cx: &App,
) -> Option<Result<std::sync::Arc<Vec<data::Change>>, String>> {
    let s = st.read(cx);
    if s.sample {
        let all = data::changes(ws).into_iter().filter(|c| !s.reverted.contains(&c.path)).collect();
        return Some(Ok(std::sync::Arc::new(all)));
    }
    match &s.real {
        Some(r) => r.changes.clone(),
        None => Some(Ok(Default::default())),
    }
}

/// The current surface colours.
pub(crate) fn tokens(cx: &App) -> SurfaceTokens {
    SurfaceTokens::for_theme(cx.theme())
}

/// The page for a thread or surface route, `None` for routes this module does not draw.
pub fn page(route: &Route, window: &mut Window, cx: &mut App) -> Option<Page> {
    let st = state(route, window, cx);
    let ws = workspace(&st, cx);
    match route.host() {
        Route::Thread(channel, thread) => {
            Some(frame::coding(channel, thread, &st, ws.as_ref(), window, cx))
        }
        Route::Dm(name) => Some(frame::dm_browser(name.as_ref(), &st, window, cx)),
        // A file or pane key on a channel opens beside that channel's chat; only the canvas is a page of its own.
        Route::Channel(channel)
            if thread_of(route).is_some()
                || matches!(route, Route::Surface(_, k) if k.as_ref() != "canvas") =>
        {
            Some(frame::coding(
                channel,
                channel,
                &st,
                ws.as_ref(),
                window,
                cx,
            ))
        }
        Route::Channel(channel) => Some(canvas::page(channel.as_ref(), &st, window, cx)),
        _ => None,
    }
}

#[cfg(test)]
mod real_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip_and_unknown_keys_are_rejected() {
        let all = [
            Open::Changes,
            Open::Preview(PreviewOf::Desktop),
            Open::Preview(PreviewOf::Mobile),
            Open::Preview(PreviewOf::Tool),
            Open::File("docs/launch-plan.md".into()),
            Open::Terminal,
            Open::Browser,
            Open::Desktop,
            Open::Canvas,
            Open::Outputs,
        ];
        for o in all {
            assert_eq!(Open::parse(&o.key()), Some(o.clone()), "{o:?}");
        }
        assert_eq!(Open::parse("nonsense"), None);
        assert_eq!(
            thread_route(&Open::Changes),
            Route::Thread("site-launch".into(), "signup-form".into())
        );
        assert_eq!(
            thread_route(&Open::Terminal).host(),
            &Route::Thread("site-launch".into(), "signup-form".into())
        );
        // A store thread's pane: every surface but the canvas is the thread's.
        assert_eq!(thread_of(&real_route(7, &Open::Terminal)), Some(7));
        assert_eq!(
            thread_of(&real_route(7, &Open::Canvas)),
            None,
            "the canvas is the channel's"
        );
        assert_eq!(thread_of(&Route::Thread("t3".into(), "t9".into())), Some(9));
        assert_eq!(
            thread_of(&thread_route(&Open::Changes)),
            None,
            "the sample thread is not in the store"
        );
        assert_eq!(
            real_route(7, &Open::File("src/a.rs".into())).host(),
            &Route::Channel("t7".into())
        );
    }

    #[test]
    fn a_route_sets_the_first_tab() {
        let s = PaneState::new(Some(Open::File("src/signup/useSignup.ts".into())));
        assert_eq!(s.tab, Tab::Files);
        assert_eq!(s.file.as_ref(), "src/signup/useSignup.ts");
        let s = PaneState::new(None);
        assert_eq!(s.tab, Tab::Changes);
        let s = PaneState::new(Some(Open::Desktop));
        assert!(s.remote_desktop && s.tab == Tab::Remote);
        assert_eq!(
            PaneState::new(Some(Open::Preview(PreviewOf::Tool))).preview,
            PreviewOf::Tool
        );
    }

    #[test]
    fn editor_tabs_open_once_and_close_to_a_neighbour() {
        let mut s = PaneState::new(None);
        s.open_file("src/signup/EmailField.tsx".into());
        s.open_file("src/signup/EmailField.tsx".into());
        assert_eq!(
            s.editors
                .iter()
                .filter(|p| p.as_ref() == "src/signup/EmailField.tsx")
                .count(),
            1
        );
        assert_eq!(s.tab, Tab::Files);
        s.file = "src/signup/SignupForm.tsx".into();
        s.close_editor("src/signup/SignupForm.tsx");
        assert!(!s.dirty.contains("src/signup/SignupForm.tsx"));
        assert_eq!(
            s.file.as_ref(),
            "src/signup/fields.ts",
            "moves to the tab that took its place"
        );
        s.open_file("docs/launch-plan.md".into());
        assert!(
            !s.editors
                .iter()
                .any(|p| p.as_ref() == "docs/launch-plan.md"),
            "documents are not editor tabs"
        );
        assert!(
            s.open_dirs.contains("docs"),
            "opening a file opens its folders"
        );
        assert!(s.open_dirs.contains("src") && s.open_dirs.contains("src/signup"));
        assert!(
            !s.open_dirs.contains("config"),
            "other folders start closed"
        );
        s.toggle_dir("docs".into());
        assert!(!s.open_dirs.contains("docs"));
        s.toggle_dir("docs".into());
        assert!(s.open_dirs.contains("docs"));
    }

    /// The browser's and the remote screen's frames do not reach this app yet: the pane's fifth tab is
    /// scenes-only; on the person's data a deep link still lands on the pane's honest empty state.
    #[gpui::test]
    fn the_remote_tab_stands_in_the_row(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        cx.executor().allow_parking();
        let (nova, vcx) = cx.add_window_view(|_, _| {
            crate::Nova::new(thread_route(&Open::Changes), nova_shell::Chrome::Mac)
        });
        // Contract change (Max, 17:39 walk, 08 and 09: Browser hid in More while there was room): it stands in the row
        // wherever its icon fits, the least window too.
        vcx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_MIN_W), gpui::px(nova_kit::units::WINDOW_H)));
        vcx.run_until_parked();
        // Contract change (walk-r2 lane L, owner Nov 28, LAYOUT.md call 6: "I don't like how it's just doing the icons ... it looks too condensed"): tabs carry their words, and short of room the last go to More rather than to icons; the
        // browser is in the row or under More, never gone.
        assert!(
            vcx.debug_bounds("pane-tab-Browser").is_some()
                || vcx.debug_bounds("pane-tab-More").is_some(),
            "the sample pane reaches the browser"
        );

        let booted = nova_data::testing::boot_temp("surfaces-remote-tab");
        let id = vcx.update(|_, cx| {
            nova_data::install(booted, cx);
            nova_data::api(cx)
                .unwrap()
                .store
                .lock()
                .unwrap()
                .create_thread("Plain thread", "claude", None)
                .unwrap()
        });
        vcx.update(|_, cx| {
            nova.update(cx, |n, cx| {
                n.route = real_route(id, &Open::Changes);
                cx.notify();
            });
        });
        vcx.run_until_parked();
        assert!(
            vcx.debug_bounds("pane-tab-Changes").is_some(),
            "the person's pane keeps its tabs"
        );
        // Contract change (17:39 walk, 08 and 09): the Pilot's browser reaches real data, its tab in the row there too.
        // Contract change (walk-r2 lane L, owner Nov 28, LAYOUT.md call 6): tabs keep their words, so in the least
        // window the browser may wait under More before it runs; it is reached, and never as Desktop.
        assert!(
            (vcx.debug_bounds("pane-tab-More").is_some() || vcx.debug_bounds("pane-tab-Browser").is_some())
                && vcx.debug_bounds("pane-tab-Desktop").is_none(),
            "the browser's tab reached on real data before a browser runs"
        );
    }

    /// Owner, walking 568845f16 (Nov 28): "whatever's open or in use, it shows". At the full window the browser is not
    /// in the row while nothing uses it, More holds it; opened, it stands in the row with its icon and word.
    #[gpui::test]
    fn the_browser_tab_shows_only_while_it_is_open_or_in_use(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        cx.executor().allow_parking();
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(nova_kit::units::WINDOW_H)));
            for _ in 0..3 {
                vcx.run_until_parked();
                vcx.update(|window, cx| window.draw(cx).clear(cx));
            }
        };
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(thread_route(&Open::Changes), nova_shell::Chrome::Mac));
        draw(vcx);
        assert!(vcx.debug_bounds("pane-tab-Changes").is_some(), "control: the row is drawn");
        assert!(vcx.debug_bounds("pane-tab-Browser").is_none(), "no browser in use, none in the row");
        assert!(vcx.debug_bounds("pane-tab-More").is_some(), "More reaches it");
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(thread_route(&Open::Browser), nova_shell::Chrome::Mac));
        draw(vcx);
        assert!(vcx.debug_bounds("pane-tab-Browser").is_some() && vcx.debug_bounds("pane-tab-Browser-icon").is_some(), "open, it stands in the row with its icon");
    }

    /// Max, 17:39 walk (11): more room where the chat and the panel meet the divider: the box and the rows stand 24 in
    /// from it on the chat's side, the panel's tabs 24 off it on the other.
    #[gpui::test]
    fn the_chat_and_the_panel_stand_clear_of_the_divider(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        cx.executor().allow_parking();
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(thread_route(&Open::Changes), nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(nova_kit::units::WINDOW_H)));
        for _ in 0..3 {
            vcx.run_until_parked();
            vcx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let chat = vcx.debug_bounds("pane-chat").expect("the chat beside the pane");
        let (boxed, tabs) = (vcx.debug_bounds("composer-column").expect("the box"), vcx.debug_bounds("pane-tabs").expect("the tabs"));
        let gutter = nova_kit::units::sp_12 - 0.5;
        assert!(f32::from(chat.right() - boxed.right()) >= gutter, "the box clear of the divider: {boxed:?} in {chat:?}");
        assert!(f32::from(tabs.left() - chat.right()) >= gutter, "the tabs clear of the divider: {tabs:?} after {chat:?}");
    }

    /// Max, 17:39 walk (08: the row cramped while there was room; 09: Browser hidden in More with no icon in a tight
    /// menu): at the full window every tab stands in the row, the kit's gap apart, Browser last; short of room the tabs
    /// go to their icons and Browser stays.
    #[gpui::test]
    fn the_browser_tab_stands_in_the_row_when_it_fits(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        cx.executor().allow_parking();
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(thread_route(&Open::Changes), nova_shell::Chrome::Mac));
        // Contract change (Max, Nov 30 11:38: the pane "usually takes up almost like 60 of the page"): the pane first opens at
        // 40% of the page, where the tabs short of room go under More; this test is about the tab row with the room the pane
        // had, so the pane is widened to it first.
        let at = |vcx: &mut gpui::VisualTestContext, w: f32| {
            vcx.simulate_resize(gpui::size(gpui::px(w), gpui::px(nova_kit::units::WINDOW_H)));
            for _ in 0..3 {
                vcx.run_until_parked();
                vcx.update(|window, cx| window.draw(cx).clear(cx));
            }
            vcx.update(|window, cx| super::widen_pane(window, cx));
            for _ in 0..3 {
                vcx.run_until_parked();
                vcx.update(|window, cx| window.draw(cx).clear(cx));
            }
        };
        // Contract change (walk-r2 lane L, owner Nov 28, LAYOUT.md call 6: "I don't like how it's just doing the icons ... it looks too condensed"): every tab in the row is its word alone, the kit's gap apart; short of room the last tabs go
        // to More (whose menu rows keep their icons), never to bare icons.
        for w in [nova_kit::units::WINDOW_W, nova_kit::units::WINDOW_MIN_W] {
            at(vcx, w);
            assert!(vcx.debug_bounds("pane-tab-Browser").is_some() || vcx.debug_bounds("pane-tab-More").is_some(), "{w}: the browser in the row or under More");
            // Contract change (owner's third walk, Nov 28: "icons with the text is what I meant"): a tab in the row wears
            // its icon and its word.
            // Contract change (Max, Nov 30 13:09: "if it's just a one page just you know show that one page in the icon
            // and then you know three dots"): a row down to its open page alone is that page's icon, then More.
            let names = ["Changes", "Files", "Terminal", "Preview", "Browser"];
            let shown = names.iter().filter(|n| vcx.debug_bounds(format!("pane-tab-{n}").leak()).is_some()).count();
            for name in names {
                if let Some(tab) = vcx.debug_bounds(format!("pane-tab-{name}").leak()) {
                    let icon = vcx.debug_bounds(format!("pane-tab-{name}-icon").leak()).unwrap_or_else(|| panic!("{w}: {name} wears its icon"));
                    match shown {
                        1 => assert!(tab.right() - icon.right() < gpui::px(24.), "{w}: {name} alone is its icon"),
                        _ => assert!(tab.right() - icon.right() > gpui::px(24.), "{w}: {name}'s word follows its icon"),
                    }
                }
            }
        }
        at(vcx, nova_kit::units::WINDOW_W);
        let (files, terminal) = (vcx.debug_bounds("pane-tab-Files").unwrap(), vcx.debug_bounds("pane-tab-Terminal").unwrap());
        assert!(f32::from(terminal.left() - files.right()) >= super::widgets::PANE_TABS_GAP - 0.5, "the kit's spacing between tabs: {files:?} {terminal:?}");
        assert_eq!(super::widgets::tab_glyph("Browser"), Some("globe"), "the globe, in the row and in More");
    }

    /// Good Company BRAND.md 16 (contract change from Nov 17's More menu): the panel's tabs are Changes, Files,
    /// Terminal, Preview, in that order, each in the row.
    #[gpui::test]
    fn the_panel_tabs_are_changes_files_terminal_preview_in_that_order(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(nova_kit::theme::init);
        cx.executor().allow_parking();
        let (_nova, vcx) = cx.add_window_view(|_, _| {
            crate::Nova::new(thread_route(&Open::Changes), nova_shell::Chrome::Mac)
        });
        vcx.run_until_parked();
        // Contract change (Max, Nov 30 11:38: the pane "usually takes up almost like 60 of the page"): the pane
        // first opens at 40% of the page; this test is about the pane with the room it had, so it is widened to it
        // first.
        vcx.update(|window, cx| super::widen_pane(window, cx));
        for _ in 0..3 {
            vcx.run_until_parked();
            vcx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let xs: Vec<f32> = ["Changes", "Files", "Terminal", "Preview"]
            .iter()
            .map(|name| {
                f32::from(
                    vcx.debug_bounds(format!("pane-tab-{name}").leak())
                        .unwrap_or_else(|| panic!("the {name} tab draws"))
                        .left(),
                )
            })
            .collect();
        assert!(xs.windows(2).all(|w| w[0] < w[1]), "left to right: {xs:?}");
    }
}
