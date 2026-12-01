//! Onboarding (010 welcome, 011 provider, 012 connect): the reference's three full-window steps
//! with step dots (COMPONENTS F "Step dots": active 18 x 5 pill text-1, others 5 px `#d6d6d6`,
//! 6 apart). It runs on first launch (the `onboarded` flag in local settings, `settings.rs`) and
//! from the palette. The live flow is two steps until another device can run work (`Flow::app`):
//! welcome, provider, done (ticket 236: a first sendable chat in two steps).
//!
//! On the person's data each provider tile says whether its agent program is installed and signed in
//! (`settings::clis`: the back end's detection, the version through seq-clis, the CLI's own status command).
//! The picked tile's primary button walks the path to a working chat: Install puts on a missing
//! program Sequence knows (winget, Homebrew or npm), a signed-out one opens the CLI's own sign-in,
//! a ready one moves on, and one Sequence cannot put on this computer opens the vendor's own
//! install page — the step stays up, never a dead chat behind it (264). Scenes keep the
//! reference's plain tiles and three dots.
//!
//! Motion (owner, Nov 5: "onboarding has no motion"): the flow fades and rises in, steps slide into each other while
//! the active dot stretches to its new place, and provider marks lift on hover and settle when picked.
//!
//! Side by side (UI-RULES 8; owner: "left side you choose, right side you have a demo of the app"): the window is two
//! halves. The left holds the step's one question, its options and one ink primary, left-aligned; the right is a
//! live skeleton of the app ([`preview`]) that each choice builds, and the final Continue folds into the first screen.

#[path = "onboarding_preview.rs"]
pub mod preview;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, Context, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use nova_kit::controls::{card, fade_listener, hover_mix, hover_state, mix, Button, ButtonKind, StatusMark};
use nova_kit::controls::focus::KeyRing;
use nova_kit::icons::{icon, mark, Mark};
use nova_kit::motion::{ease, Transition, Tween};
use nova_kit::overlays::{self, glyph, menu::lead, Align, Overlay, Placement, Toast};
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme};
use nova_kit::units::{hair, radius, sp_1, sp_2, sp_3, sp_4, sp_5, sp_6, sp_8, sp_12, sp_16};

use super::data::{devices, onboarding_providers, Act, Device, DeviceState, Provider};
use super::Actions;
use crate::pages::settings::clis::{self, Cli};
use crate::pages::settings::providers;
use preview::Preview;

// Heights and paddings by role (#1029), one name per place a design fixes a size.
const ONB_STEP_DOT_H: f32 = 5.;
/// A provider option's row (UI-RULES 3: settings rows 44, hairline dividers).
const OPTION_H: f32 = 56.;
/// A provider's row in a window too short for the lines (the 480 minimum): the name alone.
const OPTION_SHORT_H: f32 = 44.;
/// Under this window height the provider rows drop their second line.
const SHORT_WINDOW: f32 = 640.;
/// A first-step choice: its icon tile, its name and one line under it.
const FIRST_H: f32 = 64.;
const FIRST_TILE: f32 = 36.;
const TILE_META_H: f32 = 16.;
const TILE_META_PAD_X: f32 = 12.;
const DEVICE_ROW_H: f32 = 70.;
const DEVICE_NAME_H: f32 = 20.;
const DEVICE_STATUS_H: f32 = 20.;
const DEVICE_ROW_DIVIDER_H: f32 = 1.;
const ONB_TILE_GRID_PAD: f32 = 12.;
/// The left half's side padding (layout, above the spacing scale) and its column's widest.
const LEFT_PAD: f32 = 64.;
/// How far down the window every step's dots sit, as a share of its height.
const STEP_TOP: f32 = 0.2;
/// The window height at which the step starts at the very top (the 480 minimum), and how fast the gap opens above it.
const STEP_TOP_FROM: f32 = 480.;
const STEP_TOP_RATE: f32 = 0.45;

/// The gap above a step's dots in a window `h` tall: none at the minimum, so the key door under the buttons still
/// fits, opening to a fifth of the window.
pub fn step_top(h: f32) -> f32 {
    (h * STEP_TOP).min((h - STEP_TOP_FROM) * STEP_TOP_RATE).max(0.)
}
const COLUMN_W: f32 = 440.;
/// The dots-and-Back line over the question (a ghost button's height).
const HEAD_LINE_H: f32 = 28.;
/// A provider mark in its option row.
const OPTION_MARK: f32 = 20.;
/// The cards' corner (UI-RULES 3: cards 12).
const CARD_R: f32 = radius::SETTINGS_CARD;
/// The step's one filled button (UI-RULES 4): the kit's page-level ink primary (text-1 fill, ground label;
/// UI-RULES 10 batch 2 retunes the role itself), a long pill so the step's one action reads at a glance.
fn ink(id: &'static str, text: impl Into<SharedString>) -> Button {
    Button::primary_large(id, text).long()
}

/// The agent program behind an onboarding tile, by the display name it shows (the catalog's
/// provider name; `parse` also takes the product spelling older shots used).
pub fn tile_cli<'a>(name: &str, list: &'a [Cli]) -> Option<&'a Cli> {
    let p = nova_kit::catalog::Provider::parse(name)?;
    list.iter().find(|c| c.kind == clis::kind_of(p))
}

/// The one tile whose program is installed and signed in, when exactly one is: the step opens with
/// it picked, so a ready CLI's person clicks only Continue (556). Zero or several ready picks
/// nothing — the person chooses.
pub fn ready_tile(tiles: &[Provider], list: &[Cli]) -> Option<usize> {
    let mut ready = tiles
        .iter()
        .enumerate()
        .filter(|(_, p)| tile_cli(&p.name, list).is_some_and(|c| c.installed() && c.sign_in == clis::SignIn::SignedIn))
        .map(|(i, _)| i);
    match (ready.next(), ready.next()) {
        (Some(i), None) => Some(i),
        _ => None,
    }
}

/// What a tile says under its name: the account a signed-in CLI's own status command named (778; never a credential
/// file), else "Signed in", "Signed out", "Not installed", or "Checking" while the first check runs.
pub fn tile_status(name: &str, list: &[Cli], checking: bool) -> gpui::SharedString {
    match tile_cli(name, list) {
        // Only an address is an account: a login method ("ChatGPT", "API key") or a plan says how, not who.
        Some(c) if c.sign_in == clis::SignIn::SignedIn => {
            c.account.clone().filter(|a| a.contains('@')).map_or_else(|| c.status().into(), Into::into)
        }
        Some(c) => c.status().into(),
        None if checking => "Checking".into(),
        None => "Not installed".into(),
    }
}

/// A program a key would make ready (#769): installed, not signed in, of a provider that takes a key (Settings' rule
/// for "Use an API key instead").
pub fn needs_key(c: &Cli) -> bool {
    c.installed() && c.sign_in != clis::SignIn::SignedIn && providers::key_link(&c.kind, true)
}

/// The programs as the step reads them: one whose provider holds a key account runs on that key, so its tile is ready
/// as a signed-in one is (#769). `keyed` (the providers with a key) is read only when a key could change a tile.
pub fn with_keys(mut list: Vec<Cli>, keyed: impl FnOnce() -> Vec<String>) -> Vec<Cli> {
    if list.iter().any(needs_key) {
        let keyed = keyed();
        for c in list.iter_mut().filter(|c| needs_key(c) && keyed.contains(&c.kind)) {
            c.sign_in = clis::SignIn::SignedIn;
        }
    }
    list
}

#[cfg(test)]
thread_local! {
    /// How many times the step read the accounts for [`keyed`] (tests count it: once per check and per saved key).
    static KEYED_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The providers that hold a key account on the person's data; none in scenes or when the list cannot be read.
fn keyed(cx: &gpui::App) -> Vec<String> {
    #[cfg(test)]
    KEYED_READS.with(|r| r.set(r.get() + 1));
    let list = nova_data::api(cx).and_then(|api| api.accounts_list().ok()).unwrap_or_default();
    list.into_iter().filter(|p| p.accounts.iter().any(|a| a.connected_as == nova_data::sequence_core::accounts::ConnectedAs::ApiKey)).map(|p| p.provider).collect()
}

pub const STEPS: usize = 3;

/// J6 (`docs/plans/PLAN-sessions-and-journeys.md` §5): the first step's one question, "What do you want to do first?".
/// A one-time start, not a mode: every choice lands in the same app, it only picks the first screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum First {
    /// The solo builder: onboarding lands on the New thread launcher.
    Code,
    /// The solo operator: on the first Pilot's DM.
    #[default]
    Pilot,
    /// The team: on the Team page, to make or join a workspace and invite people.
    Team,
}

impl First {
    pub const ALL: [First; 3] = [First::Code, First::Pilot, First::Team];
    /// The row's selector key, glyph, title and line.
    pub fn row(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            First::Code => ("code", "terminal", "Start coding", "An agent at work in your folder"),
            First::Pilot => ("pilot", "pilots", "Hire a Pilot", "An agent with a name, a memory and a job"),
            First::Team => ("team", "users", "Set up your team", "A workspace, people and channels"),
        }
    }
    /// What the preview's main pane says will open for this choice.
    pub fn lands(self) -> &'static str {
        match self {
            First::Code => "Your first thread opens here",
            First::Pilot => "Your first Pilot's DM opens here",
            First::Team => "Your team's channels open here",
        }
    }
    /// Where onboarding ends for this choice; `pilot` is the first Pilot when one was made.
    pub fn route(self, pilot: Option<&str>) -> nova_shell::Route {
        match (self, pilot) {
            (First::Code, _) => nova_shell::Route::NewThread,
            (First::Team, _) => nova_shell::Route::Page("team".into()),
            (First::Pilot, Some(id)) => nova_shell::Route::Dm(id.to_string().into()),
            (First::Pilot, None) => nova_shell::Route::NewThread,
        }
    }
}

pub struct Flow {
    pub step: usize,
    /// How many steps this flow draws (the devices step is asked only when there is more than this
    /// computer to pick).
    pub steps: usize,
    /// The step being left and the slide to the current one.
    leaving: Option<(usize, Transition)>,
    /// The flow's own entrance.
    shown: Transition,
    /// The provider tile picked on 011 (none drawn selected in the reference).
    pub provider: Option<usize>,
    /// The step already offered its ready pick or the person picked: it never picks twice (556).
    offered_ready: bool,
    /// Why Continue could not make the first Pilot (526): the step stays up and says so.
    pub failed: Option<String>,
    pub devices: Vec<Device>,
    pub qr: nova_kit::overlays::AnchorSlot,
    actions: Actions,
    /// [`keyed`] as last read, with when: the check (its entity and finished runs) and the keys saved since (#769).
    keyed: Option<((gpui::EntityId, usize, u64), Vec<String>)>,
    /// The right half: the app as the choices so far build it.
    pub preview: Preview,
    /// J6: what the person chose to do first; where the flow ends.
    pub first: First,
}

impl Flow {
    pub fn new(step: usize, actions: Actions) -> Self {
        let (leaving, shown) = (None, Transition::start(ease::STEP));
        let step = step.min(STEPS - 1);
        let mut preview = Preview::default();
        if step == STEPS - 1 {
            preview.devices(true);
        }
        Self { step, steps: STEPS, leaving, shown, provider: None, offered_ready: false, failed: None, devices: devices(actions.mac), qr: Default::default(), actions, keyed: None, preview, first: First::default() }
    }
    /// The live flow: welcome, provider, done (ticket 236: a first sendable chat in two steps; the
    /// devices step asks again once another device can run work).
    pub fn app(actions: Actions) -> Self {
        let mut f = Self::new(0, actions);
        f.steps = if f.devices.len() > 1 { STEPS } else { STEPS - 1 };
        f
    }
    /// Next step; past the last one the flow is done (returns false).
    pub fn advance(&mut self) -> bool {
        if self.step + 1 < self.steps {
            self.leaving = Some((self.step, Transition::start(ease::STEP)));
            self.step += 1;
            if self.step == STEPS - 1 {
                self.preview.devices(false);
            }
            true
        } else {
            false
        }
    }
    /// Back one step (the step slides back in from the left); false on the first.
    pub fn back(&mut self) -> bool {
        if self.step > 0 {
            self.leaving = Some((self.step, Transition::start(ease::STEP)));
            self.step -= 1;
            true
        } else {
            false
        }
    }
    pub fn pick(&mut self, i: usize) {
        if self.preview.finishing() {
            return;
        }
        self.provider = if self.provider == Some(i) { None } else { Some(i) };
        self.failed = None;
        self.offered_ready = true;
        self.preview.provider(self.provider);
    }
    /// Whether anything in the flow is still moving: a step sliding, the entrance, or a choice arriving on the
    /// preview. Nothing is, at rest.
    pub fn moving(&self) -> bool {
        self.shown.active() || self.leaving.is_some_and(|(_, tr)| tr.active()) || self.preview.moving()
    }
    /// 526 with UI-RULES 8: Continue made the first Pilot `id`. It grows into the preview's sidebar and DM header
    /// while the preview folds into the first screen; then onboarding ends on its DM.
    fn fold_into(&mut self, id: String, name: SharedString, runs_on: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        use gpui::AppContext as _;
        self.preview.pilot(name, runs_on);
        let (actions, handle, first) = (self.actions.clone(), window.window_handle(), self.first);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(preview::MORPH.dur).await;
            // A flow closed meanwhile (the palette opened onboarding again) finishes nothing.
            if this.upgrade().is_some() {
                let _ = cx.update_window(handle, |_, w, cx| {
                    (actions.run)(Act::FinishOnboarding, w, cx);
                    (actions.run)(Act::Go(first.route(Some(&id))), w, cx);
                });
            }
        })
        .detach();
        cx.notify();
    }
}

/// The flow ends with no Pilot made (Skip, Done, sample data): where the person's first choice says; a Pilot
/// choice with no Pilot keeps the screen onboarding opened over.
fn finish_at(me: &gpui::Entity<Flow>, actions: &Actions, window: &mut Window, cx: &mut gpui::App) {
    let first = me.read(cx).first;
    (actions.run)(Act::FinishOnboarding, window, cx);
    if first != First::Pilot {
        (actions.run)(Act::Go(first.route(None)), window, cx);
    }
}

/// The name of the Pilot `id` on the store, for the preview's row and header.
fn pilot_name(api: &nova_data::Api, id: &str) -> Option<SharedString> {
    let mates = api.store.lock().ok()?.teammates().ok()?;
    mates.into_iter().find(|t| t.id == id).map(|t| t.name.into())
}

/// What the primary button does on a picked tile: put a missing program on this computer, open the
/// installed one's own sign-in, or move on (ticket 236's guided path to a working chat; the
/// signed-in path stays the default for real work).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Install,
    SignIn,
    /// The program is missing and Sequence cannot put it on this computer: the vendor's own
    /// install page is the way on, never a step toward a chat nothing can run (264).
    Manual,
    Go,
}

pub fn next_action(cli: Option<&clis::Cli>) -> Next {
    match cli {
        Some(c) if !c.installed() && c.install.is_some() => Next::Install,
        Some(c) if !c.installed() => Next::Manual,
        Some(c) if c.sign_in == clis::SignIn::SignedOut => Next::SignIn,
        _ => Next::Go,
    }
}

/// The one-line reason the provider step shows for a picked tile Sequence cannot install on this
/// computer, with the next best action (264).
pub fn blocked_reason(name: &str, page: Option<&'static str>) -> String {
    match page {
        Some(_) => format!("{name} cannot be installed from here. Get it from its install page, or pick another."),
        None => format!("{name} cannot be installed from here. Install it yourself, or pick another provider."),
    }
}

