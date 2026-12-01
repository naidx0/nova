//! The first run's steps on screen: the homepage's sky, and on it one glass panel with the step on screen. Its head is
//! a row of dots and the step's question; its body only that step's controls; its foot the one action, the width of the
//! panel. The panel's top stands still from step to step, and Back is the top bar's word across from Skip setup. Enter
//! goes on, Escape goes back, Tab reaches every control.

use gpui::prelude::FluentBuilder;
use gpui::{div, img, AnyElement, App, AppContext, ElementId, Entity, FocusHandle, Focusable, ImageSource, InteractiveElement, IntoElement, ObjectFit, ParentElement, SharedString, StatefulInteractiveElement, Styled, StyledImage, Window, WindowControlArea};
use nova_kit::controls::{card, spinner, Button, ButtonKind, TextField};
use nova_kit::glass;
use nova_kit::icons::icon;
use nova_kit::typeface::{label, mono, parted, Role};
use nova_kit::units::{hair, radius, sp_2, sp_3, sp_4, sp_6, sp_8, sp_12};
use nova_kit::{u, ActiveTheme};

use super::super::pilot_form;
use super::{accounts, current, folder_name, load, providers, save, thread, Found, Run, Step, MODES};
use crate::pages::settings::{clis, providers as prov};
use nova_data::seq_shell::computer::Grant;
use nova_data::sequence_core::accounts::{AccountRow, ProviderAccounts as Accounts, SignIn as AccountSignIn};

/// The step's type: the question in the page head, the short line and names in the body's roles.
const HEAD: Role = Role::PAGE_HEAD;
const TITLE: Role = Role::BUTTON;
const LINE: Role = Role::MESSAGE;
const SECONDARY: Role = Role::SECONDARY;

const FOCUS_TOPBAR_H: f32 = 52.;
/// Where macOS's window buttons end in the top bar (three, 20 apart and 12 across, the first centred at
/// `LIGHTS_CENTRE`).
const LIGHTS_END: f32 = nova_kit::theme::chrome::LIGHTS_CENTRE.0 + 2. * 20. + 6.;
/// A provider's logo or a row's mark, and the slot it sits in.
const TILE_LOGO: f32 = nova_kit::controls::CHOICE_MARK;
const LEAD_SLOT: f32 = 28.;
/// The panel: compact, as macOS's welcome windows are, and wide enough for the Pilot's row of looks.
const PANEL_W: f32 = 560.;
/// The tallest step's panel at the default text size (the look step, and the sign-in step with a code field): it stands
/// in the middle of the window and every other step hangs from the same top, so the dots stand still and a taller step
/// grows downward.
const STAGE_H: f32 = 408.;
/// The panel's inner air on every side.
const PAD: f32 = sp_12;
/// The panel's width inside its padding, where a step's rows are laid.
const INSIDE: f32 = PANEL_W - 2. * PAD;
/// A row on the glass, as tall as a list row in a macOS sheet.
const ROW_H: f32 = 52.;
/// A step's dot, large enough that where you are reads at a glance, and how faint the others are.
const DOT: f32 = 8.;
const DOT_OFF: f32 = 0.25;
/// How far a step slides as it comes in.
const SLIDE: f32 = 24.;
const ROW_INDENT: f32 = 32.;

/// The one sign-in waiting for a code pasted back from the browser: the sign-in row's own field takes it and hands it
/// to `submit`, never into a transcript, a draft or a log.
struct CodeAsk {
    provider: String,
    url: Option<String>,
    submit: std::rc::Rc<dyn Fn(&str, &mut App) -> Result<(), String>>,
}

#[derive(Default)]
struct CodeWait(Option<CodeAsk>);
impl gpui::Global for CodeWait {}

/// `provider`'s sign-in waits for a code: its row takes it and hands it to `submit`. `url` is the page to open, if any.
pub fn ask_for_code(provider: &str, url: Option<String>, submit: impl Fn(&str, &mut App) -> Result<(), String> + 'static, cx: &mut App) {
    let again = asked_for_code(cx).is_some_and(|a| a.provider == provider);
    cx.default_global::<CodeWait>().0 = Some(CodeAsk { provider: provider.to_string(), url, submit: std::rc::Rc::new(submit) });
    if !again {
        cx.default_global::<Fields>().code = None;
        cx.refresh_windows();
    }
}

/// `provider`'s sign-in ended (signed in, failed or cancelled): its row has no code field again.
pub fn done_with_code(provider: &str, cx: &mut App) {
    if cx.try_global::<CodeWait>().is_some_and(|w| w.0.as_ref().is_some_and(|a| a.provider == provider)) {
        cx.default_global::<CodeWait>().0 = None;
        cx.default_global::<Fields>().code = None;
        cx.refresh_windows();
    }
}

/// Whether the run is waiting on `provider`'s code (a read, for the Settings sign-in's tests).
#[cfg(test)]
pub(crate) fn asking_for_code(provider: &str, cx: &App) -> bool {
    asked_for_code(cx).is_some_and(|a| a.provider == provider)
}

fn asked_for_code(cx: &App) -> Option<&CodeAsk> {
    cx.try_global::<CodeWait>().and_then(|w| w.0.as_ref())
}

/// The run's text fields and the steps' own focus, kept across frames.
#[derive(Default)]
struct Fields {
    name: Option<Entity<TextField>>,
    pilot: Option<Entity<TextField>>,
    code: Option<Entity<TextField>>,
    focus: Option<FocusHandle>,
}
impl gpui::Global for Fields {}

/// The step that came in last, and when: it slides in from the side it was reached from.
struct Moved {
    to: Option<Step>,
    at: std::time::Instant,
    forward: bool,
}
impl gpui::Global for Moved {}

/// A scene's held frame of a step coming in by its action: how far through the motion, 0 to 1.
#[cfg(any(test, feature = "catalog"))]
#[derive(Default)]
pub struct Frame(pub Option<f32>);
#[cfg(any(test, feature = "catalog"))]
impl gpui::Global for Frame {}

/// Whether the steps draw their final frame at once: reduced motion, or a scene drawn at rest.
fn still(cx: &App) -> bool {
    cx.reduce_motion() || nova_kit::motion::resting()
}

/// The step on screen, coming in: it fades in and slides the last `SLIDE` from the side it was reached from, inside a
/// panel that stays put. The one place the steps move, so a kit transition can take its place.
fn step_in(el: gpui::Div, cx: &mut App, window: &mut Window) -> gpui::Div {
    #[cfg(any(test, feature = "catalog"))]
    if let Some(p) = cx.try_global::<Frame>().and_then(|f| f.0) {
        // A staged frame of a step coming in, held where it is (the motion's shots).
        let p = nova_kit::motion::ease::STEP.curve.apply(p);
        return div().w_full().debug_selector(|| "first-step-arriving".into()).child(el.opacity(p).relative().left(u((1. - p) * SLIDE)));
    }
    let Some(m) = cx.try_global::<Moved>() else { return el };
    if still(cx) {
        return el;
    }
    let tr = nova_kit::motion::Transition::start_at(nova_kit::motion::ease::STEP, m.at);
    let dir = if m.forward { 1. } else { -1. };
    let p = tr.tick(window, cx).clamp(0., 1.);
    let el = el.opacity(p).relative().left(u(dir * (1. - p) * SLIDE));
    if tr.active() {
        // On a wrapper: an element carries one selector, and the step keeps its own.
        div().w_full().debug_selector(|| "first-step-arriving".into()).child(el)
    } else {
        el
    }
}

