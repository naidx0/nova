//! Computer use's take-over in the top bar (docs/CORE-API.md "Take-over"): "Controlling <app>" with Take over while an
//! agent's last action in a window is under 6 s old, "You have control" with Hand back while the person has the
//! screen, on whatever page is open. It follows `computer://state` and draws nothing otherwise. The control is the
//! browser and remote surfaces' (`pages::surfaces::drive_control`).

use std::cell::RefCell;
use std::time::Duration;

use gpui::{div, AnyElement, App, AppContext, Context, Entity, Global, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};
use nova_shell::Route;
use nova_data::serde_json::Value;
use nova_data::AppEvent;
use nova_kit::{u, ActiveTheme};

/// The core's computer-use state.
pub const TOPIC: &str = "computer://state";
/// How long after the agent's last action in a window the bar still says it is in control.
pub const ACTIVE_MS: u64 = 6000;
/// The control's selector, and its button's in each state.
pub const PILL: &str = "takeover";
pub const TAKE: &str = "takeover-take";
pub const HAND_BACK: &str = "takeover-hand-back";

/// What the bar knows of computer use: whether the person has the screen, and the agent's last app and when (ms).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Control {
    pub paused: bool,
    pub active: Option<(String, u64)>,
}

/// Who the bar says has the screen.
#[derive(Clone, Debug, PartialEq)]
pub enum Who {
    Agent(String),
    You,
}

impl Control {
    /// The core's `{available, paused, active: {app, at} | null}`.
    pub fn from_state(v: &Value) -> Control {
        let active = v["active"]["app"].as_str().zip(v["active"]["at"].as_u64()).map(|(app, at)| (app.to_string(), at));
        Control { paused: v["paused"].as_bool().unwrap_or(false), active }
    }

    /// Who has the screen at `now` (ms): the person while paused, the agent while its last action is recent.
    pub fn who(&self, now: u64) -> Option<Who> {
        if self.paused {
            return Some(Who::You);
        }
        self.lapse_in(now)?;
        self.active.as_ref().map(|(app, _)| Who::Agent(app.clone()))
    }

    /// How long until the agent's chip lapses, while it shows.
    pub fn lapse_in(&self, now: u64) -> Option<u64> {
        let (_, at) = self.active.as_ref().filter(|_| !self.paused)?;
        let since = now.checked_sub(*at)?;
        (since < ACTIVE_MS).then(|| ACTIVE_MS - since)
    }