/// 526: the first Pilot Continue makes on a ready provider: the first hire preset's name when the core lists one,
/// else "Pilot", running on the picked provider's agent, in the welcome's mark. Its id, or why nothing was made.
pub fn first_pilot(api: &nova_data::Api, provider: &str) -> Result<String, String> {
    use crate::pages::settings::{pilots, real, state::Hire};
    let kind = nova_kit::catalog::Provider::parse(provider).map(clis::kind_of);
    let Some(kind) = kind.filter(|k| !k.is_empty() && real::runs_on(k, None).is_some()) else {
        return Err(format!("{provider} cannot run here yet. Pick another provider."));
    };
    let presets = api.pilot_defaults_get().map(|d| d.presets).unwrap_or_default();
    let preset = presets.first();
    // A preset names its Pilot itself, or the next free name when one already holds it (1033).
    let hire = Hire { name: if preset.is_some() { String::new() } else { "Pilot".into() }, agent: Some(kind.into()), ..Hire::default() };
    let spec = nova_kit::marks::spec::presets()[0].spec;
    pilots::hire_with(api, preset, &spec, &hire).map_err(|e| format!("Could not make your Pilot. {e}"))
}

/// How far (CSS px) a step slides as it comes in or goes.
const SLIDE: f32 = 48.0;
/// How far (CSS px) a provider tile lifts under the pointer.
const LIFT: f32 = 2.0;

/// How far (CSS px) a provider tile stands up: it lifts with the pointer over it and settles back down as it is picked.
pub fn tile_lift(hover: f32, picked: f32, reduce: bool) -> f32 {
    if reduce {
        0.0
    } else {
        LIFT * hover * (1.0 - picked)
    }
}

/// How much (0..1) dot `i` is the active pill. `from` is the step being left and how far (0..1) the change is: the
/// old pill shrinks back to a dot while the new one stretches out.
pub fn dot_on(i: usize, step: usize, from: Option<(usize, f32)>) -> f32 {
    match from {
        Some((_, p)) if i == step => p,
        Some((was, p)) if i == was => 1.0 - p,
        _ => (i == step) as u8 as f32,
    }
}

/// The step dots.
fn dots(count: usize, step: usize, from: Option<(usize, f32)>, text1: Hsla, rest: Hsla) -> gpui::Div {
    let mut row = div().flex().items_center().gap(u(6.));
    for i in 0..count {
        let on = dot_on(i, step, from);
        row = row.child(if on >= 1.0 {
            div().w(u(18.)).h(u(ONB_STEP_DOT_H)).rounded(u(2.5)).bg(text1)
        } else if on <= 0.0 {
            div().size(u(5.)).rounded_full().bg(rest)
        } else {
            div().w(u(5. + 13. * on)).h(u(ONB_STEP_DOT_H)).rounded(u(2.5)).bg(mix(rest, text1, on))
        });
    }
    row
}

impl Render for Flow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let shown = self.shown.tick(window, cx);
        let leaving = self.leaving.filter(|(_, tr)| tr.active());
        // The step keeps the half's width while the half folds away, so its words never reflow as they go.
        let vw = f32::from(window.viewport_size().width) / nova_kit::units::zoom();
        let mut left = div().flex_none().w(u(vw / 2.0)).h_full().relative();
        match leaving {
            Some((was, tr)) => {
                // Forward, the old step slides out to the left as the new one slides in from the right; Back mirrors it.
                let p = tr.tick(window, cx);
                let (gone, current) = (self.step_el(was, None, window, cx), self.step_el(self.step, Some((was, p)), window, cx));
                let dir = if self.step >= was { 1.0 } else { -1.0 };
                let (inbound, outbound) = if cx.reduce_motion() { (0.0, 0.0) } else { (dir * (1.0 - p) * SLIDE, -dir * p * SLIDE) };
                left = left
                    .child(div().absolute().size_full().left(u(outbound)).opacity(1.0 - p).child(gone))
                    .child(div().absolute().size_full().left(u(inbound)).opacity(p).child(current));
            }
            None => {
                let current = self.step_el(self.step, None, window, cx);
                left = left.child(div().absolute().size_full().top(u(self.shown.offset(8.0, cx))).opacity(shown).child(current));
            }
        }
        // The fold into the first screen: the left half narrows to nothing and fades as the preview grows.
        let (m, fade) = self.preview.fold(window, cx);
        let left_w = vw / 2.0 * (1.0 - m);
        let right = self.preview.element(&onboarding_providers(&t), &self.devices, window, cx);
        div()
            .size_full()
            .flex()
            .bg(t.bg)
            .child(div().debug_selector(|| "onb-left".into()).relative().flex_none().w(u(left_w)).h_full().overflow_hidden().opacity(1.0 - fade).child(left))
            .child(div().opacity(shown).h_full().child(right))
    }
}

/// The dots on the left and, past the first step, Back as a ghost at the line's end.
fn head_line(count: usize, step: usize, from: Option<(usize, f32)>, back: Option<impl Fn(&mut Window, &mut gpui::App) + 'static>, t: &nova_kit::Theme) -> gpui::Div {
    div()
        .flex_none()
        .h(u(HEAD_LINE_H))
        .flex()
        .items_center()
        .justify_between()
        .child(dots(count, step, from, t.text1, t.border_card).debug_selector(|| "onb-dots".into()))
        .when_some(back, |d, f| d.child(div().debug_selector(|| "onb-back".into()).child(Button::new("onb-back", ButtonKind::Text).label("Back").pill().on_click(move |_, w, cx| f(w, cx)))))
}

/// The step's question: the hero line and one plain sentence under it.
/// One line on what picking a provider means: the program that runs and whose plan pays for it.
pub fn provider_line(name: &str) -> &'static str {
    match name {
        "Anthropic" => "Claude Code, on your Claude plan",
        "OpenAI" => "Codex, on your ChatGPT plan",
        "Antigravity" | "Google" => "Gemini and more, on your Google account",
        "xAI" => "Grok, on your xAI account",
        "Cursor" => "Cursor's agent, on your Cursor plan",
        _ => "Runs on your own account",
    }
}

fn question(title: &'static str, line: &'static str, t: &nova_kit::Theme) -> gpui::Div {
    div().mt(u(sp_12)).child(card::title_detail(
        label(title, Role::PAGE_HEAD, t.text1).debug_selector(|| "onb-title".into()),
        Some(label(line, Role::MESSAGE, t.text2)),
    ))
}