/// Notes the step on screen: a new one starts its way in and takes the focus (its field, else the steps' own).
fn arrive(at: Option<Step>, window: &mut Window, cx: &mut App) {
    let was = cx.try_global::<Moved>().map(|m| m.to);
    if was == Some(at) {
        return;
    }
    let now = nova_kit::motion::now();
    // The first step of a run draws at rest: only a step reached by its action or Back moves.
    let (at_time, forward) = match was {
        None => (now.checked_sub(std::time::Duration::from_secs(2)).unwrap_or(now), true),
        Some(w) => (now, w.is_none_or(|w| at.is_some_and(|a| a > w))),
    };
    cx.set_global(Moved { to: at, at: at_time, forward });
    let target = match at {
        Some(Step::You) => cx.try_global::<Fields>().and_then(|f| f.name.clone()).map(|f| f.focus_handle(cx)),
        Some(Step::Pilot) => cx.try_global::<Fields>().and_then(|f| f.pilot.clone()).map(|f| f.focus_handle(cx)),
        _ => None,
    };
    let target = target.or_else(|| cx.try_global::<Fields>().and_then(|f| f.focus.clone()));
    if let Some(h) = target {
        window.defer(cx, move |w, cx| w.focus(&h, cx));
    }
}

/// A step's text field: Enter in it goes on and Escape goes back, as they do anywhere on the step.
fn field(placeholder: &'static str, text: Option<&str>, cx: &mut App) -> Entity<TextField> {
    let text = text.map(str::to_string);
    cx.new(|cx| {
        let mut f = TextField::new(placeholder, Role::BODY, cx);
        if let Some(t) = text {
            f.set_text(t, cx);
        }
        f.on_submit(|_, _, cx| next(cx));
        f.on_cancel(|_, cx| back(cx));
        f
    })
}

/// The name field, seeded with the name the run holds, else the computer's.
fn name_field(run: &Run, cx: &mut App) -> Entity<TextField> {
    if let Some(f) = cx.try_global::<Fields>().and_then(|f| f.name.clone()) {
        return f;
    }
    let seed = run.name.clone().unwrap_or_else(|| nova_kit::platform::me().name);
    let f = field("Your name", Some(&seed), cx);
    cx.default_global::<Fields>().name = Some(f.clone());
    f
}

/// The Pilot's name field, seeded with the name the run holds.
fn pilot_field(run: &Run, cx: &mut App) -> Entity<TextField> {
    if let Some(f) = cx.try_global::<Fields>().and_then(|f| f.pilot.clone()) {
        return f;
    }
    let f = field("Its name", run.pilot.as_deref(), cx);
    cx.default_global::<Fields>().pilot = Some(f.clone());
    f
}

fn typed(f: Option<Entity<TextField>>, cx: &App) -> Option<String> {
    f.map(|f| f.read(cx).text().trim().to_string())
}

/// What the fields hold now, written into the run (Back keeps what was typed, as the action does).
fn take_fields(run: &mut Run, cx: &App) {
    let fields = cx.try_global::<Fields>();
    match run.at {
        Some(Step::You) => {
            if let Some(n) = typed(fields.and_then(|f| f.name.clone()), cx) {
                run.name = Some(n);
            }
        }
        Some(Step::Pilot) => {
            if let Some(n) = typed(fields.and_then(|f| f.pilot.clone()), cx) {
                run.pilot = Some(n);
            }
        }
        _ => {}
    }
}

/// Reads the run, lets `f` change it, saves it and redraws. The run that ends here (the last action or Skip setup) is
/// finished: the Pilot hired, the guide let go, and the app shown where the run left it.
fn change(cx: &mut App, f: impl FnOnce(&mut Run, &mut App)) {
    let Some(api) = nova_data::api(cx) else { return };
    let found = providers(cx);
    let Some(mut run) = ({
        let Ok(s) = api.store.lock() else { return };
        thread(&s).map(|_| load(&s, found))
    }) else {
        return;
    };
    let open = run.at.is_some();
    let was = run.at;
    f(&mut run, cx);
    if open && run.at.is_none() {
        match super::finish(&api, &run) {
            Ok(hired) => {
                if let Ok(s) = api.store.lock() {
                    let _ = save(&s, &run);
                }
                end(hired, cx);
            }
            Err(e) => {
                // The run stays on its step, so a taken name can be changed.
                run.at = was;
                if let Ok(s) = api.store.lock() {
                    let _ = save(&s, &run);
                }
                nova_kit::overlays::toast(nova_kit::overlays::Toast::error(e), cx);
            }
        }
    } else if let Ok(s) = api.store.lock() {
        let _ = save(&s, &run);
    }
    cx.refresh_windows();
}

/// The run ended: the hired Pilot's chat opens (else a new chat) once the press is done, and the sky's plates are let go.
fn end(hired: Option<String>, cx: &mut App) {
    cx.set_global(Fields::default());
    cx.defer(move |cx| {
        let Some(w) = cx.active_window().or_else(|| cx.windows().first().copied()) else { return };
        let _ = w.update(cx, |_, window, cx| {
            super::super::onboarding::preview::free(window);
            let more = cx.try_global::<OtherApps>().is_some_and(|o| o.more);
            let route = if more { nova_shell::Route::SettingsPage("agents".into()) } else { hired.map_or(nova_shell::Route::NewThread, |p| nova_shell::Route::Dm(p.into())) };
            crate::pages::settings::navigate(route, window, cx);
        });
    });
}

/// The step's action: its answer is taken (the providers signed in, the name saved to the profile), and the run goes on.
fn next(cx: &mut App) {
    let held = accounts(cx);
    if let Some(run) = current(cx).filter(|r| r.at == Some(Step::SignIn)) {
        // A CLI signed in through its own login is saved as the account the run added for it.
        let to_save: Vec<String> = run.providers.iter().filter(|p| !connects(&p.provider) && added(&p.provider, &held, cx)).map(|p| p.provider.clone()).collect();
        for kind in &to_save {
            prov::save_probed_default(kind, cx);
        }
        if !to_save.is_empty() {
            super::forget();
        }
    }
    let held = accounts(cx);
    change(cx, move |run, cx| {
        take_fields(run, cx);
        if !run.answered() {
            return;
        }
        match run.at {
            Some(Step::SignIn) => {
                let signed: Vec<String> = run.providers.iter().filter(|p| added(&p.provider, &held, cx)).map(|p| p.provider.clone()).collect();
                run.signed(signed);
            }
            Some(Step::You) => super::save_my_name(run.name.as_deref().unwrap_or_default()),
            _ => {}
        }
        cx.default_global::<CodeWait>().0 = None;
        run.next();
    });
}

