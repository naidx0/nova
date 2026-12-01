//! Foundations (SCREENS 002 to 013): the overlays on fixture data, the pages they sit on in the
//! reference scenes, the onboarding flow and the empty-states sheet.
//!
//! In the running app: Ctrl+K / Cmd+K opens the palette, the sidebar's search icon opens search,
//! its workspace header opens the switcher, Ctrl/Cmd+1..3 switch workspaces, the palette reaches
//! notifications, onboarding, the theme and the spec sheets, onboarding runs on first launch, and
//! toasts report what happened. Scenes use `Route::Foundation(id)`: `stage` opens what that
//! screen shows, at rest.

pub mod composer;
pub mod data;
pub mod first_run;
pub mod goal;
pub mod model_menu;
pub mod notifications;
pub mod onboarding;
pub mod palette;
pub mod picture_corner;
pub mod pilot_form;
pub mod pilot_states;
pub mod project_new;
pub mod shape_candidates;
pub mod settings;
pub mod sidebar_menu;
#[cfg(any(test, feature = "catalog"))]
pub mod stages;
mod spec;
pub mod switcher;
pub mod usage_corner;
pub mod workspace;
#[cfg(test)]
mod grip_tests;
#[cfg(test)]
mod interaction_tests;
#[cfg(test)]
mod sb1928_tests;
#[cfg(test)]
mod sidebar_tests;
#[cfg(test)]
mod tests;

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, AppContext, Div, Entity, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    Pixels, Size, Styled, WeakEntity, Window, WindowControlArea,
};
use nova_kit::overlays::{self, Align, Placement, Side, Toast};
use nova_kit::units::zoom;
use nova_kit::{u, ActiveTheme, Mode};
use nova_shell::{caption_buttons, Chrome, Route};

use super::Page;
use crate::Nova;
use data::{workspaces, Act};
use onboarding::Flow;

/// What overlays ask the app to do.
#[derive(Clone)]
pub struct Actions {
    /// Shortcut labels and device names follow macOS (scenes with mac chrome, or a Mac).
    pub mac: bool,
    pub run: Rc<dyn Fn(Act, &mut Window, &mut App)>,
}

/// The actions of the root view `nova`.
pub fn actions(nova: WeakEntity<Nova>, chrome: Chrome) -> Actions {
    let mac = chrome == Chrome::Mac;
    let run: Rc<dyn Fn(Act, &mut Window, &mut App)> = Rc::new(move |act, window, cx| dispatch(&nova, mac, act, window, cx));
    Actions { mac, run }
}

fn dispatch(nova: &WeakEntity<Nova>, mac: bool, act: Act, window: &mut Window, cx: &mut App) {
    let acts = actions(nova.clone(), if mac { Chrome::Mac } else { Chrome::Win });
    match act {
        Act::Go(r) => {
            nova.update(cx, |v, cx| v.go_to(r, window, cx)).ok();
        }
        Act::Needs => {
            crate::pages::factory::state(cx);
            cx.global_mut::<crate::pages::factory::FactoryState>().show(crate::pages::factory::View::Needs);
            nova.update(cx, |v, cx| {
                v.route = Route::Factory;
                cx.notify();
            })
            .ok();
        }
        Act::NewTicket => {
            nova.update(cx, |v, cx| v.go_to(Route::Factory, window, cx)).ok();
            crate::pages::factory::new_ticket::open(window, cx);
        }
        Act::Back | Act::Forward => {
            let by = if act == Act::Back { -1 } else { 1 };
            nova.update(cx, |v, cx| v.step_history(by, cx)).ok();
        }
        Act::Notifications => notifications::open(&acts, overlays::layer_size(cx).0, window, cx),
        Act::Workspaces => {
            let name = nova.read_with(cx, |v, _| v.model.workspace.clone()).unwrap_or_default();
            let current = current_workspace(workspace::current(cx).as_deref(), &name);
            switcher::open(current, &acts, window, cx);
        }
        Act::Onboarding => {
            // #854: the flow starts again on its welcome step; a half-typed key does not stay behind it.
            crate::pages::settings::providers::close_key_form(cx);
            let flow = cx.new(|_| Flow::app(acts.clone()));
            nova.update(cx, |v, cx| {
                v.onboarding = Some(flow);
                cx.notify();
            })
            .ok();
        }
        Act::ToggleTheme => {
            let next = if cx.theme().mode == Mode::Light { Mode::Dark } else { Mode::Light };
            nova_kit::theme::set_mode(next, cx);
        }
        Act::Switch(i) => {
            let Some(w) = workspaces().into_iter().nth(i) else { return };
            let changed = nova.read_with(cx, |v, _| v.model.workspace != w.name).unwrap_or(false);
            // Kept, so the sidebar still names it after the store's next change.
            workspace::set_current(&w, nova, cx);
            if changed {
                overlays::toast(Toast::done(format!("Switched to {}", w.name)), cx);
            }
        }
        Act::NewWorkspace => workspace::open(nova.clone(), window, cx),
        Act::FinishOnboarding => {
            // #769: a half-typed key never outlives the provider step (Settings > Providers would open with it).
            crate::pages::settings::providers::close_key_form(cx);
            nova.update(cx, |v, cx| {
                v.onboarding = None;
                cx.notify();
            })
            .ok();
            settings::set_onboarded();
        }
    }
    window.refresh();
}