impl Flow {
    fn step_el(&mut self, step: usize, dots_from: Option<(usize, f32)>, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let t = cx.theme().clone();
        let me = cx.entity();
        let next = {
            let me = me.clone();
            move |window: &mut Window, cx: &mut gpui::App| {
                // The fold has started: the step's buttons are spent.
                if me.read(cx).preview.finishing() {
                    return;
                }
                // #769: leaving the provider step takes a half-typed key with it.
                providers::close_key_form(cx);
                let more = me.update(cx, |f, cx| {
                    cx.notify();
                    f.advance()
                });
                if !more {
                    let actions = me.read(cx).actions.clone();
                    finish_at(&me, &actions, window, cx);
                }
                window.refresh();
            }
        };
        let back = (step > 0).then(|| {
            let me = me.clone();
            move |window: &mut Window, cx: &mut gpui::App| {
                providers::close_key_form(cx);
                me.update(cx, |f, cx| {
                    f.back();
                    cx.notify();
                });
                window.refresh();
            }
        });
        // The step is one column on the left half, left-aligned inside the half's padding. It starts a fixed share down
        // the window (owner, Nov 19: "onboarding needs a huge fix"), so the dots and Back hold their place from one
        // question to the next; what a pick adds under the buttons hangs below them, so nothing above moves.
        let column = div().w_full().max_w(u(COLUMN_W)).flex().flex_col().child(head_line(self.steps, step, dots_from, back, &t));
        let top = step_top(f32::from(window.viewport_size().height));
        let body = move |column: gpui::Div| div().absolute().left_0().top_0().size_full().px(u(LEFT_PAD)).flex().flex_col().child(div().flex_none().h(gpui::px(top))).child(column);
        let buttons = || div().debug_selector(|| "onb-buttons".into()).relative().mt(u(sp_12)).flex().items_center().gap(u(sp_4));
        match step {
            0 => {
                // J6: one question; a choice is the step's only button, and it moves on to the provider.
                let mut rows = div().w_full().flex().flex_col().rounded(u(CARD_R)).border(hair(0.5)).border_color(t.border_card).overflow_hidden();
                let count = First::ALL.len();
                for (i, choice) in First::ALL.into_iter().enumerate() {
                    if i > 0 {
                        rows = rows.child(div().h(u(DEVICE_ROW_DIVIDER_H)).bg(t.hairline));
                    }
                    let (key, glyph, title, line) = choice.row();
                    let id = ElementId::Name(format!("onb-first-{key}").into());
                    let hs = hover_state(id.clone(), window, cx);
                    let h = hover_mix(&hs, window, cx);
                    let (n, me) = (next.clone(), me.clone());
                    let clear = gpui::hsla(0., 0., 0., 0.);
                    let ring_id = id.clone();
                    rows = rows.child(
                        div()
                            .id(id)
                            .debug_selector(move || format!("onb-first-{key}"))
                            .h(u(FIRST_H))
                            .px(u(sp_8))
                            .flex()
                            .items_center()
                            .gap(u(sp_6))
                            .bg(mix(clear, t.hover, h))
                            .when(i == 0, |d| d.rounded_t(u(CARD_R)))
                            .when(i + 1 == count, |d| d.rounded_b(u(CARD_R)))
                            .cursor_pointer()
                            .map(|d| KeyRing::new(&ring_id, None, window, cx).on(d, CARD_R, u(1.), &t))
                            .on_hover(fade_listener(hs))
                            .on_click(move |_, w, cx| {
                                // The question sliding out under the provider step takes no clicks meant for that step.
                                if me.read(cx).step != 0 {
                                    return;
                                }
                                me.update(cx, |f, _| {
                                    f.first = choice;
                                    let (_, glyph, ..) = choice.row();
                                    f.preview.first(glyph, choice.lands());
                                });
                                n(w, cx)
                            })
                            // Owner, Nov 19 ("very intuitive with the icons and explanations"): the icon on a grey tile,
                            // the choice in 600 and what it means on its own line under it, never cut at the row's end.
                            .child(div().flex_none().w(u(FIRST_TILE)).h(u(FIRST_TILE)).rounded(u(radius::ROW)).bg(t.hover).flex().items_center().justify_center().child(icon(glyph, 18., t.text1)))
                            .child(
                                div().flex_1().min_w_0().child(card::title_detail(
                                    label(title, Role::NAME, t.text1),
                                    // Max, Nov 21 2026: a clip at the 12 px line box cut the g of "agent"; the clip
                                    // reaches past it (INK_OVERHANG), so descenders draw whole.
                                    Some(div().flex().child(nova_kit::typeface::clip_fill(label(line, Role::META, t.text3).debug_selector(move || format!("onb-first-{key}-text"))).debug_selector(move || format!("onb-first-{key}-clip")))),
                                )),
                            )
                            .child(div().flex_none().child(icon("chevron-right", 12., t.text3))),
                    );
                }
                body(
                    column
                        .child(div().mt(u(sp_16)).child(mark(Mark::Lead, 64., &t)))
                        .child(question("What do you want to do first?", "It only picks your first screen; everything stays one tap away.", &t))
                        .child(div().mt(u(sp_12)).child(rows.debug_selector(|| "onb-first".into()))),
                )
            }
            1 => {
                // The person's agent programs (none in scenes, which keep the reference's plain tiles).
                let real = clis::clis(cx).map(|e| {
                    let c = e.read(cx);
                    ((e.entity_id(), c.runs, providers::keys_saved(cx)), c.list.clone(), c.checking && !c.checked, c.installing.clone(), c.checked)
                });
                // The key accounts are read when the check finishes and after a saved key, not on every frame.
                let cache = &mut self.keyed;
                let real = real.map(|(at, list, checking, installing, checked)| {
                    let list = with_keys(list, || match cache {
                        Some((when, k)) if *when == at => k.clone(),
                        _ => cache.insert((at, keyed(cx))).1.clone(),
                    });
                    (list, checking, installing, checked)
                });
                // 556: one program installed and signed in opens the step with its tile picked, the
                // first time the check has a verdict; the person's own pick always wins over this.
                if self.provider.is_none() && !self.offered_ready && real.as_ref().is_some_and(|r| r.3) {
                    self.offered_ready = true;
                    self.provider = ready_tile(&onboarding_providers(&t), real.as_ref().map_or(&[][..], |r| &r.0[..]));
                    self.preview.provider(self.provider);
                }
                // The options: one row each in a hairline card, the provider's mark, its name and what the check found.
                let mut tiles = div().w_full().flex().flex_col().rounded(u(CARD_R)).border(hair(0.5)).border_color(t.border_card).overflow_hidden();
                let count = onboarding_providers(&t).len();
                let short = f32::from(window.viewport_size().height) < SHORT_WINDOW;
                for (i, p) in onboarding_providers(&t).into_iter().enumerate() {
                    if i > 0 {
                        tiles = tiles.child(div().h(u(DEVICE_ROW_DIVIDER_H)).bg(t.hairline));
                    }
                    let status = real.as_ref().map(|(list, checking, ..)| tile_status(&p.name, list, *checking));
                    let id = ElementId::Name(format!("onb-provider-{i}").into());
                    let hs = hover_state(id.clone(), window, cx);
                    let h = hover_mix(&hs, window, cx);
                    let selected = self.provider == Some(i);
                    // Picked, the tile settles back down as its outline darkens, over the hover's 150 ms.
                    let on = selected as u8 as f32;
                    let sel = window.use_keyed_state(ElementId::NamedInteger("onb-pick".into(), i as u64), cx, |_, _| Tween::new(on));
                    let d = nova_kit::motion::fade(nova_kit::motion::ease::HOVER.dur, cx.reduce_motion());
                    let (s, moving) = sel.update(cx, |tw, _| {
                        if tw.target() != on {
                            tw.to(on, d, nova_kit::motion::ease::HOVER.curve);
                        }
                        (tw.value(), tw.active())
                    });
                    if moving {
                        window.request_animation_frame();
                    }
                    // Under the pointer the mark lifts; picked, it settles as the check fades in.
                    let lift = tile_lift(h, s, cx.reduce_motion());
                    let me = me.clone();
                    let ring_id = id.clone();
                    let clear = gpui::hsla(0., 0., 0., 0.);
                    tiles = tiles.child(
                        div()
                            .id(id)
                            .debug_selector(move || format!("onb-provider-row-{i}"))
                            .relative()
                            .h(u(if short { OPTION_SHORT_H } else { OPTION_H }))
                            .px(u(sp_6))
                            .flex()
                            .items_center()
                            .gap(u(sp_5))
                            .bg(mix(clear, t.hover, h))
                            // The card clips square: the end rows round their own outer corners under its border.
                            .when(i == 0, |d| d.rounded_t(u(CARD_R)))
                            .when(i + 1 == count, |d| d.rounded_b(u(CARD_R)))
                            .cursor_pointer()
                            .map(|d| KeyRing::new(&ring_id, None, window, cx).on(d, CARD_R, u(1.), &t))
                            .on_hover(fade_listener(hs))
                            .on_click(move |_, w, cx| {
                                me.update(cx, |f, cx| {
                                    f.pick(i);
                                    cx.notify();
                                });
                                w.refresh();
                            })
                            .child(div().flex_none().relative().top(u(-lift)).child(lead(&p.lead, OPTION_MARK, t.text1, &t)))
                            // What the name runs, in one line under it, as the first question's rows explain theirs.
                            .child(div().flex_none().child(card::title_detail(
                                label(p.name.clone(), Role::NAME, t.text1),
                                (!short).then(|| label(provider_line(&p.name), Role::META, t.text3).debug_selector(move || format!("onb-provider-line-{i}"))),
                            )))
                            .child({
                                // One line inside a 12 px padding: a long address is cut in the middle (778).
                                let row = div().flex_1().min_w_0().h(u(TILE_META_H)).px(u(TILE_META_PAD_X)).flex().items_center().justify_end();
                                match status {
                                    Some(s) => {
                                        // The clip reaches past the 12 px line box (INK_OVERHANG): descenders draw whole.
                                        let o = nova_kit::typeface::INK_OVERHANG;
                                        let line = label(s, Role::META, t.text3).flex_shrink(1.).min_w_0().whitespace_nowrap().text_ellipsis_middle();
                                        let clip = div().min_w_0().flex_shrink(1.).flex().items_center().py(u(o)).my(u(-o)).overflow_hidden().child(line.debug_selector(move || format!("onb-status-{i}")));
                                        row.debug_selector(move || format!("onb-status-row-{i}")).child(clip)
                                    }
                                    None => row,
                                }
                            })
                            .child(div().flex_none().w(u(sp_8)).opacity(s).child(icon("check", 14., t.text1))),
                    );
                }
                // Continue only once a provider is picked; on a ready one it makes the first Pilot
                // there and opens its DM (526). Skip moves on without one: the composer then says what is missing and offers
                // Connect a provider, so a first send cannot dead-end (312). Try a demo is the
                // zero-vendor path (435): onboarding ends on the demo thread, where a send is
                // answered on fixture data.
                let skip = next.clone();
                let go_first = {
                    let (actions, me) = (self.actions.clone(), me.clone());
                    move |name: &str, w: &mut Window, cx: &mut gpui::App| match nova_data::api(cx) {
                        // The fold has started: the Pilot is made, a second click makes nothing.
                        Some(_) if me.read(cx).preview.finishing() => {}
                        Some(api) => match first_pilot(&api, name) {
                            Ok(id) => match pilot_name(&api, &id) {
                                Some(made) => me.update(cx, |f, cx| f.fold_into(id, made, SharedString::from(name.to_string()), w, cx)),
                                // A Pilot the store cannot name back is still opened, without the preview's row.
                                None => {
                                    let first = me.read(cx).first;
                                    (actions.run)(Act::FinishOnboarding, w, cx);
                                    (actions.run)(Act::Go(first.route(Some(&id))), w, cx);
                                }
                            },
                            Err(e) => me.update(cx, |f, cx| {
                                f.failed = Some(e);
                                cx.notify();
                            }),
                        },
                        // Sample data (scenes) has no store to make a Pilot in.
                        None => finish_at(&me, &actions, w, cx),
                    }
                };
                let try_demo = {
                    let (actions, me) = (self.actions.clone(), me.clone());
                    move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut gpui::App| {
                        if me.read(cx).preview.finishing() {
                            return;
                        }
                        (actions.run)(Act::FinishOnboarding, w, cx);
                        (actions.run)(Act::Go(nova_shell::Route::Dm(crate::chat::demo::KEY.into())), w, cx);
                    }
                };
                let picked = self.provider.map(|i| onboarding_providers(&t).get(i).map(|p| p.name.to_string()).unwrap_or_default());
                let cli = picked.as_ref().and_then(|name| tile_cli(name, real.as_ref().map_or(&[][..], |r| &r.0[..]))).cloned();
                let installing = cli.as_ref().is_some_and(|c| real.as_ref().is_some_and(|r| r.2.contains(&c.kind)));
                let action = next_action(cli.as_ref());
                // #769: Settings' key door for a picked program that is not signed in, under the buttons (it hangs below
                // them, so nothing above moves); the open form is as wide as the options.
                let key_door = cli.as_ref().filter(|c| needs_key(c)).map(|c| match providers::api_key_form(&c.kind, cx) {
                    Some(form) => form.w_full().debug_selector(|| "onb-key-form".into()).into_any_element(),
                    None => div().flex().child(providers::api_key_link(&c.kind, cx).debug_selector(|| "onb-key".into())).into_any_element(),
                });
                let page = cli.as_ref().and_then(|c| clis::install_page(&c.kind));
                // The reason line a blocked pick draws (264); nothing on a path that can move on.
                let reason = match (&picked, action) {
                    (Some(n), Next::Manual) => Some(blocked_reason(n, page)),
                    _ => self.failed.clone(),
                };
                // The button walks the path to a working chat (236): Install puts on a missing
                // program Sequence knows, then a signed-out one's own sign-in (ux-09), then on.
                // A program Sequence cannot put on this computer opens the vendor's own install
                // page instead — the step stays up, never a dead chat behind it (264). One ink
                // button whatever it says; dimmed while nothing can move on.
                type Go = Option<Box<dyn Fn(&mut Window, &mut gpui::App)>>;
                let (text, external, go): (SharedString, bool, Go) = match picked {
                    Some(name) => match (action, installing) {
                        (Next::Install, true) => ("Installing".into(), false, None),
                        (Next::Install, false) => ("Install".into(), false, Some(Box::new(move |_, cx| {
                            if let Some(c) = cli.clone() {
                                clis::install_and_check(c, cx);
                            }
                        }))),
                        (Next::SignIn, _) => ("Sign in".into(), false, Some(Box::new(move |_, cx| {
                            if let Some(c) = cli.clone() {
                                clis::connect(c, cx);
                            }
                        }))),
                        (Next::Manual, _) => match page {
                            Some(url) => (format!("Get {name}").into(), true, Some(Box::new(move |_, cx| cx.open_url(url)))),
                            None => ("Continue".into(), false, None),
                        },
                        _ => ("Continue".into(), false, Some(Box::new(move |w, cx| go_first(&name, w, cx)))),
                    },
                    None => ("Continue".into(), false, None),
                };
                let live = go.is_some();
                let cont = ink("onb-continue", text).when(external, |b| b.icon("external")).when_some(go, |b, f| b.on_click(move |_, w, cx| f(w, cx)));
                let below = match (reason, key_door) {
                    (Some(r), _) => Some(label(r, Role::SECONDARY, t.text3).debug_selector(|| "onb-blocked".into()).into_any_element()),
                    (None, door) => door,
                };
                body(
                    column
                        .child(question("Pick a provider", "Your first Pilot runs on it, on your own plan.", &t))
                        .child(div().mt(u(sp_12)).child(tiles.debug_selector(|| "onb-tiles".into())))
                        .child(
                            buttons()
                                .child(nova_kit::controls::card::decision_row_named(
                                    "onb-answers",
                                    [
                                        ("onb-go".to_string(), if live { cont } else { cont.disabled() }),
                                        ("onb-demo".to_string(), nova_kit::controls::card::quiet("onb-demo-go", "Try a demo").on_click(try_demo)),
                                        ("onb-skip".to_string(), nova_kit::controls::card::quiet("onb-skip", "Skip").on_click(move |_, w, cx| skip(w, cx))),
                                    ],
                                ))
                                .when_some(below, |d, el| d.child(div().absolute().left_0().w_full().top(gpui::relative(1.)).pt(u(sp_6)).child(el))),
                        ),
                )
            }
            _ => {
                let mut card = div().w_full().rounded(u(CARD_R)).border(hair(0.5)).border_color(t.border_card).pt(u(sp_2)).pb(u(sp_1)).flex().flex_col();
                let last = self.devices.len().saturating_sub(1);
                for (i, d) in self.devices.clone().into_iter().enumerate() {
                    // State colour only as the status mark's dot (UI-RULES 1), never coloured words.
                    let sid = format!("onb-device-{i}");
                    let status = match d.state {
                        DeviceState::Ready => StatusMark::ok(sid, "Ready"),
                        DeviceState::NeedsTailscale => StatusMark::warn(sid, "Needs Tailscale"),
                        DeviceState::Pair => StatusMark::neutral(sid, "Scan to pair"),
                    };
                    let right: gpui::AnyElement = match d.state {
                        DeviceState::Ready => div().pr(u(sp_3)).child(icon("check", 14., t.text1)).into_any_element(),
                        DeviceState::NeedsTailscale => {
                            let name = d.name.clone();
                            Button::new("onb-connect", ButtonKind::Quiet)
                                .label("Connect")
                                .pill()
                                .on_click(move |_, _, cx| {
                                    let n = name.clone();
                                    overlays::toast(
                                        Toast::error(format!("{n} is offline")).action("Retry", Some("refresh"), |_, _| {}),
                                        cx,
                                    );
                                })
                                .into_any_element()
                        }
                        DeviceState::Pair => {
                            let slot = self.qr.clone();
                            div()
                                .relative()
                                .child(Button::new("onb-qr", ButtonKind::Quiet).label("Show QR").pill().on_click(move |_, w, cx| {
                                    if let Some(anchor) = slot.rect(cx) {
                                        overlays::open(
                                            Overlay::popover("pair-qr", anchor, Placement::new(nova_kit::overlays::Side::Bottom, Align::End), |_, cx| qr_block(cx).into_any_element()),
                                            w,
                                            cx,
                                        );
                                    }
                                }))
                                .child(self.qr.probe())
                                .into_any_element()
                        }
                    };
                    card = card.child(
                        div()
                            .relative()
                            .h(u(DEVICE_ROW_H))
                            .child(div().absolute().left(u(23.5)).top_0().h_full().flex().items_center().child(glyph(d.glyph, 18., t.text2)))
                            .child(div().absolute().left(u(54.5)).top(u(17.)).h(u(DEVICE_NAME_H)).flex().items_center().child(label(d.name.clone(), Role::BODY, t.text1)))
                            // The status sits the card's one gap under the name: the name's 14 px line ends at 34, and
                            // a 13 px line is centred 3.5 down its 20 px box (#571).
                            .child(div().absolute().left(u(54.5)).top(u(30.5 + nova_kit::controls::card::DETAIL_GAP)).h(u(DEVICE_STATUS_H)).flex().items_center().child(status))
                            .child(div().absolute().right(u(22.)).top_0().h_full().flex().items_center().child(right)),
                    );
                    if i < last {
                        card = card.child(div().h(u(DEVICE_ROW_DIVIDER_H)).mx(u(sp_16)).bg(t.hairline));
                    }
                }
                let done = next.clone();
                body(
                    column
                        .child(question("Where should work run?", "Your Pilots work on the devices you connect.", &t))
                        .child(div().mt(u(sp_12)).child(card))
                        .child(buttons().child(nova_kit::controls::card::decision_row_named("onb-done-row", [("onb-done".to_string(), ink("onb-done", "Done").on_click(move |_, w, cx| done(w, cx)))]))),
                )
            }
        }
    }
}

/// The agent programs the onboarding interaction scenes draw (`i-onboarding-install`,
/// `i-onboarding-signin`, `i-onboarding-blocked`, `i-onboarding-ready`, `i-onboarding-key`, `i-onboarding-key-error`): a fixed list, so a render
/// never reads this computer's PATH.
pub fn scene_clis(id: &str) -> Vec<clis::Cli> {
    use clis::{Cli, Install, SignIn};
    let s = |a: &str| a.to_string();
    let winget = |id: &'static str| Some(Install::Command { argv: vec![s("winget"), s("install"), s("--id"), s(id)], method: "winget" });
    let cli = |kind: &'static str, name: &'static str, path: Option<&str>, sign_in: SignIn, install: Option<Install>| Cli {
        kind: s(kind), name: name.into(), path: path.map(std::path::PathBuf::from), version: None, sign_in, account: None, env: Vec::new(), cwd: None, install,
    };
    let mut list = vec![
        cli("cursor", "Cursor", None, SignIn::Unknown, None),
        cli("claude", "Claude Code", None, SignIn::Unknown, winget("Anthropic.ClaudeCode")),
        cli("codex", "Codex", None, SignIn::Unknown, winget("OpenAI.Codex")),
        cli("gemini", "Gemini CLI", None, SignIn::Unknown, None),
        cli("grok", "Grok Build", None, SignIn::Unknown, None),
    ];
    if matches!(id, "i-onboarding-signin" | "i-onboarding-key" | "i-onboarding-key-error" | "i-onboarding-key-typed") {
        // The step after the install ran: the program is on the computer, signed out.
        list[1] = cli("claude", "Claude Code", Some("claude"), SignIn::SignedOut, None);
    }
    if id == "i-onboarding-ready" {
        // 556: the one program installed and signed in — the step picks its tile itself.
        list[1] = Cli { account: Some(s("work@example.com")), ..cli("claude", "Claude Code", Some("claude"), SignIn::SignedIn, None) };
    }
    list
}