/// Back: the step before, every answer kept.
fn back(cx: &mut App) {
    change(cx, |run, cx| {
        take_fields(run, cx);
        cx.default_global::<CodeWait>().0 = None;
        run.back();
    });
}

/// Skip setup: the run ends where it stands, with what it has.
fn skip(cx: &mut App) {
    cx.default_global::<CodeWait>().0 = None;
    change(cx, |run, cx| {
        take_fields(run, cx);
        run.skip_setup();
    });
}

/// The focused first run: one step's panel on the sky. Once finished or skipped, the full app shell takes over.
pub fn focused_view(thread_id: i64, window: &mut Window, cx: &mut App) -> AnyElement {
    focused_view_at(thread_id, None, window, cx)
}

/// `width` is a shot canvas width when one is drawn smaller than the OS window.
pub fn focused_view_at(_thread_id: i64, width: Option<f32>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let night = t.mode == nova_kit::theme::Mode::Dark;
    let run = current(cx);
    let focus = match cx.try_global::<Fields>().and_then(|f| f.focus.clone()) {
        Some(h) => h,
        None => {
            let h = cx.focus_handle();
            cx.default_global::<Fields>().focus = Some(h.clone());
            h
        }
    };
    if let Some(r) = &run {
        // The fields exist before the step that takes their focus arrives.
        match r.at {
            Some(Step::You) => drop(name_field(r, cx)),
            Some(Step::Pilot) => drop(pilot_field(r, cx)),
            _ => {}
        }
    }
    arrive(run.as_ref().and_then(|r| r.at), window, cx);
    let skip_btn = Button::setting(ElementId::Name("first-skip-setup".into()), "Skip setup", ButtonKind::Text).large().on_click(|_, _, cx| skip(cx));
    // Back mirrors Skip setup: the same word button, on the left, from the second step on.
    let back_btn = run.as_ref().and_then(|r| r.previous()).map(|_| {
        let b = Button::setting(ElementId::Name("first-back".into()), "Back", ButtonKind::Text).large().on_click(|_, _, cx| back(cx));
        div().debug_selector(|| "first-back".into()).child(b)
    });
    let lights = if nova_kit::platform::is_mac() { LIGHTS_END } else { 0. };
    // The dots and the panel's question say where you are: the bar holds only the window's buttons, Back and Skip setup.
    let top = div()
        .h(u(FOCUS_TOPBAR_H))
        .w_full()
        .flex_none()
        .px(u(sp_4))
        .flex()
        .items_center()
        .child(div().flex_none().w(u(lights)).h_full())
        .children(back_btn)
        .child(div().flex_1().h_full().window_control_area(WindowControlArea::Drag))
        .child(div().debug_selector(|| "first-skip-setup".into()).child(skip_btn));
    let panel = run.as_ref().filter(|r| r.at.is_some()).map(|r| step_panel(r, night, window, cx));
    let own = focus.clone();
    // The panel's top is pinned where the tallest step stands in the middle of the window, so the dots and the question
    // stay put as the steps change and a step grows downward; a window shorter than the step scrolls it from its top.
    let h = f32::from(window.viewport_size().height) / nova_kit::units::zoom();
    let lift = ((h - 2. * FOCUS_TOPBAR_H - STAGE_H) / 2. - sp_8).max(0.);
    let middle = div()
        .id("first-step-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .child(div().flex_none().w_full().px(u(sp_8)).pt(u(lift)).pb(u(FOCUS_TOPBAR_H)).flex().flex_col().items_center().children(panel));
    // The homepage's plate, day in light and night in dark: one texture, nothing shaded live, over its own colour while
    // it decodes.
    let sky = super::super::onboarding::preview::paint(night).map(|plate| {
        let sel = if night { "first-sky-night" } else { "first-sky-day" };
        div().debug_selector(move || sel.into()).absolute().left_0().top_0().size_full().child(img(ImageSource::Render(plate)).size_full().object_fit(ObjectFit::Cover))
    });
    div()
        .debug_selector(|| "first-run-focus".into())
        .key_context("FirstRun")
        .track_focus(&focus)
        .on_key_down(move |e: &gpui::KeyDownEvent, window, cx| {
            let k = &e.keystroke;
            // The steps' own focus only: a focused choice takes Enter as its pick, a field as its submit.
            if k.modifiers.modified() || !own.is_focused(window) {
                return;
            }
            match k.key.as_str() {
                "enter" => next(cx),
                "escape" => back(cx),
                _ => return,
            }
            cx.stop_propagation();
        })
        .relative()
        .size_full()
        .when_some(width, |d, w| d.w(u(w)))
        .overflow_hidden()
        .bg(nova_kit::sky::ground(night))
        .children(sky)
        .child(div().relative().size_full().flex().flex_col().child(top).child(div().debug_selector(|| "first-steps".into()).flex_1().min_h_0().flex().flex_col().child(middle)))
        .into_any_element()
}

/// The progress: a dot per step, the one on screen in ink.
fn progress(i: usize, t: &nova_kit::Theme) -> gpui::Div {
    let dots = (0..Step::ALL.len()).map(|n| {
        let sel = format!("first-dot-{n}:{}", if n == i { "on" } else { "off" });
        div().debug_selector(move || sel).size(u(DOT)).rounded_full().bg(if n == i { t.text1 } else { t.text1.opacity(DOT_OFF) })
    });
    div().debug_selector(|| "first-progress".into()).flex().items_center().gap(u(sp_3)).children(dots)
}

/// The step's panel of glass: the dots and its question, its controls, and its foot with the one action.
fn step_panel(run: &Run, night: bool, window: &mut Window, cx: &mut App) -> gpui::Div {
    let t = cx.theme().clone();
    let at = run.at.unwrap_or(Step::SignIn);
    let i = run.index().unwrap_or(0);
    let head = card::title_detail(label(at.heading(), HEAD, t.text1).debug_selector(|| "first-heading".into()), at.line().map(|l| label(l, LINE, t.text2))).w_full().items_center();
    let key = at.key();
    let body = div().debug_selector(move || format!("first-step:{key}")).w_full().flex().flex_col().gap(u(sp_8)).child(head).child(controls(at, run, night, window, cx));
    let body = step_in(body, cx, window);
    // The action is live from what the step's fields hold now, typed or not yet taken.
    let mut now = run.clone();
    take_fields(&mut now, cx);
    let answered = now.answered();
    let go = glass::action("first-next", at.action(), answered, |_, _, cx| next(cx), cx);
    let foot = div().debug_selector(|| "first-foot".into()).w_full().child(div().debug_selector(move || format!("first-next:{}", if answered { "on" } else { "off" })).w_full().child(go));
    glass::panel(night)
        .debug_selector(|| "first-card".into())
        .flex_none()
        .w_full()
        .max_w(u(PANEL_W))
        .my(u(sp_8))
        .p(u(PAD))
        .flex()
        .flex_col()
        .items_center()
        .gap(u(sp_8))
        .overflow_hidden()
        .child(progress(i, &t))
        .child(body)
        .child(foot)
}

/// The step's controls.
fn controls(at: Step, run: &Run, night: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    match at {
        Step::SignIn => sign_in(run, night, window, cx),
        Step::You => pilot_form::framed("first-name", name_field(run, cx), cx).into_any_element(),
        Step::Pilot => pilot_step(run, cx),
        Step::Look => look_step(run, window, cx),
        Step::Model => model_step(run, night, window, cx),
        Step::Folder => folder(run, night, cx),
        Step::Computer => computer(night, window, cx),
        Step::Ready => ready(run, night, cx),
    }
}

/// A group of rows on the glass: one card in light and dark alike, a hairline between its rows. Its ground is the night
/// glass's well, a touch lighter than the glass; on the day glass the same step in ink.
fn group(sel: &'static str, rows: Vec<gpui::Div>, night: bool, t: &nova_kit::Theme) -> gpui::Div {
    let hairline = glass::colour(glass::of(night).hair);
    let last = rows.len().saturating_sub(1);
    let rows = rows.into_iter().enumerate().map(|(i, r)| r.when(i < last, |d| d.border_b(hair(1.)).border_color(hairline)));
    let ground = glass::well(night).or_else(|| glass::well(true).map(|w| t.text1.opacity(w.a)));
    let state = if ground.is_some_and(|g| g.a > 0.) { "card" } else { "open" };
    div().debug_selector(move || format!("{sel}:{state}")).w_full().rounded(u(radius::GROUP)).when_some(ground, |d, w| d.bg(w)).flex().flex_col().children(rows)
}

/// One row on the glass: its lead, its name (and a line under it), and what sits at its end.
fn glass_row(sel: String, lead: AnyElement, name: impl Into<SharedString>, line: Option<SharedString>, end: Option<AnyElement>, t: &nova_kit::Theme) -> gpui::Div {
    let line_sel = format!("{sel}-line");
    div()
        .debug_selector(move || sel)
        .w_full()
        .min_h(u(ROW_H))
        .px(u(sp_6))
        .flex()
        .items_center()
        .gap(u(sp_4))
        .child(div().flex_none().size(u(LEAD_SLOT)).flex().items_center().justify_center().child(lead))
        .child(div().flex_1().min_w_0().child(card::title_detail(label(name.into(), TITLE, t.text1), line.map(|l| label(l, SECONDARY, t.text2).debug_selector(move || line_sel)))))
        .children(end.map(|e| div().flex_none().flex().items_center().gap(u(sp_2)).child(e)))
}

/// Shape `i` in colour `c`: the face its Pilot is hired with.
fn draw_look() -> pilot_form::DrawLook {
    std::rc::Rc::new(|i, c, size, surface, cx| {
        use crate::pages::settings::marks;
        let spec = super::look_in(i, c);
        marks::draw_mark(spec, size, marks::ink(&spec, cx), surface)
    })
}

/// The run's Pilot in its chosen look and colour, at `size`.
fn face(run: &Run, size: f32, surface: gpui::Hsla, cx: &App) -> AnyElement {
    use crate::pages::settings::marks;
    let spec = super::look_spec(run);
    marks::draw_mark(spec, size, marks::ink(&spec, cx), surface)
}

/// The run's Pilot as the one Pilot form's parts draw it.
pub(super) fn shape(run: &Run, cx: &mut App) -> pilot_form::Shape {
    let agent = run.default.clone().map(|id| {
        let name = run.providers.iter().find(|p| p.provider == id).map_or_else(|| id.clone(), |p| p.name.clone());
        (id, name)
    });
    pilot_form::Shape {
        prefix: "first",
        name: pilot_field(run, cx),
        looks: nova_kit::marks::Shape::ALL.len(),
        look: run.look.unwrap_or(0),
        draw: draw_look(),
        colour: run.colour.unwrap_or(pilot_form::palette()[0]),
        modes: &MODES,
        mode: run.mode.clone(),
        agent,
        model: run.model.clone(),
    }
}

/// Where the form's parts hand their changes: into the run. A model on another provider keeps an access that provider
/// offers.
pub(super) fn on() -> pilot_form::On {
    use std::rc::Rc;
    pilot_form::On {
        look: Rc::new(|i, cx| change(cx, move |r, cx| {
            take_fields(r, cx);
            r.look = Some(i);
        })),
        colour: Rc::new(|c, cx| change(cx, move |r, cx| {
            take_fields(r, cx);
            r.colour = Some(c);
        })),
        mode: Rc::new(|k, cx| change(cx, move |r, cx| {
            take_fields(r, cx);
            r.mode = Some(k.to_string());
        })),
        model: Rc::new(|a, m, cx| {
            let offered = super::provider_modes(&a, cx);
            change(cx, move |r, cx| {
                take_fields(r, cx);
                r.pick_model(a, m);
                r.mode = Some(super::mode_kept(r.mode.as_deref(), &offered).to_string());
            })
        }),
    }
}

/// A step's controls, one under another, each centred in the panel.
fn centred(parts: Vec<AnyElement>) -> AnyElement {
    div().w_full().flex().flex_col().items_center().gap(u(sp_8)).children(parts).into_any_element()
}

/// The Pilot's name: the Pilot as it will look, over its name.
fn pilot_step(run: &Run, cx: &mut App) -> AnyElement {
    let s = shape(run, cx);
    centred(vec![pilot_form::bare_face(&s, cx).into_any_element(), pilot_form::name_field(&s, cx).into_any_element()])
}

/// Its look and colour, under the Pilot as it will look.
fn look_step(run: &Run, window: &mut Window, cx: &mut App) -> AnyElement {
    let (s, on) = (shape(run, cx), on());
    let face = pilot_form::bare_face(&s, cx).into_any_element();
    let looks = pilot_form::look_tiles(&s, &on, Some(INSIDE), window, cx).into_any_element();
    let colours = pilot_form::colour_dots(&s, &on, Some(INSIDE), window, cx).into_any_element();
    centred(vec![face, looks, colours])
}

/// The providers the model step's menu offers whether or not they are signed in: every one the run lists here (on this
/// computer, once the coding apps are checked), never one the first run leaves out.
fn model_offer(run: &Run, cx: &mut App) -> Vec<Found> {
    let installed: Option<Vec<String>> = clis::clis(cx).filter(|e| e.read(cx).checked).map(|e| e.read(cx).list.iter().filter(|c| c.installed()).map(|c| c.kind.clone()).collect());
    run.providers.iter().filter(|p| !NOT_OFFERED.contains(&p.provider.as_str()) && installed.as_ref().is_none_or(|i| i.contains(&p.provider) || p.found)).cloned().collect()
}

/// Its model, then the access the model's provider offers (each provider's CLI has its own modes). The menu offers every
/// provider the run lists (Max, Dec 1: "we want them to choose if they want to use those tools"); a model from one not
/// signed in yet brings that provider's own sign-in row onto this step, so the person signs in here and carries on.
fn model_step(run: &Run, night: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let (s, on) = (shape(run, cx), on());
    let offer = model_offer(run, cx);
    let offered = run.default.as_deref().map_or_else(|| MODES.to_vec(), |p| super::provider_modes(p, cx));
    let mode = super::mode_kept(run.mode.as_deref(), &offered);
    // Nothing signed in on the first step: the menu still opens, on the first provider offered.
    let agent = s.agent.clone().or_else(|| offer.first().map(|p| (p.provider.clone(), p.name.clone())));
    let kinds = std::rc::Rc::new(offer.iter().map(|p| p.provider.clone()).collect());
    let model = pilot_form::model_select("first", agent, s.model.clone(), Some(kinds), on.model.clone(), window, cx);
    let access = pilot_form::access_pills("first", &offered, Some(mode), on.mode.clone(), true, window, cx).into_any_element();
    let mut parts = vec![model];
    let held = accounts(cx);
    if let Some(p) = run.default.as_ref().and_then(|d| run.providers.iter().find(|p| &p.provider == d)).filter(|p| !added(&p.provider, &held, cx)) {
        let row = sign_in_row(p, &held, window, cx);
        let t = cx.theme().clone();
        parts.push(group("first-model-sign-in", vec![row], night, &t).into_any_element());
    }
    parts.push(access);
    centred(parts)
}

/// The folder step: the folder the Pilot works in (the default until another is chosen), and Change, the OS's picker.
fn folder(run: &Run, night: bool, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let home = crate::pages::settings::setup::home(cx);
    let path = run.folder.clone().or_else(|| nova_data::default_folder_path().map(|p| p.to_string_lossy().into_owned())).unwrap_or_default();
    let name = if path.is_empty() { nova_data::DEFAULT_FOLDER_NAME.to_string() } else { folder_name(&path) };
    let place = std::path::Path::new(&path).parent().map(|p| crate::pages::settings::memory::tilde(p, &home)).filter(|p| !p.is_empty());
    let change = Button::secondary("first-folder-change", "Change").on_click(|_, _, cx| choose_folder(cx));
    let end = div().debug_selector(|| "first-folder-change".into()).child(change).into_any_element();
    let sel = format!("first-folder:{}", if run.folder.is_some() { "chosen" } else { "default" });
    let row = glass_row(sel, icon("folder", TILE_LOGO, t.text2).into_any_element(), name, place.map(SharedString::from), Some(end), &t);
    group("first-folder-rows", vec![row], night, &t).into_any_element()
}

/// Asks the OS for a folder; the one it gives is where the Pilot works.
fn choose_folder(cx: &mut App) {
    let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Choose".into()) });
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = rx.await else { return };
        let Some(p) = paths.into_iter().next() else { return };
        let p = p.to_string_lossy().into_owned();
        let _ = cx.update(|cx| change(cx, move |run, _| run.folder = Some(p)));
    })
    .detach();
}