    /// The core's new state: drawn now, and once more when the agent's chip lapses (the top bar is in every window's
    /// cached page column, so the windows refresh).
    fn set(&mut self, next: Control, cx: &mut Context<Self>) {
        *self = next;
        cx.refresh_windows();
        if let Some(ms) = self.lapse_in(now()) {
            cx.spawn(async move |_, cx| {
                cx.background_executor().timer(Duration::from_millis(ms + 20)).await;
                cx.update(|cx| cx.refresh_windows());
            })
            .detach();
        }
    }
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

struct Following(Entity<Control>);

impl Global for Following {}

thread_local! {
    /// Scenes: the next window drawn on this route shows this, whatever the core says.
    static STAGED: RefCell<Option<(Route, Who)>> = const { RefCell::new(None) };
}

/// The scene windows a staged control went to ([`claim`]).
#[derive(Default)]
struct Staged(Vec<(gpui::WindowId, Who)>);

impl Global for Staged {}

/// Scenes: the top bar of the next window drawn on `route` shows `who` with the screen.
#[cfg(any(test, feature = "catalog"))]
pub fn stage(route: Route, who: Who) {
    STAGED.with(|s| *s.borrow_mut() = Some((route, who)));
}

/// A staged control goes to the first window drawn after it, when that window is on its route: a sweep that stages
/// every scene before drawing any shows it on no other page.
pub fn claim(route: &Route, window: &Window, cx: &mut App) {
    let Some((r, who)) = STAGED.with(|s| s.borrow_mut().take()) else { return };
    if &r == route {
        cx.default_global::<Staged>().0.push((window.window_handle().window_id(), who));
    }
}

/// Starts following the core's computer-use state once (the running app).
pub fn follow(cx: &mut App) {
    let Some(bus) = nova_data::bus(cx) else { return };
    if cx.has_global::<Following>() {
        return;
    }
    let first = nova_data::api(cx).map(|api| Control::from_state(&api.computer_state())).unwrap_or_default();
    let state = cx.new(|cx: &mut Context<Control>| {
        cx.subscribe(&bus, |this: &mut Control, _, ev: &AppEvent, cx| {
            if ev.topic == TOPIC {
                this.set(Control::from_state(&ev.payload), cx);
            }
        })
        .detach();
        first
    });
    cx.set_global(Following(state));
}

/// Take the screen over (`true`) or hand it back: the core says so on `computer://state`, which redraws the bar.
fn take(paused: bool, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    if let Err(e) = api.computer_pause(paused) {
        nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Could not take the screen over").detail(e), cx);
    }
}

/// Below this window width the top bar has no room for the chip's words: Take over or Hand back alone, the words in
/// its tooltip (at 720 and Large text the words pushed a Pilot's name pill under its Details button).
pub const ROOMY_W: f32 = 1024.0;

/// The control while someone drives this computer.
fn pill(window: &Window, cx: &mut App) -> Option<AnyElement> {
    let here = window.window_handle().window_id();
    let staged = cx.try_global::<Staged>().and_then(|s| s.0.iter().find(|(w, _)| *w == here).map(|(_, who)| who.clone()));
    let who = staged.or_else(|| {
        let state = cx.try_global::<Following>()?.0.clone();
        state.read(cx).who(now())
    })?;
    let (words, taken) = match who {
        Who::Agent(app) => (format!("Controlling {app}"), false),
        Who::You => ("You have control".to_string(), true),
    };
    let id = if taken { HAND_BACK } else { TAKE };
    let click = move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| take(!taken, cx);
    let control = if f32::from(window.viewport_size().width) / nova_kit::zoom() >= ROOMY_W {
        let face = nova_kit::icons::icon("monitor", 12., cx.theme().text2).into_any_element();
        crate::pages::surfaces::drive_control(id, face, words.into(), taken, click, cx).into_any_element()
    } else {
        let button = nova_kit::controls::Button::secondary(id, if taken { "Hand back" } else { "Take over" }).icon("hand").on_click(click);
        div().id(PILL).flex_none().debug_selector(move || id.into()).tooltip(nova_kit::overlays::Tooltip::text(words)).child(button).into_any_element()
    };
    Some(div().debug_selector(|| PILL.into()).child(control).into_any_element())
}

/// The page's right side, after the take-over control while there is one.
pub fn beside(right: Option<AnyElement>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let Some(pill) = pill(window, cx) else { return right };
    Some(div().flex().items_center().gap(u(nova_kit::units::sp_5)).child(pill).children(right).into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, TestAppContext, VisualTestContext};
    use nova_data::seq_shell::computer::{frames_dir, Computer, Frame, Input, Screen, Win};
    use nova_data::serde_json::json;

    /// A screen with nothing on it: taking over never asks the screen anything.
    struct NoScreen;

    impl Screen for NoScreen {
        fn windows(&self) -> Result<Vec<Win>, String> {
            Ok(Vec::new())
        }
        fn capture(&self, _: &Win) -> Result<Frame, String> {
            Err("no screen".into())
        }
        fn focus(&self, _: &Win) -> Result<(), String> {
            Ok(())
        }
        fn hit(&self, _: i32, _: i32) -> Option<u64> {
            None
        }
        fn foreground(&self) -> Option<u64> {
            None
        }
        fn cursor(&self) -> Option<(i32, i32)> {
            None
        }
        fn send(&self, _: &Input) -> Result<(), String> {
            Err("no screen".into())
        }
    }

    /// CORE-API "Take-over": the agent while its last action in a window is under 6 s old, the person while paused,
    /// nobody otherwise.
    #[test]
    fn the_bar_says_who_has_the_screen() {
        let now = 1_000_000;
        let agent = |at| Control { paused: false, active: Some(("TextEdit".into(), at)) };
        assert_eq!(agent(now - 1_000).who(now), Some(Who::Agent("TextEdit".into())));
        assert_eq!(agent(now - 1_000).lapse_in(now), Some(ACTIVE_MS - 1_000), "one timer, armed for the lapse");
        assert_eq!(agent(now - ACTIVE_MS).who(now), None, "6 s after its last action the agent's chip lapses");
        assert_eq!(agent(now + 1_000).who(now), None, "a time ahead of this clock is not now");
        assert_eq!(Control { paused: true, active: None }.who(now), Some(Who::You));
        assert_eq!(Control { paused: true, active: None }.lapse_in(now), None, "the person's chip stays");
        assert_eq!(Control::default().who(now), None, "nobody drives: nothing drawn");
        let said = json!({"available": true, "paused": false, "active": {"app": "TextEdit", "at": now}});
        assert_eq!(Control::from_state(&said), agent(now));
        assert_eq!(Control::from_state(&json!({"available": false, "paused": false, "active": null})), Control::default());
    }

    /// While an agent drives this computer the top bar says so with Take over, on any page. Take over is the core's
    /// take-over (the agent's next call is refused), and the bar then offers Hand back, which gives the screen back.
    #[gpui::test]
    fn the_top_bar_takes_the_screen_over_and_hands_it_back(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("take-over");
        let screen = |dir: &std::path::Path| Some(Computer::new(std::sync::Arc::new(NoScreen), Vec::new, frames_dir(dir)));
        assert!(nova_data::start_computer(&booted, screen));
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(booted, cx);
            follow(cx);
        });
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("tools".into()), nova_shell::Chrome::Mac));
        let draw = |vcx: &mut VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| window.draw(cx).clear(cx));
        };
        let click = |vcx: &mut VisualTestContext, sel: &'static str| {
            let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn"));
            vcx.simulate_click(b.center(), Modifiers::none());
            vcx.run_until_parked();
        };
        draw(vcx);
        assert!(vcx.debug_bounds(PILL).is_none(), "nobody drives: nothing in the bar");
        let api = vcx.update(|_, cx| nova_data::api(cx).unwrap());
        api.events.emit(TOPIC, json!({"available": true, "paused": false, "active": {"app": "TextEdit", "at": now()}}));
        draw(vcx);
        let pill = vcx.debug_bounds(PILL).expect("an agent drives: the bar says so");
        let right = vcx.debug_bounds("header-right").expect("in the top bar's right slot");
        assert!(right.contains(&pill.center()), "{pill:?} in {right:?}");
        assert!(vcx.debug_bounds(HAND_BACK).is_none());
        click(vcx, TAKE);
        draw(vcx);
        assert_eq!(api.computer_state()["paused"], true, "the core has the person's take-over");
        assert!(vcx.debug_bounds(HAND_BACK).is_some() && vcx.debug_bounds(TAKE).is_none(), "You have control, with Hand back");
        click(vcx, HAND_BACK);
        draw(vcx);
        assert_eq!(api.computer_state()["paused"], false, "handed back");
        assert!(vcx.debug_bounds(PILL).is_none(), "the take-over forgot the agent's window: nothing until it acts again");
    }
}