/// The switcher's checked row: on the person's data the workspace the sidebar shows ([`workspace::shown`]), so the two
/// never disagree; on the sample the kept one, else the header's name.
pub(crate) fn current_workspace(key: Option<&str>, name: &str) -> usize {
    let list = workspaces();
    if let Some(api) = nova_data::current() {
        let all = api.workspaces_list(None).unwrap_or_default();
        let key = key.map(str::to_string).or_else(|| workspace::current_in(&api));
        let id = workspace::shown(&all, key.as_deref()).map(|i| all[i].id.clone());
        return id.and_then(|id| list.iter().position(|w| w.id.as_ref() == id)).unwrap_or(0);
    }
    let key = key.unwrap_or(name);
    workspace::find(&list, key, |w| w.id.as_ref(), |w| w.name.as_ref()).or_else(|| list.iter().position(|w| w.name == name)).unwrap_or(0)
}

/// The actions the Shortcuts page may list; each runs in `global_key` (the row steps in `row_key`).
pub const SHORTCUT_ACTIONS: &[&str] = &["New chat", "Command menu", "Search", "Settings", "Focus mode", "Back", "Forward", "Next row", "Previous row", "Toggle sidebar"];

/// The keys the person set on the Shortcuts page (the defaults before the settings load).
fn shortcuts(cx: &App) -> crate::pages::settings::state::Recorder {
    cx.try_global::<crate::pages::settings::state::Ui>().map(|u| u.shortcuts.clone()).unwrap_or_else(crate::pages::settings::state::Recorder::fixture)
}

/// App-wide keys, on the root view, as the Shortcuts page sets them (defaults: Ctrl/Cmd+K toggles the palette,
/// Ctrl/Cmd+Shift+K searches everywhere, Ctrl/Cmd+N starts a thread, Ctrl/Cmd+, opens Settings, Ctrl/Cmd+[ and ] go
/// back and forward (#1234), Alt+Up and Down step the sidebar (#1240)); Ctrl/Cmd+1..3 switch workspace. Returns true when
/// it used the key.
pub fn global_key(ev: &KeyDownEvent, actions: &Actions, window: &mut Window, cx: &mut App) -> bool {
    let k = &ev.keystroke;
    // The shortcut recorder listening (620): the key is the recording's, not a command (#1234 review).
    if cx.try_global::<crate::pages::settings::state::Ui>().is_some_and(|u| u.shortcuts.recording.is_some()) {
        return false;
    }
    if row_key(ev, window, cx) {
        return true;
    }
    let spec = crate::pages::settings::state::spec_of(k);
    match shortcuts(cx).action_for(&spec, cx.platform_info().is_mac()) {
        Some(a @ ("Search" | "Command menu")) => {
            if overlays::is_open(palette::ID, cx) {
                overlays::close(window, cx);
            } else {
                let mode = if a == "Search" { palette::Mode::Search } else { palette::Mode::Commands };
                palette::open(mode, "", actions, window, cx);
            }
            return true;
        }
        Some("Settings") => {
            overlays::close(window, cx);
            (actions.run)(Act::Go(Route::Settings), window, cx);
            return true;
        }
        // Reason's focus mode (walk-r2 lane R): the sidebar and the Details panel go; the key again brings the sidebar.
        Some("Focus mode") => {
            overlays::close(window, cx);
            if let Some(Some(root)) = window.root::<Nova>() {
                root.update(cx, |v, cx| v.toggle_focus(cx));
            }
            window.refresh();
            return true;
        }
        // T3 Code's Mod+B: the sidebar slides shut or open from where it is, each press (walk round 2).
        Some("Toggle sidebar") => {
            nova_shell::toggle_sidebar(window);
            return true;
        }
        Some("New chat") => {
            overlays::close(window, cx);
            (actions.run)(Act::Go(Route::NewThread), window, cx);
            return true;
        }
        // A Settings page shown alone keeps its own Cmd+[ (back to its nav list, UI-2).
        Some(a @ ("Back" | "Forward")) if !(a == "Back" && settings_back(ev, window, cx)) => {
            overlays::close(window, cx);
            (actions.run)(if a == "Back" { Act::Back } else { Act::Forward }, window, cx);
            return true;
        }
        _ => {}
    }
    if !k.modifiers.secondary(cx) || k.modifiers.alt || k.modifiers.shift {
        return false;
    }
    match k.key.as_str() {
        // The model picker numbers its first nine models cmd-1 to cmd-9 (T3 Code): while it is open the number is its.
        "1" | "2" | "3" if overlays::is_open(composer::SELECTOR_ID, cx) => false,
        d @ ("1" | "2" | "3") => {
            overlays::close(window, cx);
            (actions.run)(Act::Switch(d.parse::<usize>().unwrap_or(1) - 1), window, cx);
            true
        }
        _ => false,
    }
}