/// What the Pilot can use on this computer: on macOS the two permissions computer use needs, each one press to its list
/// in System Settings, and the person's own Chrome, one press to choose it and attach it in the background. Each row is
/// the state Settings > Tools draws: a permission turns done when the app comes back to the front, Chrome when they
/// allow. Nothing here is asked for: Continue leaves it all as it was.
fn computer(night: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    use crate::pages::settings::{browser, tools};
    let t = cx.theme().clone();
    tools::note_front(window);
    let mut rows: Vec<gpui::Div> = vec![github_row(cx)];
    rows.extend(tools::grants().into_iter().map(|(g, missing)| grant_row(g, missing, cx)));
    if let Some((y, done, line, busy)) = browser::first_run_yours(cx) {
        let address = browser::needs_address(&y, done).then(|| browser::address("first-chrome", &y, cx));
        rows.push(chrome_row(y.name, done, line, busy, address, window, cx));
    }
    group("first-computer-rows", rows, night, &t).into_any_element()
}

/// The permissions whose list in System Settings was opened from the computer step: Screen Recording's then offers
/// Reopen.
#[derive(Default)]
struct Opened(Vec<Grant>);
impl gpui::Global for Opened {}

/// Scenes and tests: Screen Recording's list was opened from the computer step.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_opened(cx: &mut App) {
    cx.default_global::<Opened>().0.push(Grant::ScreenRecording);
}