/// A pairing code drawn as a QR-like block (COMPONENTS E "QR block", 80). Fixture pattern until
/// the shell serves `peer_device_code`.
fn qr_block(cx: &gpui::App) -> gpui::Div {
    let t = cx.theme();
    let n = 21;
    let cell = 80.0 / n as f32;
    let mut grid = div().relative().size(u(80.));
    for y in 0..n {
        for x in 0..n {
            let finder = |cx0: i32, cy0: i32| {
                let (dx, dy) = (x as i32 - cx0, y as i32 - cy0);
                (0..7).contains(&dx) && (0..7).contains(&dy) && (dx == 0 || dx == 6 || dy == 0 || dy == 6 || ((2..5).contains(&dx) && (2..5).contains(&dy)))
            };
            let in_finder_zone = |cx0: i32, cy0: i32| (cx0..cx0 + 8).contains(&(x as i32)) && (cy0..cy0 + 8).contains(&(y as i32));
            let on = if in_finder_zone(0, 0) || in_finder_zone(n as i32 - 7, 0) || in_finder_zone(0, n as i32 - 7) {
                finder(0, 0) || finder(n as i32 - 7, 0) || finder(0, n as i32 - 7)
            } else {
                (x * 7 + y * 13 + x * y) % 3 == 0
            };
            if on {
                grid = grid.child(div().absolute().left(u(x as f32 * cell)).top(u(y as f32 * cell)).size(u(cell)).bg(t.text1));
            }
        }
    }
    div().p(u(ONB_TILE_GRID_PAD)).child(grid)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::rc::Rc;

    fn actions() -> Actions {
        Actions { mac: true, run: Rc::new(|_, _, _| {}) }
    }

    #[test]
    fn steps_slide_into_each_other_as_the_dots_stretch_across() {
        use nova_kit::motion::set_virtual_now;
        let t0 = std::time::Instant::now();
        set_virtual_now(Some(t0));
        let mut f = Flow::new(0, actions());
        assert!(f.leaving.is_none(), "the first step has nothing to slide from");
        f.advance();
        let (was, tr) = f.leaving.expect("Start slides to the provider step");
        assert_eq!((was, f.step), (0, 1));
        set_virtual_now(Some(t0 + std::time::Duration::from_millis(110)));
        let p = tr.progress();
        assert!(p > 0.5 && p < 1.0 && tr.active(), "{p}");
        assert_eq!(dot_on(1, 1, Some((0, p))), p, "the new pill stretches out");
        assert_eq!(dot_on(0, 1, Some((0, p))), 1.0 - p, "as the old one shrinks back to a dot");
        assert_eq!((dot_on(2, 1, Some((0, p))), dot_on(1, 1, None)), (0.0, 1.0));
        set_virtual_now(Some(t0 + std::time::Duration::from_millis(230)));
        assert!(!tr.active(), "and rests after 220 ms");
        set_virtual_now(None);
    }

    #[test]
    fn tiles_lift_under_the_pointer_and_settle_when_picked() {
        assert_eq!(tile_lift(0.0, 0.0, false), 0.0);
        assert_eq!(tile_lift(1.0, 0.0, false), LIFT);
        assert_eq!(tile_lift(1.0, 1.0, false), 0.0, "a picked tile sits down");
        assert!(tile_lift(1.0, 0.5, false) > 0.0 && tile_lift(1.0, 0.5, false) < LIFT, "and settles, not drops");
        assert_eq!(tile_lift(1.0, 0.0, true), 0.0, "reduced motion: no lift");
    }

    #[test]
    fn three_steps_then_done() {
        let mut f = Flow::new(0, actions());
        assert!(f.advance());
        assert!(f.advance());
        assert_eq!(f.step, 2);
        assert!(!f.advance(), "Done ends the flow");
        assert_eq!(Flow::new(9, actions()).step, 2, "a scene asking past the end gets the last step");
    }

    #[test]
    fn picking_a_provider_toggles() {
        let mut f = Flow::new(1, actions());
        f.pick(1);
        assert_eq!(f.provider, Some(1));
        f.pick(2);
        assert_eq!(f.provider, Some(2));
        f.pick(2);
        assert_eq!(f.provider, None);
        assert_eq!(f.devices[0].name, "This Mac");
        assert_eq!(Flow::new(2, Actions { mac: false, ..actions() }).devices[0].name, "This PC");
        assert_eq!(f.devices.len(), 1, "only devices the app knows: no fixture Mac mini or phone");
        let names: Vec<String> = onboarding_providers(&nova_kit::Theme::light()).iter().map(|p| p.name.to_string()).collect();
        // Review 12: Google's models are offered through Antigravity, its one entry.
        assert!(names.contains(&"Antigravity".to_string()) && !names.contains(&"Google".to_string()), "Google is offered as Antigravity: {names:?}");
    }

    #[test]
    fn every_provider_tile_can_start_a_chat() {
        // 556: a tile that ends in the turn's refusal is never drawn (providers-and-connectors 2
        // P1); this was red while Cursor and xAI were tiles.
        for p in onboarding_providers(&nova_kit::Theme::light()) {
            let kind = nova_kit::catalog::Provider::parse(p.name.as_ref())
                .map(clis::kind_of)
                .unwrap_or_default();
            assert!(
                nova_data::seq_shell::chat_runnable(kind),
                "{} ({kind}) cannot run a chat, so it must not be a tile",
                p.name
            );
        }
    }

    #[test]
    fn only_exactly_one_signed_in_program_picks_a_tile() {
        let tiles = onboarding_providers(&nova_kit::Theme::light());
        let cli = |kind: &str, installed: bool, sign_in: clis::SignIn| clis::Cli {
            kind: kind.into(),
            name: kind.into(),
            path: installed.then(|| std::path::PathBuf::from("/x/cli")),
            version: None,
            sign_in,
            account: None,
            env: Vec::new(),
            cwd: None,
            install: None,
        };
        use clis::SignIn as S;
        let claude = tiles.iter().position(|p| p.name.as_ref() == "Anthropic").expect("an Anthropic tile");
        assert_eq!(ready_tile(&tiles, &[cli("claude", true, S::SignedIn)]), Some(claude));
        assert_eq!(ready_tile(&tiles, &[cli("claude", true, S::SignedOut)]), None, "signed out is not ready");
        assert_eq!(ready_tile(&tiles, &[cli("claude", false, S::SignedIn)]), None, "not installed is not ready");
        assert_eq!(ready_tile(&tiles, &[]), None);
        assert_eq!(
            ready_tile(&tiles, &[cli("claude", true, S::SignedIn), cli("codex", true, S::SignedIn)]),
            None,
            "two ready programs: the person chooses"
        );
    }

    fn cli(installed: bool, install: Option<clis::Install>, sign_in: clis::SignIn) -> clis::Cli {
        clis::Cli {
            kind: "claude".into(),
            name: "Claude Code".into(),
            path: installed.then(|| std::path::PathBuf::from("/x/claude")),
            version: None,
            sign_in,
            account: None,
            env: Vec::new(),
            cwd: None,
            install,
        }
    }

    #[test]
    fn the_primary_button_guides_a_fresh_computer_to_a_working_chat() {
        // Ticket 236: a missing program that Sequence can put on itself is Install; an installed
        // signed-out one is its own sign-in; a ready one moves on.
        let inst = Some(clis::Install::Command { argv: vec!["winget".into(), "install".into()], method: "winget" });
        assert_eq!(next_action(Some(&cli(false, inst, clis::SignIn::Unknown))), Next::Install);
        assert_eq!(next_action(Some(&cli(true, None, clis::SignIn::SignedOut))), Next::SignIn);
        assert_eq!(next_action(Some(&cli(true, None, clis::SignIn::SignedIn))), Next::Go);
        assert_eq!(next_action(Some(&cli(true, None, clis::SignIn::Unknown))), Next::Go, "installed, status unknown: move on");
        // 264: a missing program Sequence cannot install is the vendor's own path, never a step on.
        assert_eq!(next_action(Some(&cli(false, None, clis::SignIn::Unknown))), Next::Manual);
        assert_eq!(next_action(None), Next::Go, "scenes with no check move on");
    }

    #[test]
    fn a_blocked_tile_says_why_and_the_way_on() {
        // 264: the reason is one plain line with the next best action.
        let r = blocked_reason("Cursor", Some("https://cursor.com/docs/cli/installation"));
        assert!(r.contains("Cursor cannot be installed from here"), "{r}");
        assert!(r.contains("install page"), "{r}");
        let r = blocked_reason("xAI", None);
        assert!(r.contains("pick another"), "{r}");
    }

    #[test]
    fn every_onboarding_button_is_a_pill() {
        // 345 (owner, Nov 8): Sign in, Skip, Continue, Install, Done and the rest are pills through the shared Button, no
        // one-off styling. Since UI-RULES 4 they are one ink primary per step (`ink`, a pill by construction) and ghost
        // or outline pills (`Button::new` with the text or quiet kind).
        let code = include_str!("onboarding.rs").split("#[cfg(test)]\npub(crate) mod tests").next().unwrap();
        // Nov 26 2026 (Max): Try a demo and Skip are the decision row's quiet pills (`card::quiet`, a pill by construction).
        let (inks, quiets, others) = (code.matches("ink(\"onb-").count(), code.matches("card::quiet(\"onb-").count(), code.matches("Button::new(\"onb-").count());
        let pills = code.matches(".pill()").count() + inks + quiets;
        assert_eq!(inks + quiets + others, pills, "every onboarding button is a pill through the shared Button");
        assert_eq!(quiets, 2, "Try a demo and Skip");
        assert!(inks + quiets + others >= 7, "the steps' buttons: Back, Continue, Try a demo, Skip, Connect, Show QR, Done");
    }

    #[test]
    fn the_live_flow_is_two_steps_until_there_is_another_device() {
        // Ticket 236: a fresh install reaches a first sendable chat in two steps. The devices step
        // asks a question that has one answer while this computer is the only place work can run,
        // so the live flow skips it; scenes keep the reference's three.
        let mut f = Flow::app(actions());
        assert_eq!(f.steps, 2, "only This Mac can run work: welcome, provider, done");
        assert!(f.advance());
        assert_eq!(f.step, 1);
        assert!(!f.advance(), "the provider step finishes the flow");
        let mut three = Flow::new(0, actions());
        assert_eq!(three.steps, 3, "scenes keep the reference's three steps");
        assert!(three.advance() && three.advance() && !three.advance());
    }

    /// 435: the provider step's Try a demo is the zero-vendor path — onboarding ends on the demo
    /// thread, where a send is answered on fixture data.
    #[gpui::test]
    fn try_a_demo_leaves_onboarding_on_the_demo_thread(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::init);
        let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::NewThread, nova_shell::Chrome::Mac));
        cx.update(|window, cx| {
            let acts = crate::pages::foundations::actions(nova.downgrade(), nova_shell::Chrome::Mac);
            (acts.run)(Act::Onboarding, window, cx);
        });
        cx.update(|_, cx| {
            let flow = nova.read(cx).onboarding.clone().expect("onboarding opened");
            flow.update(cx, |f, _| f.step = 1);
        });
        cx.run_until_parked();
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let b = cx.debug_bounds("onb-demo").expect("Try a demo is drawn on the provider step");
        cx.simulate_click(b.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        nova.read_with(cx, |n, _| {
            assert!(n.onboarding.is_none(), "the demo finishes onboarding");
            assert_eq!(n.route, nova_shell::Route::Dm("demo".into()));
        });
    }

    /// Speed lane audit: the sky plate (6 to 14 MB with its texture) is held while onboarding draws and let go when it
    /// ends, not kept until relaunch.
    #[gpui::test]
    fn the_sky_plate_is_gone_after_onboarding(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::init);
        let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::NewThread, nova_shell::Chrome::Mac));
        cx.update(|window, cx| {
            let acts = crate::pages::foundations::actions(nova.downgrade(), nova_shell::Chrome::Mac);
            (acts.run)(Act::Onboarding, window, cx);
        });
        cx.update(|_, cx| nova.read(cx).onboarding.clone().expect("onboarding opened").update(cx, |f, _| f.step = 1));
        cx.run_until_parked();
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        assert!(preview::held(), "onboarding draws on the plate");
        let b = cx.debug_bounds("onb-demo").expect("Try a demo");
        cx.simulate_click(b.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        for _ in 0..2 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        assert!(nova.read_with(cx, |n, _| n.onboarding.is_none()), "onboarding ended");
        assert!(!preview::held(), "the plate went with it");
    }

    /// 526: the provider step on a temp store with Claude Code ready, its tile picked, drawn.
    fn provider_step<'a>(cx: &'a mut gpui::TestAppContext, tag: &str) -> (std::sync::Arc<nova_data::Api>, gpui::Entity<crate::Nova>, &'a mut gpui::VisualTestContext) {
        provider_step_at(cx, tag, Some(0))
    }

    /// `pick` is the tile clicked before the draw; `None` leaves the step's own ready pick to act
    /// (556).
    fn provider_step_at<'a>(cx: &'a mut gpui::TestAppContext, tag: &str, pick: Option<usize>) -> (std::sync::Arc<nova_data::Api>, gpui::Entity<crate::Nova>, &'a mut gpui::VisualTestContext) {
        provider_step_with(cx, tag, pick, vec![cli(true, None, clis::SignIn::SignedIn)])
    }

    /// [`provider_step_at`] with the agent programs the check reports.
    fn provider_step_with<'a>(cx: &'a mut gpui::TestAppContext, tag: &str, pick: Option<usize>, list: Vec<clis::Cli>) -> (std::sync::Arc<nova_data::Api>, gpui::Entity<crate::Nova>, &'a mut gpui::VisualTestContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp(tag);
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(booted, cx);
            clis::set(cx, list);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::NewThread, nova_shell::Chrome::Win));
        cx.update(|window, cx| {
            let acts = crate::pages::foundations::actions(nova.downgrade(), nova_shell::Chrome::Win);
            (acts.run)(Act::Onboarding, window, cx);
            let flow = nova.read(cx).onboarding.clone().expect("onboarding opened");
            flow.update(cx, |f, _| {
                f.step = 1;
                if let Some(i) = pick {
                    f.pick(i);
                }
            });
        });
        cx.run_until_parked();
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        (api, nova, cx)
    }

    /// UI-RULES 8: Continue folds the preview into the first screen before onboarding ends on the DM; the test clock
    /// steps past the fold.
    fn past_the_fold(cx: &mut gpui::VisualTestContext) {
        cx.run_until_parked();
        cx.executor().advance_clock(preview::MORPH.dur + std::time::Duration::from_millis(50));
        cx.run_until_parked();
    }

    fn mates(api: &nova_data::Api) -> Vec<nova_data::sequence_core::teammates::Teammate> {
        api.store.lock().unwrap().teammates().unwrap()
    }

    /// J6: each first choice lands on its own screen; a Pilot choice with no Pilot made keeps the old landing.
    #[test]
    fn the_first_choice_picks_the_landing() {
        use nova_shell::Route;
        assert_eq!(First::Code.route(Some("c1")), Route::NewThread);
        assert_eq!(First::Team.route(None), Route::Page("team".into()));
        assert_eq!(First::Pilot.route(Some("c1")), Route::Dm("c1".into()));
        assert_eq!(First::Pilot.route(None), Route::NewThread);
        assert_eq!(First::default(), First::Pilot, "the flow's old ending stays the default");
        let keys: Vec<&str> = First::ALL.iter().map(|f| f.row().0).collect();
        assert_eq!(keys, ["code", "pilot", "team"]);
    }

    /// J6: the three journeys through the real app: the question on a fresh store, a choice, the provider's Continue
    /// (one Pilot made in every journey), and onboarding ends on the choice's screen.
    #[gpui::test]
    fn each_journey_ends_on_its_first_screen(cx: &mut gpui::TestAppContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("onb-j6-journeys");
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(booted, cx);
            clis::set(cx, vec![cli(true, None, clis::SignIn::SignedIn)]);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Win));
        for (key, want) in [("code", First::Code), ("pilot", First::Pilot), ("team", First::Team)] {
            cx.update(|window, cx| {
                let acts = crate::pages::foundations::actions(nova.downgrade(), nova_shell::Chrome::Win);
                (acts.run)(Act::Go(nova_shell::Route::Home), window, cx);
                (acts.run)(Act::Onboarding, window, cx);
            });
            redraw(cx);
            assert!(cx.debug_bounds("onb-first").is_some(), "{key}: the flow opens on the question");
            click(cx, &format!("onb-first-{key}"));
            redraw(cx);
            nova.read_with(cx, |n, cx| {
                let f = n.onboarding.clone().expect("still onboarding").read(cx);
                assert_eq!((f.step, f.first), (1, want), "{key}: the choice is kept and the provider step opens");
            });
            let before: Vec<String> = mates(&api).into_iter().map(|t| t.id).collect();
            click(cx, "onb-go");
            past_the_fold(cx);
            let new: Vec<String> = mates(&api).into_iter().map(|t| t.id).filter(|id| !before.contains(id)).collect();
            assert_eq!(new.len(), 1, "{key}: Continue made one Pilot");
            let id = new[0].clone();
            nova.read_with(cx, |n, _| {
                assert!(n.onboarding.is_none(), "{key}: onboarding ended");
                // A9: the Team "first screen" is the Customize sheet's Team tab now — the route stays Home.
                let want_route = if want == First::Team { nova_shell::Route::Home } else { want.route(Some(&id)) };
                assert_eq!(n.route, want_route, "{key}: on its first screen");
            });
            if want == First::Team {
                assert!(cx.debug_bounds("customize-sheet").is_some() && cx.debug_bounds("team-members").is_some(), "{key}: the Customize sheet opens on Team");
                cx.update(|w, cx| nova_kit::overlays::close(w, cx));
                redraw(cx);
            }
        }
    }

    /// 526: Continue on a ready provider makes exactly one Pilot on that provider and opens its DM.
    #[gpui::test]
    fn continue_makes_the_first_pilot_and_opens_its_dm(cx: &mut gpui::TestAppContext) {
        let (api, nova, cx) = provider_step(cx, "onb-526-continue");
        assert!(mates(&api).is_empty(), "a fresh store has no Pilot");
        let b = cx.debug_bounds("onb-go").expect("Continue is drawn");
        cx.simulate_click(b.center(), gpui::Modifiers::none());
        past_the_fold(cx);
        let made = mates(&api);
        assert_eq!(made.len(), 1, "exactly one Pilot: {:?}", made.iter().map(|t| &t.name).collect::<Vec<_>>());
        assert_eq!(made[0].agent, "claude", "it runs on the picked provider");
        assert_eq!(made[0].model.as_deref(), Some("sonnet"), "the Lead preset's own model stays attached");
        assert!(!made[0].name.is_empty());
        nova.read_with(cx, |n, _| {
            assert!(n.onboarding.is_none(), "Continue finishes onboarding");
            assert_eq!(n.route, nova_shell::Route::Dm(made[0].id.clone().into()), "and opens that Pilot's DM");
        });
    }

    /// 556: exactly one program installed and signed in means its tile is already picked when the
    /// step opens — the only click left is Continue.
    #[gpui::test]
    fn the_ready_tile_is_picked_and_continue_is_already_live(cx: &mut gpui::TestAppContext) {
        let (api, nova, cx) = provider_step_at(cx, "onb-556-ready", None);
        let want = onboarding_providers(&nova_kit::Theme::light()).iter().position(|p| p.name.as_ref() == "Anthropic").expect("an Anthropic tile");
        let picked = nova.read_with(cx, |n, cx| n.onboarding.clone().unwrap().read(cx).provider);
        assert_eq!(picked, Some(want), "the signed-in tile comes in picked, no click");
        let b = cx.debug_bounds("onb-go").expect("Continue is drawn");
        cx.simulate_click(b.center(), gpui::Modifiers::none());
        past_the_fold(cx);
        let made = mates(&api);
        assert_eq!(made.len(), 1, "Continue was live without a tile click");
        assert_eq!(made[0].agent, "claude", "the Pilot runs on the ready provider");
        nova.read_with(cx, |n, _| {
            assert!(n.onboarding.is_none());
            assert_eq!(n.route, nova_shell::Route::Dm(made[0].id.clone().into()));
        });
    }

    /// 526: Skip makes no Pilot and still lands where it did (New thread).
    #[gpui::test]
    fn skip_makes_no_pilot(cx: &mut gpui::TestAppContext) {
        let (api, nova, cx) = provider_step(cx, "onb-526-skip");
        let b = cx.debug_bounds("onb-skip").expect("Skip is drawn");
        cx.simulate_click(b.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert!(mates(&api).is_empty(), "Skip makes no Pilot");
        nova.read_with(cx, |n, _| {
            assert!(n.onboarding.is_none());
            assert_eq!(n.route, nova_shell::Route::NewThread);
        });
    }

    /// 526: a provider Sequence cannot run makes nothing and says so; the pick is no longer written to a setting
    /// nothing reads.
    #[gpui::test]
    fn a_failed_first_pilot_says_so_and_makes_nothing(cx: &mut gpui::TestAppContext) {
        let (api, _nova, _cx) = provider_step(cx, "onb-526-fail");
        let e = first_pilot(&api, "Nothing").unwrap_err();
        assert!(e.contains("Nothing cannot run here yet"), "{e}");
        assert!(mates(&api).is_empty());
        let code = include_str!("onboarding.rs").split("#[cfg(test)]\npub(crate) mod tests").next().unwrap();
        assert!(!code.contains(concat!("onboarding", ".provider")), "the pick is not saved to an unread setting");
    }

    /// 526: clicks Continue and checks the refusal: the step stays up, the reason line is drawn and says `want`, no
    /// Pilot exists and no DM opened.
    fn continue_is_refused(api: &nova_data::Api, nova: &gpui::Entity<crate::Nova>, cx: &mut gpui::VisualTestContext, want: &str) {
        let b = cx.debug_bounds("onb-go").expect("Continue is drawn");
        cx.simulate_click(b.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(mates(api).is_empty(), "no Pilot is made");
        let failed = nova.read_with(cx, |n, cx| {
            assert_eq!(n.route, nova_shell::Route::NewThread, "no DM opened");
            let flow = n.onboarding.clone().expect("the step stays up");
            let f = flow.read(cx);
            assert_eq!(f.step, 1, "still on the provider step");
            f.failed.clone()
        });
        let failed = failed.expect("the step says why");
        assert!(failed.contains(want), "{failed}");
        assert!(cx.debug_bounds("onb-blocked").is_some(), "the reason line is drawn");
    }

    /// 526: a pick no agent can run (a stale tile index after the list changed) is refused through the click.
    #[gpui::test]
    fn continue_with_no_agent_for_the_pick_makes_nothing(cx: &mut gpui::TestAppContext) {
        let (api, nova, cx) = provider_step(cx, "onb-526-no-agent");
        cx.update(|_, cx| {
            let flow = nova.read(cx).onboarding.clone().unwrap();
            flow.update(cx, |f, _| f.provider = Some(99));
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        continue_is_refused(&api, &nova, cx, "cannot run here yet");
    }

    /// 526: a hire the store refuses (a trigger aborts every new teammate) is refused through the click.
    #[gpui::test]
    fn continue_with_a_failing_hire_makes_nothing(cx: &mut gpui::TestAppContext) {
        let (api, nova, cx) = provider_step(cx, "onb-526-hire-fails");
        let path = api.store.lock().unwrap().db_path().expect("a file store");
        rusqlite::Connection::open(path)
            .unwrap()
            .execute_batch("CREATE TRIGGER no_hire BEFORE INSERT ON teammates BEGIN SELECT RAISE(ABORT, 'the disk is full'); END;")
            .unwrap();
        continue_is_refused(&api, &nova, cx, "Could not make your Pilot");
    }

    #[test]
    fn a_key_account_makes_an_installed_signed_out_program_ready() {
        use clis::SignIn as S;
        let key = |kind: &str| vec![kind.to_string()];
        let cursor = clis::Cli { kind: "cursor".into(), ..cli(true, None, S::SignedOut) };
        assert!(needs_key(&cli(true, None, S::SignedOut)) && needs_key(&cli(true, None, S::Unknown)), "installed, not signed in: the door");
        assert!(!needs_key(&cli(true, None, S::SignedIn)), "signed in needs no key");
        assert!(!needs_key(&cli(false, None, S::Unknown)), "a missing program cannot run on a key");
        assert!(!needs_key(&cursor), "Cursor takes no key here, as in Settings");
        let ready = with_keys(vec![cli(true, None, S::SignedOut)], || key("claude"));
        assert_eq!(ready[0].sign_in, S::SignedIn, "a key account makes it ready");
        assert_eq!(next_action(Some(&ready[0])), Next::Go, "and its button is Continue, as on a signed-in program (556)");
        // Controls: a key of another provider, no key, a missing program and a provider with no key path stay as they are.
        assert_eq!(with_keys(vec![cli(true, None, S::SignedOut)], || key("codex"))[0].sign_in, S::SignedOut);
        assert_eq!(with_keys(vec![cli(true, None, S::SignedOut)], Vec::new)[0].sign_in, S::SignedOut);
        let missing = with_keys(vec![cli(false, None, S::Unknown)], || key("claude"));
        assert_eq!((missing[0].sign_in, next_action(Some(&missing[0]))), (S::Unknown, Next::Manual), "fail closed: no chat on a program that is not here");
        assert_eq!(with_keys(vec![cursor.clone()], || key("cursor"))[0].sign_in, S::SignedOut);
        // The accounts are read only when a key could change a tile.
        assert_eq!(with_keys(vec![cli(true, None, S::SignedIn)], || panic!("read with nothing a key could change")).len(), 1);
    }

    /// #769: keys a test saves through the form go to a throwaway debug profile's test-only store (seq-vault's
    /// switch), never this computer's credential store. Set once for the test process, before any key is kept. The
    /// guard keeps one such test at a time: every test's first key is the store's same item (`endpoint-1`), so two at
    /// once race on its file. Hold it for the test.
    pub(crate) fn keys_in_a_test_profile() -> (std::path::PathBuf, std::sync::MutexGuard<'static, ()>) {
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let guard = ONE.lock().unwrap_or_else(|e| e.into_inner());
        static P: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
        let p = P.get_or_init(|| {
            let p = nova_data::testing::isolate().join("debug-profile");
            std::fs::create_dir_all(&p).unwrap();
            std::env::set_var("SEQUENCE_DEBUG_PROFILE", &p);
            p
        })
        .clone();
        (p, guard)
    }

    fn redraw(cx: &mut gpui::VisualTestContext) {
        cx.run_until_parked();
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
    }

    /// 778: a signed-in tile names the account its CLI's status reported; with no name it says "Signed in".
    #[test]
    fn a_signed_in_tile_names_the_account_its_status_reported() {
        let named = |account: Option<&str>| clis::Cli { account: account.map(Into::into), ..cli(true, None, clis::SignIn::SignedIn) };
        assert_eq!(tile_status("Anthropic", &[named(Some("work@example.com"))], false), "work@example.com");
        assert_eq!(tile_status("Anthropic", &[named(None)], false), "Signed in");
        // What a status names when it has no address (codex's "Logged in using ChatGPT", an API key, a plan) is how
        // it signed in, not who: the tile keeps "Signed in".
        for how in ["ChatGPT", "API key", "Max"] {
            assert_eq!(tile_status("Anthropic", &[named(Some(how))], false), "Signed in", "{how} is not an account");
        }
        let out = clis::Cli { account: Some("work@example.com".into()), ..cli(true, None, clis::SignIn::SignedOut) };
        assert_eq!(tile_status("Anthropic", &[out], false), "Signed out", "a name never stands for a signed-out status");
    }

    /// 778 bounds: a 40 character address ends inside the tile's 12 px padding, on one line; the tiles keep their height.
    /// Nov 19: the dots hold their place from one question to the next, and each provider says what it runs.
    #[gpui::test]
    fn the_steps_start_at_one_height_and_providers_are_explained(cx: &mut gpui::TestAppContext) {
        let (_api, nova, cx) = provider_step_with(cx, "onb-steady-top", None, vec![]);
        nova_kit::motion::set_virtual_now(Some(std::time::Instant::now() + std::time::Duration::from_secs(5)));
        redraw(cx);
        let at = |cx: &mut gpui::VisualTestContext| f32::from(cx.debug_bounds("onb-dots").expect("the dots are drawn").top());
        let provider_top = at(cx);
        let count = cx.update(|_, cx| onboarding_providers(&cx.theme()).len());
        assert!(count > 0);
        for i in 0..count {
            let sel: &'static str = Box::leak(format!("onb-provider-line-{i}").into_boxed_str());
            assert!(cx.debug_bounds(sel).is_some(), "provider {i} has its line");
        }
        for name in ["Anthropic", "OpenAI", "Antigravity", "xAI", "Cursor"] {
            assert!(provider_line(name).contains("your"), "{name} says whose plan it runs on");
        }
        nova.update(cx, |n, cx| n.onboarding.clone().unwrap().update(cx, |f, _| assert!(f.back())));
        nova_kit::motion::set_virtual_now(Some(std::time::Instant::now() + std::time::Duration::from_secs(20)));
        redraw(cx);
        assert!(cx.debug_bounds("onb-first").is_some(), "back on the first question");
        // Max, Nov 21 2026: the clip under each choice's line reaches past its 12 px line box, so the g of "agent" draws
        // whole (a clip at the line box cut it).
        let o = nova_kit::typeface::INK_OVERHANG - 0.5;
        for f in First::ALL {
            let key = f.row().0;
            let clip = cx.debug_bounds(Box::leak(format!("onb-first-{key}-clip").into_boxed_str())).expect("the line's clip");
            let text = cx.debug_bounds(Box::leak(format!("onb-first-{key}-text").into_boxed_str())).expect("the line");
            assert!(f32::from(text.top() - clip.top()) >= o && f32::from(clip.bottom() - text.bottom()) >= o, "{key}: {clip:?} reaches past {text:?}");
        }
        assert_eq!(at(cx), provider_top, "the dots sit at the same height on both steps");
        // The preview says where the first screen opens, and the answer names it.
        assert!(cx.debug_bounds("onb-preview-landing-line").is_some(), "the main pane is not empty");
        // Max, Nov 21 2026: the preview is the brand, not empty bars: the app icon heads the sidebar, the n with eyes
        // holds the main pane, and a Pilot's shape waits under People.
        // The logos are rasterised on the first frame, not loaded later: a picture element is drawn under each.
        for sel in ["onb-preview-app-icon", "onb-preview-mark", "onb-preview-pilot-shape", "onb-preview-app-icon-img", "onb-preview-mark-img"] {
            let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
            assert!(f32::from(b.size.width) >= 16. && f32::from(b.size.height) >= 16., "{sel} has a size: {b:?}");
        }
        nova.read_with(cx, |n, cx| assert_eq!(n.onboarding.clone().unwrap().read(cx).preview.landing(), None, "nothing picked yet"));
        let row = cx.debug_bounds("onb-first-code").expect("the coding row is drawn");
        cx.simulate_click(row.center(), gpui::Modifiers::none());
        nova.read_with(cx, |n, cx| assert_eq!(n.onboarding.clone().unwrap().read(cx).preview.landing(), Some(First::Code.lands()), "the pick names what opens"));
        let lines: std::collections::HashSet<_> = First::ALL.iter().map(|f| f.lands()).collect();
        assert_eq!(lines.len(), First::ALL.len(), "each answer has its own line");
        nova_kit::motion::set_virtual_now(None);
    }

    #[gpui::test]
    fn a_long_account_is_cut_inside_the_tile(cx: &mut gpui::TestAppContext) {
        let long = "a.very.long.work.address@example-corp.com";
        assert!(long.len() >= 40);
        let c = clis::Cli { account: Some(long.into()), ..cli(true, None, clis::SignIn::SignedIn) };
        let (_api, _nova, cx) = provider_step_with(cx, "onb-778-bounds", None, vec![c.clone()]);
        nova_kit::motion::set_virtual_now(Some(std::time::Instant::now() + std::time::Duration::from_secs(5)));
        redraw(cx);
        let i = cx.update(|_, cx| onboarding_providers(&cx.theme()).iter().position(|p| tile_cli(&p.name, std::slice::from_ref(&c)).is_some())).unwrap();
        let b = |cx: &mut gpui::VisualTestContext, s: String| cx.debug_bounds(Box::leak(s.into_boxed_str())).unwrap_or_else(|| panic!("drawn"));
        let (row, text) = (b(cx, format!("onb-status-row-{i}")), b(cx, format!("onb-status-{i}")));
        assert!(f32::from(text.right()) <= f32::from(row.right()) - 11.5, "{text:?} ends inside the padding of {row:?}");
        assert!(f32::from(text.left()) >= f32::from(row.left()) + 11.5, "{text:?} starts inside the padding of {row:?}");
        assert!(f32::from(text.size.height) <= 16.5, "one line: {text:?}");
        assert_eq!(f32::from(b(cx, format!("onb-provider-row-{i}")).size.height), OPTION_H, "the row keeps its height");
        nova_kit::motion::set_virtual_now(None);
    }

    /// How many items of the test profile's store hold exactly `key`. The store is the process's, shared with the other
    /// key tests: counted before and after a save, only this test's own key counts (#854).
    pub(crate) fn holding(profile: &std::path::Path, key: &str) -> usize {
        let items = std::fs::read_dir(profile.join("test-only-vault")).into_iter().flatten().flatten();
        items.filter(|e| std::fs::read(e.path()).is_ok_and(|b| b == key.as_bytes())).count()
    }

    fn signed_out() -> Vec<clis::Cli> {
        vec![cli(true, None, clis::SignIn::SignedOut)]
    }

    /// #769: a picked tile that is not signed in offers Settings' key door; the link opens the Providers key form, and
    /// a fake key saved there makes the tile ready: Continue makes the first Pilot on it, as on a signed-in program.
    #[gpui::test]
    fn a_key_saved_on_a_signed_out_tile_makes_it_ready(cx: &mut gpui::TestAppContext) {
        let (profile, _keys) = keys_in_a_test_profile();
        let (api, nova, cx) = provider_step_with(cx, "onb-769-key", Some(0), signed_out());
        let link = cx.debug_bounds("onb-key").expect("the key link is drawn under a signed-out tile");
        assert!(cx.debug_bounds("onb-key-form").is_none(), "the form waits for the link");
        cx.simulate_click(link.center(), gpui::Modifiers::none());
        redraw(cx);
        assert!(cx.debug_bounds("onb-key").is_none(), "the open form takes the link's place");
        assert!(cx.debug_bounds("onb-key-form").is_some(), "the link opens the key form");
        let field = cx.debug_bounds("acct-key-field-claude").expect("the Providers key field");
        cx.simulate_click(field.center(), gpui::Modifiers::none());
        cx.simulate_input("sk-ant-fake-769");
        let save = cx.debug_bounds("acct-key-save-claude").expect("the Providers Save key");
        let before = holding(&profile, "sk-ant-fake-769");
        cx.simulate_click(save.center(), gpui::Modifiers::none());
        redraw(cx);
        let keyed = api.accounts_list().unwrap().into_iter().find(|p| p.provider == "claude").map(|p| p.accounts).unwrap_or_default();
        assert_eq!(keyed.len(), 1, "one account");
        assert_eq!(keyed[0].connected_as, nova_data::sequence_core::accounts::ConnectedAs::ApiKey, "a key account");
        assert_eq!(holding(&profile, "sk-ant-fake-769"), before + 1, "the key went to the test profile's store");
        assert!(cx.debug_bounds("onb-key").is_none() && cx.debug_bounds("onb-key-form").is_none(), "a ready tile has no key door");
        let go = cx.debug_bounds("onb-go").expect("Continue is drawn");
        cx.simulate_click(go.center(), gpui::Modifiers::none());
        past_the_fold(cx);
        let made = mates(&api);
        assert_eq!(made.len(), 1, "Continue was live: one Pilot");
        assert_eq!(made[0].agent, "claude", "on the keyed provider");
        nova.read_with(cx, |n, _| assert_eq!(n.route, nova_shell::Route::Dm(made[0].id.clone().into())));
    }

    /// Within 1 px: `inner` starts on `row`'s left edge and below it.
    fn under(inner: gpui::Bounds<gpui::Pixels>, row: gpui::Bounds<gpui::Pixels>) -> bool {
        (f32::from(inner.left()) - f32::from(row.left())).abs() <= 1.0 && inner.top() >= row.bottom()
    }

    /// Within 1 px: `inner` no wider than `outer` and inside its edges.
    fn inside(inner: gpui::Bounds<gpui::Pixels>, outer: gpui::Bounds<gpui::Pixels>) -> bool {
        f32::from(inner.left()) >= f32::from(outer.left()) - 1.0 && f32::from(inner.right()) <= f32::from(outer.right()) + 1.0
    }

    /// #769 bounds at the reference's 1404 x 864, rewritten for the side-by-side step (UI-RULES 8: the choice is
    /// left-aligned in the left half, no longer centred in the window): the key door starts on the buttons' left edge
    /// under them, nothing on the step is wider than the options, and the dots stay where they are with no door, the
    /// link and the form.
    #[gpui::test]
    fn the_key_door_sits_under_the_buttons_inside_the_options(cx: &mut gpui::TestAppContext) {
        let (_api, nova, cx) = provider_step_with(cx, "onb-769-bounds", None, signed_out());
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
        // Measured at rest: the flow's rise-in is over (this thread's clock).
        nova_kit::motion::set_virtual_now(Some(std::time::Instant::now() + std::time::Duration::from_secs(5)));
        redraw(cx);
        let b = |cx: &mut gpui::VisualTestContext, s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn"));
        let (tiles, dots) = (b(cx, "onb-tiles"), b(cx, "onb-dots"));
        assert!((f32::from(tiles.left()) - LEFT_PAD).abs() <= 1. && f32::from(tiles.right()) <= 702., "the options in the left half: {tiles:?}");
        assert!(cx.debug_bounds("onb-key").is_none(), "no pick, no door");
        nova.update(cx, |n, cx| n.onboarding.clone().unwrap().update(cx, |f, _| f.pick(0)));
        redraw(cx);
        let (buttons, link) = (b(cx, "onb-buttons"), b(cx, "onb-key"));
        assert!(under(link, buttons), "the link {link:?} under the buttons {buttons:?}");
        assert_eq!(b(cx, "onb-dots"), dots, "the link does not move the dots");
        cx.simulate_click(link.center(), gpui::Modifiers::none());
        redraw(cx);
        let form = b(cx, "onb-key-form");
        assert!(under(form, buttons), "the form {form:?} under the buttons");
        assert_eq!(b(cx, "onb-dots"), dots, "nor does the form");
        for (name, el) in [("buttons", buttons), ("link", link), ("form", form), ("dots", dots)] {
            assert!(inside(el, tiles), "{name} {el:?} is no wider than the options {tiles:?}");
        }
        // Controls: the same checks catch a form 2 px off the edge, one above the buttons, and one 2 px wider each side.
        let shifted = |dx: f32, dy: f32| gpui::Bounds::new(gpui::point(form.left() + gpui::px(dx), form.top() + gpui::px(dy)), form.size);
        assert!(!under(shifted(2., 0.), buttons), "2 px off the edge is caught");
        assert!(!under(shifted(0., -60.), buttons), "above the buttons is caught");
        let wider = gpui::Bounds::new(gpui::point(form.left() - gpui::px(2.), form.top()), gpui::size(form.size.width + gpui::px(4.), form.size.height));
        assert!(!inside(wider, tiles), "2 px wider each side is caught");
        nova_kit::motion::set_virtual_now(None);
    }

    // #769 round 2 (review of PR 844): the reviewer's tests, ported with assertions where they printed.

    fn named(kind: &str, name: &str, s: clis::SignIn) -> clis::Cli {
        clis::Cli { kind: kind.into(), name: name.into(), path: Some(std::path::PathBuf::from(format!("/x/{kind}"))), ..cli(true, None, s) }
    }

    /// Every toast's title and detail as the kit holds it, wherever it was raised (#948), and each error toast's title
    /// and detail as providers raised it, one since gone too (#854): a key in any of them is caught.
    fn toasts(cx: &mut gpui::VisualTestContext) -> Vec<String> {
        let mut t: Vec<String> = cx.update(|_, cx| nova_kit::overlays::layer(cx).read(cx).toast_texts_with_details().into_iter().map(|t| t.to_string()).collect());
        t.extend(providers::raised());
        t
    }

    fn keys_of(api: &nova_data::Api, p: &str) -> usize {
        let list = api.accounts_list().unwrap();
        list.into_iter().find(|x| x.provider == p).map_or(0, |x| x.accounts.iter().filter(|a| a.connected_as == nova_data::sequence_core::accounts::ConnectedAs::ApiKey).count())
    }

    fn form_open(cx: &mut gpui::VisualTestContext, k: &str) -> bool {
        cx.update(|_, cx| providers::api_key_form(k, cx).is_some())
    }

    fn pick_tile(nova: &gpui::Entity<crate::Nova>, cx: &mut gpui::VisualTestContext, i: usize) {
        nova.update(cx, |n, cx| n.onboarding.clone().unwrap().update(cx, |f, _| f.pick(i)));
        redraw(cx);
    }

    fn click(cx: &mut gpui::VisualTestContext, sel: &str) {
        let b = cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{sel} is drawn"));
        cx.simulate_click(b.center(), gpui::Modifiers::none());
        redraw(cx);
    }

    /// A press straight through the window's dispatch: no executor pump, so a queued task — the
    /// fold's finish — stays queued while the click lands (simulate_click would run it early).
    fn press(cx: &mut gpui::VisualTestContext, sel: &str) {
        let at = bounds(cx, sel).center();
        cx.update(|w, cx| {
            w.dispatch_event(gpui::PlatformInput::MouseDown(gpui::MouseDownEvent { position: at, modifiers: gpui::Modifiers::none(), button: gpui::MouseButton::Left, click_count: 1, first_mouse: false }), cx);
            w.dispatch_event(gpui::PlatformInput::MouseUp(gpui::MouseUpEvent { position: at, modifiers: gpui::Modifiers::none(), button: gpui::MouseButton::Left, click_count: 1 }), cx);
        });
    }

    /// The link, then the typed key (straight into the field the link focused).
    fn open_and_type(cx: &mut gpui::VisualTestContext, text: &str) {
        click(cx, "onb-key");
        if !text.is_empty() {
            cx.simulate_input(text);
        }
    }

    fn typed(cx: &mut gpui::VisualTestContext, k: &str) -> Option<String> {
        cx.update(|_, cx| providers::typed_key(k, cx))
    }

    /// Rule 5: Save key refused (nothing pasted) says so in a visible error and keeps the form open on the step to try
    /// again; nothing is made. Guards the save's error path (M8) and "only success clears".
    #[gpui::test]
    fn a_refused_key_keeps_the_form_open_under_a_visible_error(cx: &mut gpui::TestAppContext) {
        let _keys = keys_in_a_test_profile();
        let (api, nova, cx) = provider_step_with(cx, "r844-empty", Some(0), signed_out());
        open_and_type(cx, "");
        click(cx, "acct-key-save-claude");
        let t = toasts(cx);
        assert!(t.iter().any(|x| x.contains("Could not add the key")), "a visible error: {t:?}");
        assert_eq!(keys_of(&api, "claude"), 0, "no key account");
        nova.read_with(cx, |n, cx| assert_eq!(n.onboarding.clone().expect("still onboarding").read(cx).step, 1));
        assert!(form_open(cx, "claude") && cx.debug_bounds("onb-key-form").is_some(), "the form stays open to try again");
        // The caret is back in the field: a key pasted after the error is kept.
        cx.simulate_input("sk-test-FAKE");
        click(cx, "acct-key-save-claude");
        assert_eq!(keys_of(&api, "claude"), 1);
    }

    /// A saved fake key closes the form, so the typed key is not held in it; no toast carries the key (M3).
    #[gpui::test]
    fn a_saved_key_closes_the_form(cx: &mut gpui::TestAppContext) {
        let _keys = keys_in_a_test_profile();
        let (api, _nova, cx) = provider_step_with(cx, "r844-clear", Some(0), signed_out());
        open_and_type(cx, "  sk-test-FAKE  ");
        click(cx, "acct-key-save-claude");
        assert_eq!(keys_of(&api, "claude"), 1);
        assert!(!form_open(cx, "claude"), "the form is closed after save, the key not held in it");
        assert!(toasts(cx).iter().all(|t| !t.contains("sk-test-FAKE")), "no toast carries the key");
    }

    /// #948: a key echoed into a toast's detail from anywhere but providers' error path is read too (the kit's own
    /// reader, not providers' recorder): the control for the "no toast carries the key" checks.
    #[gpui::test]
    fn a_detail_raised_outside_the_providers_error_path_is_read(cx: &mut gpui::TestAppContext) {
        let (_api, _nova, cx) = provider_step_with(cx, "r948-detail", Some(0), signed_out());
        cx.update(|_, cx| nova_kit::overlays::toast(nova_kit::overlays::Toast::done("Saved").detail("sk-test-FAKE-948"), cx));
        cx.run_until_parked();
        let t = toasts(cx);
        assert!(t.iter().any(|x| x.contains("Saved") && x.contains("sk-test-FAKE-948")), "a detail raised anywhere is read: {t:?}");
    }

    /// #854: a non-empty key the store refuses is in no toast, title or detail. Control: the error's cause, which rides
    /// in the detail, is read.
    #[gpui::test]
    fn a_refused_key_is_in_no_toast_title_or_detail(cx: &mut gpui::TestAppContext) {
        let _keys = keys_in_a_test_profile();
        let (api, _nova, cx) = provider_step_with(cx, "r854-refused", Some(0), signed_out());
        api.accounts_list().unwrap();
        let db = api.live.get().expect("a live store").data.join("accounts.db");
        rusqlite::Connection::open(db).unwrap().execute_batch("CREATE TRIGGER no_key BEFORE INSERT ON accounts BEGIN SELECT RAISE(ABORT, 'the disk is full'); END;").unwrap();
        open_and_type(cx, "sk-test-FAKE-854");
        click(cx, "acct-key-save-claude");
        assert_eq!(keys_of(&api, "claude"), 0, "the store refused the key");
        let t = toasts(cx);
        assert!(t.iter().any(|x| x.contains("Could not add the key") && x.contains("the disk is full")), "the error and its cause are read: {t:?}");
        assert!(t.iter().all(|x| !x.contains("sk-test-FAKE-854")), "no toast carries the key: {t:?}");
    }

    /// #846: "Use an API key instead" on the provider step takes the key in a secure field (bullets, no copy or cut).
    #[gpui::test]
    fn the_onboarding_key_form_takes_the_key_in_a_secure_field(cx: &mut gpui::TestAppContext) {
        let _keys = keys_in_a_test_profile();
        let (_api, _nova, cx) = provider_step_with(cx, "r846-secure", Some(0), signed_out());
        open_and_type(cx, "sk-test-FAKE");
        let field = cx.update(|_, cx| providers::key_field("claude", cx)).expect("the open key form");
        assert!(field.read_with(cx, |f, _| f.is_secure()), "the onboarding key field is secure");
        assert_eq!(typed(cx, "claude").as_deref(), Some("sk-test-FAKE"), "it still takes the key");
    }

    /// Switching tiles with the form open: it never shows under another provider's tile, and a key saved after the
    /// switch lands on the provider whose form it was.
    #[gpui::test]
    fn switching_tiles_with_the_form_open(cx: &mut gpui::TestAppContext) {
        let _keys = keys_in_a_test_profile();
        let list = vec![named("claude", "Claude Code", clis::SignIn::SignedOut), named("codex", "Codex", clis::SignIn::SignedOut)];
        let (api, nova, cx) = provider_step_with(cx, "r844-switch", Some(0), list);
        open_and_type(cx, "sk-test-FAKE");
        pick_tile(&nova, cx, 1);
        assert!(cx.debug_bounds("onb-key-form").is_none(), "codex's tile does not show claude's form");
        assert!(cx.debug_bounds("acct-key-field-claude").is_none());
        assert!(cx.debug_bounds("onb-key").is_some(), "codex's own link");
        open_and_type(cx, "sk-test-FAKE-2");
        click(cx, "acct-key-save-codex");
        assert_eq!((keys_of(&api, "claude"), keys_of(&api, "codex")), (0, 1), "the key went to codex only");
    }

    /// Leaving the step with a half-typed key takes it along: Skip (to the devices step, and out of the flow), Try a
    /// demo, and Continue from another tile. Settings > Providers then opens with no form and no key in clear text.
    #[gpui::test]
    fn skip_to_the_devices_step_clears_a_half_typed_key(cx: &mut gpui::TestAppContext) {
        let _keys = keys_in_a_test_profile();
        let (_api, nova, cx) = provider_step_with(cx, "r844-skip-devices", Some(0), signed_out());
        nova.update(cx, |n, cx| n.onboarding.clone().unwrap().update(cx, |f, _| f.steps = STEPS));
        redraw(cx);
        open_and_type(cx, "sk-test-FAKE");
        assert_eq!(typed(cx, "claude").as_deref(), Some("sk-test-FAKE"), "planted: the key is in the open form");
        click(cx, "onb-skip");
        nova.read_with(cx, |n, cx| assert_eq!(n.onboarding.clone().expect("the devices step").read(cx).step, 2));
        assert_eq!(typed(cx, "claude"), None, "the form and its key are gone");
    }

    #[gpui::test]
    fn skip_out_of_the_flow_clears_a_half_typed_key(cx: &mut gpui::TestAppContext) {
        let _keys = keys_in_a_test_profile();
        let (_api, nova, cx) = provider_step_with(cx, "r844-skip", Some(0), signed_out());
        open_and_type(cx, "sk-test-FAKE");
        assert_eq!(typed(cx, "claude").as_deref(), Some("sk-test-FAKE"));
        click(cx, "onb-skip");
        nova.read_with(cx, |n, _| assert!(n.onboarding.is_none()));
        assert_eq!(typed(cx, "claude"), None);
    }

    #[gpui::test]
    fn try_a_demo_clears_a_half_typed_key(cx: &mut gpui::TestAppContext) {
        let _keys = keys_in_a_test_profile();
        let (_api, nova, cx) = provider_step_with(cx, "r844-demo", Some(0), signed_out());
        open_and_type(cx, "sk-test-FAKE");
        assert_eq!(typed(cx, "claude").as_deref(), Some("sk-test-FAKE"));
        click(cx, "onb-demo");
        nova.read_with(cx, |n, _| assert!(n.onboarding.is_none()));
        assert_eq!(typed(cx, "claude"), None);
    }

    /// #854: a form that closes zeroes its field's key at once, not when the last handle to the field drops: on a saved
    /// key, and on leaving the step (the test's own handle keeps each field alive to read).
    #[gpui::test]
    fn a_closed_key_form_leaves_no_key_in_its_field(cx: &mut gpui::TestAppContext) {
        let _keys = keys_in_a_test_profile();
        let list = vec![named("claude", "Claude Code", clis::SignIn::SignedOut), named("codex", "Codex", clis::SignIn::SignedOut)];
        let (api, nova, cx) = provider_step_with(cx, "r854-zero", Some(0), list);
        nova.update(cx, |n, cx| n.onboarding.clone().unwrap().update(cx, |f, _| f.steps = STEPS));
        redraw(cx);
        let text = |cx: &mut gpui::VisualTestContext, f: &gpui::Entity<nova_kit::controls::TextField>| f.read_with(cx, |f, _| f.text().to_string());
        open_and_type(cx, "sk-test-FAKE");
        let saved = cx.update(|_, cx| providers::key_field("claude", cx)).expect("claude's open form");
        click(cx, "acct-key-save-claude");
        assert_eq!(keys_of(&api, "claude"), 1, "kept");
        assert_eq!(text(cx, &saved), "", "a saved key leaves its field");
        pick_tile(&nova, cx, 1);
        open_and_type(cx, "sk-test-FAKE-2");
        let left = cx.update(|_, cx| providers::key_field("codex", cx)).expect("codex's open form");
        assert_eq!(text(cx, &left), "sk-test-FAKE-2", "planted: the key is in the field");
        click(cx, "onb-skip");
        assert_eq!(text(cx, &left), "", "leaving the step wipes the field");
    }

    /// #854: the palette's Onboarding command over the provider step starts again on the welcome step, and the
    /// half-typed key does not come along.
    #[gpui::test]
    fn the_onboarding_command_clears_a_half_typed_key(cx: &mut gpui::TestAppContext) {
        let _keys = keys_in_a_test_profile();
        let (_api, nova, cx) = provider_step_with(cx, "r854-restart", Some(0), signed_out());
        open_and_type(cx, "sk-test-FAKE");
        assert_eq!(typed(cx, "claude").as_deref(), Some("sk-test-FAKE"), "planted: the key is in the open form");
        cx.update(|window, cx| (crate::pages::foundations::actions(nova.downgrade(), nova_shell::Chrome::Win).run)(Act::Onboarding, window, cx));
        redraw(cx);
        nova.read_with(cx, |n, cx| assert_eq!(n.onboarding.clone().expect("onboarding again").read(cx).step, 0, "the new welcome step"));
        assert_eq!(typed(cx, "claude"), None, "the form and its key are gone");
    }

    #[gpui::test]
    fn continue_from_another_tile_clears_a_half_typed_key(cx: &mut gpui::TestAppContext) {
        let _keys = keys_in_a_test_profile();
        let list = vec![named("claude", "Claude Code", clis::SignIn::SignedOut), named("codex", "Codex", clis::SignIn::SignedIn)];
        let (api, nova, cx) = provider_step_with(cx, "r844-cont", Some(0), list);
        open_and_type(cx, "sk-test-FAKE");
        pick_tile(&nova, cx, 1);
        click(cx, "onb-go");
        past_the_fold(cx);
        assert_eq!(mates(&api).len(), 1, "Continue made the Pilot on codex");
        nova.read_with(cx, |n, _| assert!(n.onboarding.is_none()));
        assert_eq!(typed(cx, "claude"), None);
    }

    /// Only a key account makes a signed-out program ready: a CLI sign-in account (signed out) does not (M4). The
    /// accounts are read when the check finishes, so the account is there before the check that reads it.
    #[gpui::test]
    fn only_a_key_account_makes_the_tile_ready(cx: &mut gpui::TestAppContext) {
        let _keys = keys_in_a_test_profile();
        let (api, _nova, cx) = provider_step_with(cx, "r844-cli-acct", Some(0), signed_out());
        api.accounts_add("claude", "Mine", nova_data::seq_shell::accounts::NewAccount::CliSignIn).unwrap();
        cx.update(|_, cx| drop(clis::set(cx, signed_out())));
        redraw(cx);
        assert!(cx.debug_bounds("onb-key").is_some(), "a CLI account leaves it signed out: the door stays");
        // Control: a key account, seen by the next check, makes it ready.
        api.accounts_add("claude", "API key", nova_data::seq_shell::accounts::NewAccount::ApiKey("sk-test-FAKE".into())).unwrap();
        cx.update(|_, cx| drop(clis::set(cx, signed_out())));
        redraw(cx);
        assert!(cx.debug_bounds("onb-key").is_none(), "a key account makes it ready");
    }

    /// The person's seat: the link puts the caret in the field, so a paste lands there with no extra click.
    #[gpui::test]
    fn the_link_focuses_the_field(cx: &mut gpui::TestAppContext) {
        let _keys = keys_in_a_test_profile();
        let (_api, _nova, cx) = provider_step_with(cx, "r844-focus", Some(0), signed_out());
        click(cx, "onb-key");
        cx.simulate_input("sk-test-FAKE");
        assert_eq!(typed(cx, "claude").as_deref(), Some("sk-test-FAKE"), "the paste went into the key field");
    }

    /// Return in the field saves, as Save key does.
    #[gpui::test]
    fn return_in_the_field_saves_the_key(cx: &mut gpui::TestAppContext) {
        let _keys = keys_in_a_test_profile();
        let (api, _nova, cx) = provider_step_with(cx, "r844-return", Some(0), signed_out());
        open_and_type(cx, "sk-test-FAKE");
        cx.simulate_keystrokes("enter");
        redraw(cx);
        assert_eq!(keys_of(&api, "claude"), 1, "Return kept the key");
        assert!(!form_open(cx, "claude"));
    }

    /// The step reads the key accounts once when the check has finished and once after a saved key, not per frame.
    #[gpui::test]
    fn the_key_accounts_are_read_per_check_and_per_save_not_per_frame(cx: &mut gpui::TestAppContext) {
        let _keys = keys_in_a_test_profile();
        let (_api, _nova, cx) = provider_step_with(cx, "r844-cost", Some(0), signed_out());
        let reads = || KEYED_READS.with(|r| r.get());
        let at = reads();
        assert!(at >= 1, "planted: the step read them once");
        for _ in 0..20 {
            cx.update(|w, cx| w.draw(cx).clear(cx));
        }
        assert_eq!(reads(), at, "twenty frames, no read");
        open_and_type(cx, "sk-test-FAKE");
        click(cx, "acct-key-save-claude");
        assert_eq!(reads(), at + 1, "one read after the save");
        cx.update(|_, cx| drop(clis::set(cx, vec![cli(true, None, clis::SignIn::SignedIn)])));
        redraw(cx);
        assert_eq!(reads(), at + 1, "a finished check with nothing a key could change: no read");
        cx.update(|_, cx| drop(clis::set(cx, vec![named("codex", "Codex", clis::SignIn::SignedOut)])));
        redraw(cx);
        assert_eq!(reads(), at + 2, "a finished check with a signed-out program: one read");
    }

    /// 720 x 480 (the window minimum): link and form inside the window, below the dots, the dots unmoved.
    #[gpui::test]
    fn the_key_door_fits_the_minimum_window(cx: &mut gpui::TestAppContext) {
        let (_api, _nova, cx) = provider_step_with(cx, "r844-min", Some(0), signed_out());
        cx.simulate_resize(gpui::size(gpui::px(720.), gpui::px(480.)));
        nova_kit::motion::set_virtual_now(Some(std::time::Instant::now() + std::time::Duration::from_secs(5)));
        redraw(cx);
        let b = |cx: &mut gpui::VisualTestContext, s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn"));
        let (dots, link, tiles) = (b(cx, "onb-dots"), b(cx, "onb-key"), b(cx, "onb-tiles"));
        click(cx, "onb-key");
        let form = b(cx, "onb-key-form");
        for (n, r) in [("tiles", tiles), ("link", link), ("form", form)] {
            assert!(f32::from(r.left()) >= 0. && f32::from(r.right()) <= 720. && f32::from(r.top()) >= 0. && f32::from(r.bottom()) <= 480., "{n} {r:?} inside 720x480");
        }
        assert!(form.top() > dots.bottom() && link.top() > dots.bottom(), "clear of the dots");
        assert_eq!(b(cx, "onb-dots"), dots, "dots unmoved");
        nova_kit::motion::set_virtual_now(None);
    }

    // UI-RULES 8: the side-by-side flow. The choice on the left, a live skeleton of the app on the right.

    /// Max's Nov 26 2026 call: first run's answers are one stretched decision row, 60:40:40 (Try a demo and Skip were
    /// bare words beside a short Continue).
    #[gpui::test]
    fn the_provider_steps_answers_are_one_stretched_sixty_forty_row(cx: &mut gpui::TestAppContext) {
        let (_api, _nova, cx) = provider_step(cx, "onb-decision-row");
        draw_at(cx, std::time::Instant::now() + std::time::Duration::from_secs(5));
        let (tiles, go, demo, skip) = (bounds(cx, "onb-tiles"), bounds(cx, "onb-go"), bounds(cx, "onb-demo"), bounds(cx, "onb-skip"));
        let w = |b: gpui::Bounds<gpui::Pixels>| f32::from(b.size.width);
        assert!((f32::from(go.left()) - f32::from(tiles.left())).abs() <= 1. && (f32::from(skip.right()) - f32::from(tiles.right())).abs() <= 1., "the row fills the column: {go:?} {skip:?} in {tiles:?}");
        assert!((w(go) / w(demo) - 1.5).abs() <= 0.02 && (w(demo) - w(skip)).abs() <= 1., "60:40:40: {} {} {}", w(go), w(demo), w(skip));
    }

    fn bounds(cx: &mut gpui::VisualTestContext, s: &str) -> gpui::Bounds<gpui::Pixels> {
        let key: &'static str = Box::leak(s.to_string().into_boxed_str());
        cx.debug_bounds(key).unwrap_or_else(|| panic!("{s} is drawn"))
    }

    fn drawn(cx: &mut gpui::VisualTestContext, s: &str) -> bool {
        let key: &'static str = Box::leak(s.to_string().into_boxed_str());
        cx.debug_bounds(key).is_some()
    }

    /// Draws the step at `at` on this thread's motion clock.
    fn draw_at(cx: &mut gpui::VisualTestContext, at: std::time::Instant) {
        nova_kit::motion::set_virtual_now(Some(at));
        redraw(cx);
    }

    fn pick_at(nova: &gpui::Entity<crate::Nova>, cx: &mut gpui::VisualTestContext, i: usize, at: std::time::Instant) {
        nova_kit::motion::set_virtual_now(Some(at));
        pick_tile(nova, cx, i);
    }

    fn anthropic() -> usize {
        onboarding_providers(&nova_kit::Theme::light()).iter().position(|p| p.name.as_ref() == "Anthropic").expect("an Anthropic tile")
    }

    /// Owner, Nov 13 (ref design/ref-onboarding-split.webp): the right half is a painted panel and the app skeleton
    /// floats on top of it, with paint showing on every side, at the reference size and at the window minimum.
    #[gpui::test]
    fn the_app_skeleton_floats_on_the_painted_panel(cx: &mut gpui::TestAppContext) {
        assert!(preview::paint(false).is_some() && preview::paint(true).is_some(), "both embedded sky plates decode");
        let (_api, _nova, cx) = provider_step_with(cx, "onb-paint", None, signed_out());
        let rest = std::time::Instant::now() + std::time::Duration::from_secs(5);
        for (w, h) in [(1404., 864.), (720., 480.)] {
            cx.simulate_resize(gpui::size(gpui::px(w), gpui::px(h)));
            draw_at(cx, rest);
            let (half, paint, frame) = (bounds(cx, "onb-preview"), bounds(cx, "onb-paint"), bounds(cx, "onb-preview-frame"));
            let gap = |outer: gpui::Bounds<gpui::Pixels>, inner: gpui::Bounds<gpui::Pixels>| {
                [inner.left() - outer.left(), inner.top() - outer.top(), outer.right() - inner.right(), outer.bottom() - inner.bottom()].map(f32::from)
            };
            for g in gap(half, paint) {
                assert!((g - preview::PAINT_INSET).abs() <= 0.5, "the paint fills the half inside its margin at {w}: {g}");
            }
            for g in gap(paint, frame) {
                assert!((g - preview::frame_pad(w / 2.)).abs() <= 0.5 && g >= 24., "paint shows on every side of the frame at {w}: {g}");
            }
            assert!(frame.contains(&bounds(cx, "onb-preview-sidebar").center()), "the skeleton is inside the frame");
        }
    }

    /// The flow is two halves of the window at the reference size and at the window minimum, and the choice is
    /// left-aligned in its half: the question, the options and the buttons share one left edge inside real padding.
    #[gpui::test]
    fn the_flow_is_two_halves_with_the_choice_left_aligned(cx: &mut gpui::TestAppContext) {
        let (_api, _nova, cx) = provider_step_with(cx, "onb-split", None, signed_out());
        let rest = std::time::Instant::now() + std::time::Duration::from_secs(5);
        for (w, h) in [(1404., 864.), (720., 480.)] {
            cx.simulate_resize(gpui::size(gpui::px(w), gpui::px(h)));
            draw_at(cx, rest);
            let (left, right) = (bounds(cx, "onb-left"), bounds(cx, "onb-preview"));
            assert!((f32::from(left.size.width) - w / 2.).abs() <= 0.5 && f32::from(left.left()).abs() <= 0.5, "left half at {w}: {left:?}");
            assert!((f32::from(right.size.width) - w / 2.).abs() <= 0.5 && (f32::from(right.left()) - w / 2.).abs() <= 0.5, "right half at {w}: {right:?}");
            let (title, tiles, buttons) = (bounds(cx, "onb-title"), bounds(cx, "onb-tiles"), bounds(cx, "onb-buttons"));
            let edge = f32::from(title.left());
            for (n, r) in [("options", tiles), ("buttons", buttons)] {
                assert!((f32::from(r.left()) - edge).abs() <= 0.5, "{n} {r:?} share the title's left edge {edge}");
            }
            assert!(edge >= 24. && edge < w / 4., "real padding, not centred: the left edge is {edge} at {w}");
            assert!(f32::from(tiles.right()) <= w / 2., "the options stay in the left half: {tiles:?}");
        }
        nova_kit::motion::set_virtual_now(None);
    }

    /// One ink primary per step, and no other filled button: Back and Skip are ghosts, the rest outlines (UI-RULES 4).
    #[test]
    fn each_step_has_one_ink_primary_and_no_other_filled_button() {
        let code = include_str!("onboarding.rs").split("#[cfg(test)]\npub(crate) mod tests").next().unwrap();
        for filled in ["GlyphButton::primary(", "Button::secondary(", "secondary_pill(", "GlyphButton::secondary(", "ButtonKind::Primary", "ButtonKind::Secondary", "ButtonKind::Send"] {
            assert!(!code.contains(filled), "{filled}: only the ink primary is filled");
        }
        assert_eq!(code.matches("Button::primary_large(").count(), 1, "the ink primary is built in one place");
        // J6: the first step asks its question with three choice rows and no button; the others keep one ink each.
        assert_eq!(code.matches("ink(\"onb-").count(), 2, "one ink primary per step that has buttons: Continue, Done");
    }

    /// No provider picked: a skeleton block in the usage corner. Picked: that provider's mark there, nothing else
    /// made up (no plan, no limit).
    #[gpui::test]
    fn the_usage_corner_shows_the_picked_provider_and_nothing_else(cx: &mut gpui::TestAppContext) {
        let (_api, nova, cx) = provider_step_with(cx, "onb-preview-usage", None, signed_out());
        let rest = std::time::Instant::now() + std::time::Duration::from_secs(5);
        draw_at(cx, rest);
        assert!(drawn(cx, "onb-preview-usage-empty"), "no provider: a skeleton block");
        assert!(!drawn(cx, "onb-preview-usage-Anthropic"), "no mark before the pick");
        assert!(drawn(cx, "onb-preview-direct-empty"), "no Pilot yet: a skeleton row under Direct");
        assert!(drawn(cx, "onb-preview-dm-empty"), "and a skeleton DM header");
        pick_at(&nova, cx, anthropic(), rest);
        draw_at(cx, rest + std::time::Duration::from_secs(5));
        let (corner, mark) = (bounds(cx, "onb-preview-usage"), bounds(cx, "onb-preview-usage-Anthropic"));
        assert!(inside(mark, corner) && mark.top() >= corner.top() && mark.bottom() <= corner.bottom(), "the mark {mark:?} lives in the corner {corner:?}");
        assert!(!drawn(cx, "onb-preview-usage-empty"), "the mark takes the block's place");
        assert!(bounds(cx, "onb-preview").contains(&mark.center()), "on the right half");
        pick_tile(&nova, cx, anthropic());
        redraw(cx);
        assert!(drawn(cx, "onb-preview-usage-empty") && !drawn(cx, "onb-preview-usage-Anthropic"), "un-picked: the block is back");
        nova_kit::motion::set_virtual_now(None);
    }

    /// Continue makes the Pilot: it grows into the sidebar under Direct with its own name and fills the DM header,
    /// then the preview becomes the first screen (its DM).
    #[gpui::test]
    fn continue_grows_the_pilot_into_the_preview_then_opens_its_dm(cx: &mut gpui::TestAppContext) {
        let (api, nova, cx) = provider_step(cx, "onb-preview-pilot");
        let t0 = std::time::Instant::now() + std::time::Duration::from_secs(5);
        draw_at(cx, t0);
        let go = bounds(cx, "onb-go");
        cx.simulate_click(go.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        let made = mates(&api);
        assert_eq!(made.len(), 1, "one Pilot");
        draw_at(cx, t0 + std::time::Duration::from_secs(5));
        let row = bounds(cx, &format!("onb-preview-direct-{}", made[0].name));
        assert!(bounds(cx, "onb-preview-sidebar").contains(&row.center()), "the row {row:?} is in the preview's sidebar");
        assert!(!drawn(cx, "onb-preview-direct-empty"), "it replaced the skeleton row");
        assert!(drawn(cx, &format!("onb-preview-dm-{}", made[0].name)), "the DM header names it");
        cx.executor().advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        nova.read_with(cx, |n, _| {
            assert!(n.onboarding.is_none(), "the morph ends onboarding");
            assert_eq!(n.route, nova_shell::Route::Dm(made[0].id.clone().into()), "on the Pilot's DM");
        });
        nova_kit::motion::set_virtual_now(None);
    }

    /// A pick enters at its place with a fade and a 4 to 8 px rise; under reduce motion only the opacity changes,
    /// to the same end state; and once settled nothing on the preview moves.
    #[gpui::test]
    fn the_pick_rises_in_and_reduce_motion_only_fades(cx: &mut gpui::TestAppContext) {
        let (_api, nova, cx) = provider_step_with(cx, "onb-preview-motion", None, signed_out());
        let t0 = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let ms = std::time::Duration::from_millis;
        draw_at(cx, t0);
        let mark = |cx: &mut gpui::VisualTestContext| bounds(cx, "onb-preview-usage-Anthropic");
        // With motion: mid-flight the mark sits lower than at rest, by at most 8 px.
        pick_at(&nova, cx, anthropic(), t0);
        draw_at(cx, t0 + ms(30));
        let mid = mark(cx);
        let moving = |cx: &mut gpui::VisualTestContext| nova.read_with(cx, |n, cx| n.onboarding.clone().unwrap().read(cx).moving());
        assert!(moving(cx), "control: mid-flight the flow is moving");
        draw_at(cx, t0 + ms(400));
        let rest = mark(cx);
        let rise = f32::from(mid.top()) - f32::from(rest.top());
        assert!(rise > 0.5 && rise <= 8., "it rises into place: {rise}");
        assert_eq!(mid.left(), rest.left(), "straight up, at its own place");
        draw_at(cx, t0 + ms(4000));
        assert_eq!(mark(cx), rest, "settled: nothing moves");
        assert!(!moving(cx), "settled: no transition runs, so no frame is asked for");
        // Reduce motion: the same pick, no translation at any time, the same end state.
        pick_tile(&nova, cx, anthropic());
        cx.update(|_, cx| cx.set_reduce_motion(true));
        let t1 = t0 + std::time::Duration::from_secs(10);
        pick_at(&nova, cx, anthropic(), t1);
        for at in [ms(0), ms(30), ms(90), ms(400)] {
            draw_at(cx, t1 + at);
            assert_eq!(mark(cx), rest, "reduce motion at +{at:?}: no translation");
        }
        nova_kit::motion::set_virtual_now(None);
    }

    /// The devices step fills the preview's Devices list: this computer's row takes the skeleton
    /// row's place (review finding 1).
    #[gpui::test]
    fn the_last_step_fills_the_preview_device_list(cx: &mut gpui::TestAppContext) {
        let (_api, nova, cx) = provider_step_with(cx, "onb-dev-list", None, signed_out());
        nova.update(cx, |n, cx| n.onboarding.clone().unwrap().update(cx, |f, _| f.steps = STEPS));
        let rest = std::time::Instant::now() + std::time::Duration::from_secs(5);
        draw_at(cx, rest);
        assert!(drawn(cx, "onb-preview-devices-empty"), "control: a skeleton row stands in until the step is reached");
        click(cx, "onb-skip");
        draw_at(cx, rest + std::time::Duration::from_secs(5));
        nova.read_with(cx, |n, cx| assert_eq!(n.onboarding.clone().unwrap().read(cx).step, 2, "the devices step"));
        let (side, row) = (bounds(cx, "onb-preview-sidebar"), bounds(cx, "onb-preview-device-This PC"));
        assert!(inside(row, side) && row.top() >= side.top() && row.bottom() <= side.bottom(), "the device row {row:?} in the sidebar {side:?}");
        assert!(!drawn(cx, "onb-preview-devices-empty"), "the list took the skeleton row's place");
        nova_kit::motion::set_virtual_now(None);
    }

    /// Back returns to the step before and keeps what it picked, the slide reversed: forward the
    /// new step comes in from the right, back it comes in from the left (review finding 2).
    #[gpui::test]
    fn back_returns_to_the_previous_step_and_keeps_the_pick(cx: &mut gpui::TestAppContext) {
        let (_api, nova, cx) = provider_step_with(cx, "onb-back", None, signed_out());
        nova.update(cx, |n, cx| n.onboarding.clone().unwrap().update(cx, |f, _| f.steps = STEPS));
        let (ms, s) = (std::time::Duration::from_millis, std::time::Duration::from_secs);
        let i = anthropic();
        // The buttons themselves on the real clock, Skip forward then Back, first: nothing is stamped ahead of it yet, so
        // each slide settles in its own time. Run last, after the slides below, the real clock busy-rendered 20 s to
        // catch up with their stamps; on the virtual clock instead it hung.
        redraw(cx);
        click(cx, &format!("onb-provider-row-{i}"));
        let skip = bounds(cx, "onb-skip");
        cx.simulate_click(skip.center(), gpui::Modifiers::none());
        // At rest before Back is read: mid-slide its bounds are the last frame's.
        let start = std::time::Instant::now();
        while nova.read_with(cx, |n, cx| n.onboarding.clone().unwrap().read(cx).moving()) {
            assert!(start.elapsed() < s(10), "the slide comes to rest");
            redraw(cx);
        }
        let back = bounds(cx, "onb-back");
        cx.simulate_click(back.center(), gpui::Modifiers::none());
        nova.read_with(cx, |n, cx| {
            let f = n.onboarding.clone().unwrap().read(cx);
            assert_eq!((f.step, f.provider), (1, Some(i)), "the Back button kept the pick");
        });
        let t0 = std::time::Instant::now() + s(5);
        draw_at(cx, t0);
        let tiles_rest = bounds(cx, "onb-tiles");
        let t1 = t0 + s(5);
        nova_kit::motion::set_virtual_now(Some(t1));
        let skip = bounds(cx, "onb-skip");
        cx.simulate_click(skip.center(), gpui::Modifiers::none());
        draw_at(cx, t1 + ms(40));
        let done_in = bounds(cx, "onb-done");
        draw_at(cx, t1 + s(5));
        let done_rest = bounds(cx, "onb-done");
        assert!(f32::from(done_in.left()) > f32::from(done_rest.left()) + 4., "forward: the step slides in from the right, {done_in:?} vs {done_rest:?}");
        let t2 = t1 + s(10);
        nova_kit::motion::set_virtual_now(Some(t2));
        nova.update(cx, |n, cx| n.onboarding.clone().unwrap().update(cx, |f, _| assert!(f.back())));
        draw_at(cx, t2 + ms(40));
        let (tiles_in, done_out) = (bounds(cx, "onb-tiles"), bounds(cx, "onb-done"));
        assert!(f32::from(tiles_in.left()) < f32::from(tiles_rest.left()) - 4., "back: the step returns from the left, {tiles_in:?} vs {tiles_rest:?}");
        assert!(f32::from(done_out.left()) > f32::from(done_rest.left()) + 4., "and the step left slides out to the right, {done_out:?}");
        draw_at(cx, t2 + s(5));
        nova.read_with(cx, |n, cx| {
            let f = n.onboarding.clone().unwrap().read(cx);
            assert_eq!((f.step, f.provider), (1, Some(i)), "back on the provider step, the pick kept");
        });
        assert_eq!(bounds(cx, "onb-tiles"), tiles_rest, "back lands where the step was");
        assert!(drawn(cx, "onb-preview-usage-Anthropic"), "the preview still shows the pick");
        nova_kit::motion::set_virtual_now(None);
    }

    /// The fold into the first screen spends the step's buttons: a click inside it finishes
    /// nothing and goes nowhere (review finding 3). Presses dispatch straight to the window —
    /// simulate_click's executor pump would fire the fold's finish task before mid-fold is seen.
    #[gpui::test]
    fn clicks_during_the_fold_do_not_change_the_end_route(cx: &mut gpui::TestAppContext) {
        let (api, nova, cx) = provider_step(cx, "onb-fold-clicks");
        let (ms, s) = (std::time::Duration::from_millis, std::time::Duration::from_secs);
        let t0 = std::time::Instant::now() + s(5);
        draw_at(cx, t0);
        // Continue starts the fold; its finish task is queued but never pumped, so the fold stays mid-flight.
        press(cx, "onb-go");
        nova_kit::motion::set_virtual_now(Some(t0 + ms(20)));
        for _ in 0..3 {
            cx.update(|w, cx| w.draw(cx).clear(cx));
        }
        nova.read_with(cx, |n, cx| {
            let f = n.onboarding.clone().expect("the fold is still settling").read(cx);
            assert!(f.preview.finishing(), "the fold has started");
        });
        for sel in ["onb-go", "onb-demo", "onb-skip", "onb-provider-row-1"] {
            press(cx, sel);
        }
        for _ in 0..3 {
            cx.update(|w, cx| w.draw(cx).clear(cx));
        }
        nova.read_with(cx, |n, cx| {
            let f = n.onboarding.clone().expect("a click inside the fold finishes nothing early").read(cx);
            assert_eq!((f.step, f.provider), (1, Some(0)), "the step and the pick are as Continue left them");
        });
        nova.read_with(cx, |n, _| assert_eq!(n.route, nova_shell::Route::NewThread, "no demo thread opened"));
        past_the_fold(cx);
        let made = mates(&api);
        assert_eq!(made.len(), 1, "exactly one Pilot");
        nova.read_with(cx, |n, _| {
            assert!(n.onboarding.is_none(), "the fold finishes onboarding once");
            assert_eq!(n.route, nova_shell::Route::Dm(made[0].id.clone().into()), "on the Pilot's DM");
        });
        nova_kit::motion::set_virtual_now(None);
    }

    /// At the window minimum the preview's sidebar clips its skeleton rows: every line block lies
    /// inside the sidebar (review finding 4).
    #[gpui::test]
    fn the_preview_sidebar_rows_stay_inside_the_sidebar_at_720(cx: &mut gpui::TestAppContext) {
        let (_api, _nova, cx) = provider_step_with(cx, "onb-720-skel", None, signed_out());
        cx.simulate_resize(gpui::size(gpui::px(720.), gpui::px(480.)));
        draw_at(cx, std::time::Instant::now() + std::time::Duration::from_secs(5));
        let side = bounds(cx, "onb-preview-sidebar");
        for sel in [
            "onb-preview-skel-workspace",
            "onb-preview-skel-nav-0",
            "onb-preview-skel-nav-1",
            "onb-preview-skel-nav-2",
            "onb-preview-skel-direct",
            "onb-preview-skel-devices",
            "onb-preview-skel-account",
        ] {
            let r = bounds(cx, sel);
            assert!(inside(r, side) && r.top() >= side.top() && r.bottom() <= side.bottom(), "{sel} {r:?} stays inside the sidebar {side:?}");
        }
        nova_kit::motion::set_virtual_now(None);
    }

    /// DECISIONS 1: a picked option row inside the card takes no fill — the check icon marks the
    /// pick; the text-1 10% fill is for nav rows (the preview's Pilot row).
    #[test]
    fn a_picked_option_row_has_no_fill() {
        let code = include_str!("onboarding.rs").split("#[cfg(test)]\npub(crate) mod tests").next().unwrap();
        assert!(!code.contains("PICKED_FILL"), "the option rows inside the card take no picked fill");
    }

    /// With nothing picked Continue is inert: the step stays up, no Pilot is made, no DM opens
    /// (review finding 8).
    #[gpui::test]
    fn continue_is_inert_with_nothing_picked(cx: &mut gpui::TestAppContext) {
        let (api, nova, cx) = provider_step_with(cx, "onb-inert", None, signed_out());
        draw_at(cx, std::time::Instant::now() + std::time::Duration::from_secs(5));
        let go = bounds(cx, "onb-go");
        cx.simulate_click(go.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        nova.read_with(cx, |n, cx| {
            assert_eq!(n.route, nova_shell::Route::NewThread, "no DM opened");
            let f = n.onboarding.clone().expect("the step stays up").read(cx);
            assert_eq!((f.step, f.provider), (1, None), "nothing picked: nothing moved");
        });
        assert!(mates(&api).is_empty(), "no Pilot is made");
        nova_kit::motion::set_virtual_now(None);
    }
}