/// Next row and Previous row (defaults Alt+Down and Alt+Up) step through the sidebar's rows, with Shift added to the next
/// unread one (#1240); not while a popover has the arrows. A composer with a queued message takes Alt+Up first (its
/// binding runs before this); a text field focused outside a thread's composer keeps them (the macOS paragraph keys).
fn row_key(ev: &KeyDownEvent, window: &mut Window, cx: &mut App) -> bool {
    let m = &ev.keystroke.modifiers;
    let plain = gpui::Keystroke { modifiers: gpui::Modifiers { shift: false, ..*m }, ..ev.keystroke.clone() };
    let spec = crate::pages::settings::state::spec_of(&plain);
    let by = match shortcuts(cx).action_for(&spec, cx.platform_info().is_mac()) {
        Some("Previous row") => -1,
        Some("Next row") => 1,
        _ => return false,
    };
    if m.function || overlays::open_id(cx).is_some() {
        return false;
    }
    let path = window.context_stack();
    if path.iter().any(|c| c.contains(nova_kit::controls::text_area::CONTEXT)) && !path.iter().any(|c| c.contains(crate::chat::view::CONTEXT)) {
        return false;
    }
    let Some(Some(root)) = window.root::<Nova>() else { return false };
    root.update(cx, |v, cx| v.step_row(by, m.shift, cx));
    true
}

/// Whether the shown route is a Settings page alone, whose Cmd+[ goes back to the nav list.
fn settings_back(ev: &KeyDownEvent, window: &mut Window, cx: &mut App) -> bool {
    let Some(Some(root)) = window.root::<Nova>() else { return false };
    let route = root.read(cx).route.clone();
    crate::pages::settings::back_key(&route, ev, cx)
}