/// Scenes: the sign-in step's Other list open.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_other(cx: &mut App) {
    cx.set_global(OtherApps { open: true, more: false });
}

/// A permission's row: its list's name, and Open (that list in System Settings) until macOS gives it. Screen Recording,
/// once opened, offers Reopen instead: macOS reads it only as the app opens, and the run reopens on this step.
fn grant_row(g: Grant, missing: bool, cx: &mut App) -> gpui::Div {
    let t = cx.theme().clone();
    let (name, url) = crate::pages::settings::tools::grant_link(g);
    let slug = name.to_lowercase().replace(' ', "-");
    let lead = icon(if g == Grant::Accessibility { "pointer" } else { "monitor" }, TILE_LOGO, t.text2).into_any_element();
    let opened = cx.try_global::<Opened>().is_some_and(|o| o.0.contains(&g));
    let end = if !missing {
        let s = format!("first-grant-{slug}-done");
        div().debug_selector(move || s).child(icon("check", 16., t.ok)).into_any_element()
    } else if g == Grant::ScreenRecording && opened {
        let s = format!("first-grant-{slug}-reopen");
        let go = Button::setting(ElementId::Name(s.clone().into()), "Reopen", ButtonKind::Secondary).large().on_click(|_, _, cx| cx.restart());
        div().debug_selector(move || s).child(go).into_any_element()
    } else {
        let s = format!("first-grant-{slug}-open");
        let go = Button::setting(ElementId::Name(s.clone().into()), "Open", ButtonKind::Secondary).large().icon("external").on_click(move |_, _, cx| {
            cx.default_global::<Opened>().0.push(g);
            cx.open_url(url);
            cx.refresh_windows();
        });
        div().debug_selector(move || s).child(go).into_any_element()
    };
    glass_row(format!("first-grant-{slug}:{}", if missing { "missing" } else { "done" }), lead, name, None, Some(end), &t)
}

/// GitHub, first on the computer step (Max: "log into the GitHub account on your phone or your Mac or your other
/// device, and you're in"): Sign in is one press; the code then shows with Copy code and open GitHub, one press for
/// both, as on Profile; once GitHub says yes the row is done and this computer links to the person's others there.
/// Signed out it has no line under it, only why a sign-in failed. Continue skips it and turns nothing on.
fn github_row(cx: &mut App) -> gpui::Div {
    use crate::pages::settings::github;
    let t = cx.theme().clone();
    let (signed_in, user) = crate::pages::settings::github_now(cx);
    let (starting, waiting, failed) = github::app_flow(cx);
    let lead = || nova_kit::logos::logo("GitHub", TILE_LOGO, &t).map_or_else(|| icon("git-branch", TILE_LOGO, t.text2).into_any_element(), IntoElement::into_any_element);
    if signed_in == Some(true) {
        let end = div().debug_selector(|| "first-github-done".into()).child(icon("check", 16., t.ok)).into_any_element();
        return glass_row("first-github:done".into(), lead(), "GitHub", user.map(|u| SharedString::from(format!("@{}", u.login))), Some(end), &t);
    }
    if let Some(p) = waiting {
        let code = p.user_code.clone();
        let open = Button::setting(ElementId::Name("first-github-open-btn".into()), "Copy code and open GitHub", ButtonKind::Secondary).large().on_click(move |_, _, cx| github::app_open(&p, cx));
        let cancel = Button::quiet_text(ElementId::Name("first-github-cancel-btn".into()), "Cancel").on_click(|_, _, cx| github::app_cancel(cx));
        let end = div()
            .flex()
            .items_center()
            .gap(u(sp_4))
            .child(div().debug_selector(|| "first-github-cancel".into()).child(cancel))
            .child(div().debug_selector(|| "first-github-open".into()).child(open))
            .into_any_element();
        return glass_row("first-github:waiting".into(), lead(), code, Some("Enter it on GitHub".into()), Some(end), &t);
    }
    let end = (signed_in == Some(false)).then(|| {
        let word = if starting { "Starting" } else if failed.is_some() { "Try again" } else { "Sign in" };
        let go = Button::setting(ElementId::Name("first-github-sign-in-btn".into()), word, ButtonKind::Secondary).large().on_click(|_, _, cx| github::app_start_linking(cx));
        div().debug_selector(|| "first-github-sign-in".into()).child(go).into_any_element()
    });
    glass_row("first-github:off".into(), lead(), "GitHub", failed.map(SharedString::from), end, &t)
}

/// The person's own Chrome: Connect chooses it, opens its remote debugging page and attaches in the background the
/// moment it listens; the line says what Chrome needs from them (turn it on, then Allow), and the row is done once they
/// allow. While its switch is off, its page's address sits under the row with Copy ([`browser::address`]): Chrome takes
/// that address only from its own address bar, so the person always has it in hand.
fn chrome_row(name: &str, done: bool, line: Option<String>, busy: bool, address: Option<AnyElement>, window: &mut Window, cx: &mut App) -> gpui::Div {
    let t = cx.theme().clone();
    let state = if done { "done" } else if busy { "waiting" } else { "off" };
    let end = if done {
        div().debug_selector(|| "first-chrome-done".into()).child(icon("check", 16., t.ok)).into_any_element()
    } else if busy {
        div().debug_selector(|| "first-chrome-spinner".into()).child(spinner(14., t.text3, window, cx)).into_any_element()
    } else {
        let go = Button::setting(ElementId::Name("first-chrome-connect".into()), "Connect", ButtonKind::Secondary).large().on_click(|_, w, cx| crate::pages::settings::browser::use_yours(w, cx));
        div().debug_selector(|| "first-chrome-connect".into()).child(go).into_any_element()
    };
    let line = line.filter(|_| !done).map(SharedString::from);
    let row = glass_row(format!("first-chrome:{state}"), icon("globe", TILE_LOGO, t.text2).into_any_element(), format!("Your {name}"), line, Some(end), &t);
    div().w_full().flex().flex_col().child(row).children(address.map(|a| div().px(u(sp_6)).pb(u(sp_4)).child(div().pl(u(ROW_INDENT)).child(a))))
}

/// The last look: what the run set up, a row each, before the app.
fn ready(run: &Run, night: bool, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let value = |text: String| parted(text, SECONDARY, t.text2).into_any_element();
    let mut rows = vec![];
    for p in run.providers.iter().filter(|p| run.picked.contains(&p.provider)) {
        let lead = nova_kit::logos::logo(&p.name, TILE_LOGO, &t).map_or_else(|| icon("terminal", TILE_LOGO, t.text2).into_any_element(), IntoElement::into_any_element);
        rows.push(glass_row(format!("first-ready-{}", p.provider), lead, p.name.clone(), None, Some(icon("check", TILE_LOGO, t.ok).into_any_element()), &t));
    }
    rows.push(glass_row("first-ready-name".into(), icon("user", TILE_LOGO, t.text2).into_any_element(), "Name", None, Some(value(run.name.clone().unwrap_or_default())), &t));
    let agent = run.default.clone().unwrap_or_default();
    let model = run.model.clone().unwrap_or_else(|| super::DEFAULT_MODEL.into());
    let word = super::models(&agent).into_iter().find(|(m, _)| *m == model).map_or(model, |(_, l)| l);
    let word = crate::pages::settings::threads::button_word(&word);
    let runs = match super::mode(run) {
        Some(m) => format!("{word}{}{}", nova_kit::typeface::SEP, m.1),
        None => word,
    };
    rows.push(glass_row("first-ready-pilot".into(), face(run, LEAD_SLOT, t.bg, cx), run.pilot.clone().unwrap_or_default(), None, Some(value(runs)), &t));
    let folder = run.folder.as_deref().map_or_else(|| nova_data::DEFAULT_FOLDER_NAME.to_string(), folder_name);
    rows.push(glass_row("first-ready-folder".into(), icon("folder", TILE_LOGO, t.text2).into_any_element(), "Folder", None, Some(value(folder)), &t));
    group("first-ready-rows", rows, night, &t).into_any_element()
}

/// The coding apps most people use, in this order, on the sign-in step; the rest are under Other.
const COMMON: [&str; 3] = ["antigravity", "codex", "claude"];

/// Never offered on the first run: Cursor's own agent (Grok Build is the `grok` entry).
const NOT_OFFERED: [&str; 1] = ["cursor"];

/// Other's order after the apps on this computer: the most used first; any other app follows in the registry's order.
const POPULAR: [&str; 6] = ["grok", "devin", "pi", "opencode", "kiro", "fx"];

/// How many apps Other lists (Max: "around 3-5"); more than that, and its last row is More in Settings. Three keep
/// Continue on a 900 px window with Other open.
const OTHER_MAX: usize = 3;

/// The sign-in step's Other: whether its list is open, and whether More in Settings was taken (Settings > Coding apps
/// opens when the run ends).
#[derive(Default)]
struct OtherApps {
    open: bool,
    more: bool,
}
impl gpui::Global for OtherApps {}