thread_local! {
    /// A scene's overlay was just staged, so the channel under it starts at 102's moment (taken by [`page`]).
    static BACKDROP_STAGED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The channel an overlay scene opens over: today's #site-launch.
const BACKDROP: &str = "site-launch";

/// The route of the page overlay scene `id` opens over: a stage's own page ([`stages::backdrop`]), none for a stage that
/// draws its own (the first run, a kit sheet), else the real channel (102, #site-launch). The sidebar lights its row,
/// as the app lights the page an overlay opens over.
pub fn backdrop(id: &str) -> Option<Route> {
    #[cfg(any(test, feature = "catalog"))]
    {
        if stages::sheet(id) {
            return None;
        }
        if let Some(r) = stages::backdrop(id) {
            return Some(r);
        }
    }
    Some(Route::Channel(BACKDROP.into()))
}

/// The page for `Route::Foundation(id)`: the real channel (102, #site-launch) the overlay opens over, as the app opens
/// it over the page you are on. Its thread is staged at 102's moment once, when the scene's overlay is, so it draws as
/// scene 102 does, less 102's doc hover card: the pointer is on the overlay, and a hover card paints above it.
#[cfg_attr(not(any(test, feature = "catalog")), allow(unused_variables))]
pub fn page(id: &'static str, window: &mut Window, cx: &mut App) -> Page {
    let staged = BACKDROP_STAGED.with(|s| s.replace(false));
    #[cfg(any(test, feature = "catalog"))]
    if let Some(p) = stages::page(id, window, cx) {
        return p;
    }
    if staged {
        crate::chat::stage(crate::chat::Moment::Thread102);
        crate::chat::thread(BACKDROP, cx).update(cx, |v, _| v.forced.link_card = false);
    }
    super::chat::channel(BACKDROP, crate::SceneFlags { link_card: false }, window, cx)
}

/// A page drawn without the sidebar and header, for `route` (the 005 sheet, active first-run onboarding focus mode).
pub fn bare(route: &Route, width: Option<f32>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    match route {
        Route::Foundation("005") => Some(spec::page(cx).into_any_element()),
        Route::Foundation("003") => Some(pilot_states::page(cx).into_any_element()),
        Route::Foundation("003c") => Some(shape_candidates::page(cx).into_any_element()),
        #[cfg(any(test, feature = "catalog"))]
        Route::Foundation(id) if stages::FIRST_RUN.iter().any(|s| s.0 == *id) => stages::first_run_focused(id, width, window, cx),
        _ => first_run::active_for_route(route, cx).map(|tid| first_run::focused_view_at(tid, width, window, cx)),
    }
}

/// The window around a bare page: its top strip drags the window, and Windows gets its caption
/// buttons (the app fills the real OS window; nothing else is drawn).
pub fn bare_frame(content: AnyElement, chrome: Chrome, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    div()
        .size_full()
        .relative()
        .bg(t.bg)
        .child(content)
        .child(div().id("bare-drag").absolute().left_0().top_0().w_full().h(u(nova_kit::units::HEADER_H)).window_control_area(WindowControlArea::Drag))
        .when(chrome == Chrome::Win, |d| d.child(div().absolute().right_0().top_0().occlude().child(caption_buttons(window, cx))))
}

/// Opens what screen `id` shows, at rest (scenes). `canvas` is the scene canvas when rendering
/// offscreen; the layer's size is taken from it or from the window. Returns the onboarding flow
/// for 010 to 012.
pub fn stage(id: &'static str, actions: &Actions, canvas: Option<Size<Pixels>>, window: &mut Window, cx: &mut App) -> Option<Entity<Flow>> {
    let size = canvas.unwrap_or_else(|| window.viewport_size());
    let (lw, lh) = (f32::from(size.width) / zoom(), f32::from(size.height) / zoom());
    let mut flow = None;
    overlays::reset(window, cx);
    // #1029 review: a stage's focus pose ends with it (the focus-rings stage poses its own again as it draws).
    nova_kit::controls::focus::pose_focused(&[]);
    BACKDROP_STAGED.with(|s| s.set(true));
    match id {
        "002" => composer::open_add_menu(composer::Variant::Add, composer::plus_rect(lw, lh), actions.mac, window, cx),
        "004" => {
            // Each action does what it says: View opens what the toast is about.
            let thread = crate::pages::surfaces::thread_route(&crate::pages::surfaces::Open::Changes);
            overlays::toast(Toast::done("Signup form merged").action("View", None, move |w, cx| crate::pages::surfaces::go(thread.clone(), w, cx)), cx);
            overlays::toast(
                Toast::warn("Two links broke on the signup page").action("View", None, |w, cx| crate::pages::surfaces::go(Route::Channel("site-launch".into()), w, cx)),
                cx,
            );
            overlays::toast(Toast::error("Can't reach the staging site").detail("connection refused (os error 10061)"), cx);
            overlays::toast(Toast::info("Scout joined #site-launch"), cx);
        }
        "006" => palette::open(palette::Mode::Commands, "", actions, window, cx),
        "007" => palette::open(palette::Mode::Search, "signup", actions, window, cx),
        // Search opened with nothing typed shows recent threads, Pilots and actions.
        "007e" => palette::open(palette::Mode::Search, "", actions, window, cx),
        "008" => notifications::open(actions, lw, window, cx),
        "009" => switcher::open(0, actions, window, cx),
        "010" | "011" | "012" => {
            let step = id.parse::<usize>().unwrap_or(10) - 10;
            flow = Some(cx.new(|_| Flow::new(step, actions.clone())));
        }
        // 236: the live flow on a computer the check finds programs on (install) or after one
        // (sign-in), the provider picked so its primary button shows. 264: a tile Sequence
        // cannot install (Gemini, the last tile) picks itself so the blocked state shows. 556:
        // the ready scene picks nothing — the step picks the one signed-in tile itself. 769: the sign-in scene's
        // step with its key form open, focused; and after a refused Save key, the form still open under the error.
        "i-onboarding-install" | "i-onboarding-signin" | "i-onboarding-blocked" | "i-onboarding-ready" | "i-onboarding-key" | "i-onboarding-key-error" | "i-onboarding-key-typed" => {
            crate::pages::settings::clis::set(cx, onboarding::scene_clis(id));
            if matches!(id, "i-onboarding-key" | "i-onboarding-key-error" | "i-onboarding-key-typed") {
                crate::pages::settings::providers::open_key_field("claude", window, cx);
            }
            if id == "i-onboarding-key-typed" {
                crate::pages::settings::providers::type_fake_key(cx);
            }
            if id == "i-onboarding-key-error" {
                // What Save key with nothing pasted toasts; the form stays open to try again (rule 5).
                overlays::toast(Toast::error("Could not add the key").detail("paste the key"), cx);
            }
            flow = Some(cx.new(|_| {
                let mut f = Flow::app(actions.clone());
                f.step = 1;
                match id {
                    "i-onboarding-ready" => {}
                    "i-onboarding-blocked" => f.pick(2),
                    _ => f.pick(0),
                }
                f
            }));
        }
        "013" => {
            // 013 draws the menu 143.5 left of the "+" and 16.5 above it (002 draws it 9.5 right
            // and 5.5 above); the scene follows its reference, the app uses `open_add_menu`.
            let placement = Placement::new(Side::Top, Align::Start).gap(16.5).shift(-143.5);
            let m = composer::open_menu_at(composer::Variant::WithModel, composer::plus_rect(lw, lh), placement, actions.mac, None, window, cx);
            m.update(cx, |m, _| m.hover(2));
        }
        #[cfg(any(test, feature = "catalog"))]
        id if id.starts_with("i-") => stages::stage(id, window, cx),
        _ => {}
    }
    overlays::settle(cx);
    // Motion proofs freeze mid-flight, so they stage after the rest freeze rewrote the births.
    #[cfg(any(test, feature = "catalog"))]
    if id == "i-toast-motion" {
        stages::toast_motion(cx);
    }
    flow
}

/// First launch (app only, not scenes): on real data the first run is a Nova chat in the real shell (amendment 4),
/// opened once; the old full-window flow only runs without data, and never once the local settings say it ran.
pub fn first_launch(nova: &Entity<Nova>, cx: &mut App) {
    if settings::onboarded() {
        return;
    }
    if let Some(api) = nova_data::api(cx) {
        match first_run::launch(&api, first_run::providers(cx)) {
            Ok(Some(mate)) => nova.update(cx, |v, cx| {
                v.route = Route::Dm(mate.into());
                cx.notify();
            }),
            Ok(None) => {}
            Err(e) => eprintln!("first run: {e}"),
        }
        return;
    }
    let acts = actions(nova.downgrade(), nova.read(cx).chrome);
    let flow = cx.new(|_| Flow::app(acts));
    nova.update(cx, |v, cx| {
        v.onboarding = Some(flow);
        cx.notify();
    });
}

/// Opens the workspace switcher (the sidebar's workspace header).
pub fn open_switcher(nova: WeakEntity<Nova>, chrome: Chrome, window: &mut Window, cx: &mut App) {
    (actions(nova, chrome).run)(Act::Workspaces, window, cx);
}

/// Opens search (the sidebar's search icon).
pub fn open_search(nova: WeakEntity<Nova>, chrome: Chrome, window: &mut Window, cx: &mut App) {
    if overlays::is_open(palette::ID, cx) {
        overlays::close(window, cx);
        return;
    }
    palette::open(palette::Mode::Search, "", &actions(nova, chrome), window, cx);
}