/// The sign-in step: a row per common app and any other signed in here, each with its real state (a spinner while it
/// is checked) and its own end (Sign in, Retry with the install command, or the check); then Other, which opens the
/// rest as the same rows, the ones found on this computer first.
fn sign_in(run: &Run, night: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let held = accounts(cx);
    let open = cx.try_global::<OtherApps>().is_some_and(|o| o.open);
    let common = COMMON.iter().filter_map(|k| run.providers.iter().find(|p| p.provider == *k));
    let more = run.providers.iter().filter(|p| !COMMON.contains(&p.provider.as_str()) && !NOT_OFFERED.contains(&p.provider.as_str()) && added(&p.provider, &held, cx));
    let shown: Vec<Found> = common.chain(more).cloned().collect();
    let mut rows: Vec<_> = shown.iter().map(|p| sign_in_row(p, &held, window, cx)).collect();
    // Other: the coding apps Settings > Coding apps lists, by the same index, so each row ends in Settings' control.
    let (list, loading) = match clis::clis(cx) {
        Some(e) if e.read(cx).checked => (e.read(cx).list.clone(), false),
        Some(_) => (clis::known(), true),
        None => (clis::known(), false),
    };
    let here = |c: &clis::Cli| c.installed() || run.providers.iter().any(|p| p.provider == c.kind && p.found);
    let rank = |k: &str| POPULAR.iter().position(|p| *p == k).unwrap_or(POPULAR.len());
    let mut rest: Vec<(usize, &clis::Cli)> = list.iter().enumerate().filter(|(_, c)| !COMMON.contains(&c.kind.as_str()) && !NOT_OFFERED.contains(&c.kind.as_str()) && !shown.iter().any(|s| s.provider == c.kind)).collect();
    nova_data::sequence_core::sort::by_key(&mut rest, |(_, c)| (!here(c), rank(&c.kind)));
    let more = rest.len() > OTHER_MAX;
    rest.truncate(OTHER_MAX);
    if !rest.is_empty() {
        rows.push(other_row(open, cx));
        if open {
            for (i, c) in &rest {
                rows.push(other_app(*i, c, run, &held, loading, window, cx));
            }
            if more {
                rows.push(more_row(cx));
            }
        }
    }
    group("first-sign-in-rows", rows, night, cx.theme()).into_any_element()
}

/// One app under Other. An app the run signs in to, once on this computer, is the tile's own row (Sign in ends in an
/// account here); otherwise it ends in what Settings > Coding apps gives it (Install, Get it, its own Sign in, Connect),
/// or the check once it is set up.
#[allow(clippy::too_many_arguments)]
fn other_app(i: usize, c: &clis::Cli, run: &Run, held: &[Accounts], loading: bool, window: &mut Window, cx: &mut App) -> gpui::Div {
    let sel = format!("first-other-{}", c.kind);
    if let Some(p) = run.providers.iter().find(|p| p.provider == c.kind).filter(|_| c.installed() || loading) {
        return div().debug_selector(move || sel).child(sign_in_row(p, held, window, cx));
    }
    let t = cx.theme().clone();
    let lead = nova_kit::logos::logo(&c.name, TILE_LOGO, &t).or_else(|| nova_kit::logos::logo(&c.kind, TILE_LOGO, &t)).map_or_else(|| icon("terminal", TILE_LOGO, t.text2).into_any_element(), IntoElement::into_any_element);
    let mut ends = crate::pages::settings::developer::setup_ends(i, c, loading, Vec::new(), window, cx);
    if ends.is_empty() && c.installed() {
        let s = format!("first-other-done-{}", c.kind);
        ends.push(div().debug_selector(move || s).child(icon("check", 16., t.ok)).into_any_element());
    }
    let end = div().flex().items_center().gap(u(sp_2)).children(ends).into_any_element();
    glass_row(sel, lead, c.name.clone(), None, Some(end), &t)
}

/// More in Settings: taken, Settings > Coding apps opens when the run ends; the row then holds the check.
fn more_row(cx: &mut App) -> gpui::Div {
    let t = cx.theme().clone();
    let on = cx.try_global::<OtherApps>().is_some_and(|o| o.more);
    let end = if on {
        div().debug_selector(|| "first-other-more-on".into()).child(icon("check", 16., t.ok)).into_any_element()
    } else {
        icon("chevron-right", 14., t.text3).into_any_element()
    };
    let row = glass_row("first-other-more-row".into(), icon("settings", TILE_LOGO, t.text2).into_any_element(), "More in Settings", None, Some(end), &t);
    div().debug_selector(|| "first-other-more".into()).child(row.id("first-other-more").cursor_pointer().on_click(|_, _, cx| {
        let o = cx.default_global::<OtherApps>();
        o.more = !o.more;
        cx.refresh_windows();
    }))
}

/// Other: opens and closes the list of the rest.
fn other_row(open: bool, cx: &mut App) -> gpui::Div {
    let t = cx.theme().clone();
    let end = icon(if open { "chevron-up" } else { "chevron-down" }, 14., t.text3).into_any_element();
    let row = glass_row(format!("first-sign-in-other:{}", if open { "open" } else { "closed" }), icon("plus", TILE_LOGO, t.text2).into_any_element(), "Other", None, Some(end), &t);
    div().debug_selector(|| "first-sign-in-other".into()).child(row.id("first-sign-in-other").cursor_pointer().on_click(|_, _, cx| {
        let o = cx.default_global::<OtherApps>();
        o.open = !o.open;
        cx.refresh_windows();
    }))
}

/// Whether `kind` signs in through Connect (its own home and login, ending in a Nova account) rather than an inline
/// code paste.
fn connects(kind: &str) -> bool {
    nova_data::seq_shell::providers::code_login_args(kind).is_none() && nova_data::seq_shell::providers::login_args(kind).is_some()
}

/// The signed-in Nova account the run added for `kind`.
fn added_account(kind: &str, accounts: &[Accounts]) -> Option<AccountRow> {
    accounts.iter().filter(|p| p.provider == kind).flat_map(|p| p.accounts.iter()).find(|a| a.sign_in == AccountSignIn::SignedIn).cloned()
}

/// Whether `kind` is signed in for real: a Connect provider once Nova holds its signed-in account (a login found on
/// the computer is not one), a code-paste one once its CLI's own status command says so.
fn added(kind: &str, accounts: &[Accounts], cx: &App) -> bool {
    if connects(kind) {
        added_account(kind, accounts).is_some()
    } else {
        prov::probe_row_inline(kind, cx).is_some_and(|r| r.result.auth.status == seq_providers::probe::AuthStatus::Authenticated)
    }
}

/// A provider's row: its logo, its name and real state (Checking with a spinner while its CLI is asked), and Sign in.
pub(super) fn sign_in_row(p: &Found, accounts: &[Accounts], window: &mut Window, cx: &mut App) -> gpui::Div {
    let t = cx.theme().clone();
    let staged = cx.try_global::<super::Staged>().is_some();
    if !staged && nova_data::api(cx).is_some() && prov::probe_row_inline(&p.provider, cx).is_none() && !prov::probe_checking_inline(&p.provider, cx) {
        prov::probe_pick_inline(&p.provider, cx, false);
    }
    let row = prov::probe_row_inline(&p.provider, cx).cloned();
    let checking = prov::probe_checking_inline(&p.provider, cx);
    let installed = row.as_ref().is_some_and(|r| r.result.installed);
    let account = added_account(&p.provider, accounts);
    let signed_in = added(&p.provider, accounts, cx);
    let asked = asked_for_code(cx).is_some_and(|a| a.provider == p.provider);
    let signing = clis::clis(cx).is_some_and(|e| e.read(cx).signing.iter().any(|k| k == &p.provider)) || prov::code_login_active(&p.provider, cx) || prov::connect_running(&p.provider, cx) || asked;

    // Only what the row's spinner, check, code field and Sign in pill do not already say: the account signed in, or why
    // its CLI cannot be used yet. A state is second text, its parts a gap apart; the check at the row's end is the one
    // mark in the done colour.
    let status: Option<(String, gpui::Hsla)> = if let Some(a) = &account {
        // The plan and email of the login just made, not of whatever login the computer already had.
        let text = match &a.identity {
            Some(who) => format!("{}{}{who}", a.state(), nova_kit::typeface::SEP),
            None => a.state(),
        };
        Some((text, t.text2))
    } else if asked || checking || (installed && !signed_in) {
        None
    } else {
        row.as_ref().map(|r| (prov::auth_summary(r), if signed_in { t.text2 } else { t.text3 }))
    };
    let state_sel = format!("first-sign-in-{}-state:{}", p.provider, if signed_in { "signed" } else if checking { "checking" } else { "out" });

    let sel = format!("first-sign-in-{}", p.provider);
    let action: AnyElement = if checking {
        let s = format!("first-sign-in-{}-spinner", p.provider);
        div().debug_selector(move || s).child(spinner(14., t.text3, window, cx)).into_any_element()
    } else if row.is_some() && !installed {
        let k = p.provider.clone();
        let s = format!("first-sign-in-{}-retry", p.provider);
        let retry = Button::setting(ElementId::Name(s.clone().into()), "Retry", ButtonKind::Secondary).large().on_click(move |_, _, cx| prov::probe_pick_inline(&k, cx, true));
        div().debug_selector(move || s).child(retry).into_any_element()
    } else if signed_in {
        let s = format!("first-sign-in-{}-done", p.provider);
        div().debug_selector(move || s).child(icon("check", 16., t.ok)).into_any_element()
    } else if signing {
        let s = format!("first-sign-in-{}-signing", p.provider);
        div().debug_selector(move || s).flex().items_center().gap(u(sp_2)).child(spinner(14., t.text3, window, cx)).child(label("Signing in", SECONDARY, t.text2)).into_any_element()
    } else {
        let kind = p.provider.clone();
        let s = format!("first-sign-in-{}-go", p.provider);
        let go = Button::setting(ElementId::Name(s.clone().into()), "Sign in", ButtonKind::Secondary).large().on_click(move |_, _, cx| {
            if connects(&kind) {
                prov::connect_for_first_run(&kind, cx);
            } else {
                prov::setup_sign_in_inline(&kind, cx);
            }
        });
        div().debug_selector(move || s).child(go).into_any_element()
    };

    let mut wrap = div()
        .debug_selector(move || sel.clone())
        .px(u(sp_6))
        .py(u(sp_4))
        .flex()
        .flex_col()
        .gap(u(sp_2))
        .child(
            div()
                .flex()
                .items_center()
                .gap(u(sp_4))
                .child(div().flex_none().size(u(LEAD_SLOT)).flex().items_center().justify_center().children(nova_kit::logos::logo(&p.name, TILE_LOGO, &t)))
                .child(div().debug_selector(move || state_sel).flex_1().min_w_0().child(card::title_detail(label(p.name.clone(), TITLE, t.text1), status.map(|(text, colour)| parted(text, SECONDARY, colour)))))
                .child(div().flex_none().flex().items_center().child(action)),
        );

    if row.is_some() && !installed {
        if let Some(command) = clis::install_command(&p.provider) {
            let copy_cmd = command.clone();
            let copy_btn = Button::setting(SharedString::from(format!("first-install-copy-{}", p.provider)), "Copy", ButtonKind::Secondary).large().icon("copy").on_click(move |_, _, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_cmd.clone()));
                nova_kit::overlays::toast(nova_kit::overlays::Toast::info("Install command copied"), cx);
            });
            wrap = wrap.child(div().pl(u(ROW_INDENT)).flex().items_center().gap(u(sp_2)).child(div().flex_1().min_w_0().child(mono(command, SECONDARY.size, t.text2))).child(copy_btn));
        }
    }
    if let Some(ask) = asked_for_code(cx).filter(|a| a.provider == p.provider) {
        // The code its login printed goes in the row's own field, never into a chat.
        let url = ask.url.clone();
        let submit = ask.submit.clone();
        let f = match cx.try_global::<Fields>().and_then(|f| f.code.clone()) {
            Some(f) => f,
            None => {
                let f = cx.new(|cx| TextField::new("Paste the code from your browser", Role::BODY, cx).secure());
                cx.default_global::<Fields>().code = Some(f.clone());
                f
            }
        };
        let code = f.clone();
        let send = Button::setting(SharedString::from(format!("first-code-send-{}", p.provider)), "Submit", ButtonKind::Primary).large().on_click(move |_, _, cx| {
            let text = code.read(cx).text().trim().to_string();
            if !text.is_empty() && submit(&text, cx).is_err() {
                nova_kit::overlays::toast(nova_kit::overlays::Toast::error("That code did not work. Copy it again from your browser."), cx);
            }
        });
        wrap = wrap.child(div().pl(u(ROW_INDENT)).flex().items_center().gap(u(sp_3)).child(div().flex_1().min_w_0().child(pilot_form::framed("first-code-field", f, cx))).child(send));
        wrap = wrap.children(url.map(|url| {
            let open = Button::new(SharedString::from(format!("first-code-open-{}", p.provider)), ButtonKind::Text).label("Open sign-in page").large().on_click(move |_, _, cx| cx.open_url(&url));
            div().pl(u(ROW_INDENT)).flex().child(open)
        }));
    } else if let Some(panel) = prov::code_login_panel(&p.provider, cx) {
        wrap = wrap.child(div().pl(u(ROW_INDENT)).child(panel));
    }
    if let Some(line) = prov::connect_line_for(&p.provider, cx).filter(|_| !signed_in) {
        wrap = wrap.child(line);
    }
    wrap
}
