//! Motion: timed, interruptible tweens with the 001 curves (TOKENS 6).
//!
//! **Every state change moves (BRAND 19, revised Nov 21 2026: "motion is key, smooth animations"); nothing moves at
//! rest.** Every [`Transition`] and [`Tween`] runs over its easing-table row and then rests. Reduced motion (the
//! system's setting, or Motion off in Settings: `App::reduce_motion`) lands everything at once.
//!
//! GPUI's `with_animation` restarts per element id and `with_spring` is a spring, so CSS-style
//! transitions are written here: a [`Tween`] retargets from wherever it is, so an interrupted hover
//! or toggle never jumps. Reduced motion (`App::reduce_motion`) keeps colour changes and drops
//! translation and scale.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub mod present;

use gpui::{
    canvas, AnyElement, App, AppContext, Bounds, ContentMask, Context, Div, Element, ElementId, Entity, EntityId,
    GlobalElementId, InspectorElementId, IntoElement, LayoutId, ParentElement, Pixels, Render, RenderOnce, Size, Style,
    StyleRefinement, Styled, TextStyle, TextStyleRefinement, ViewElement, Window,
};

/// 120 ms ease-out for hovers and menus ([`ease::HOVER`]).
pub const HOVER: Duration = ease::HOVER.dur;
/// The toggle's knob slide ([`ease::TOGGLE_KNOB`]).
pub const TOGGLE_KNOB: Duration = ease::TOGGLE_KNOB.dur;
/// The toggle's track colour crossfade ([`ease::TOGGLE_TRACK`]).
pub const TOGGLE_TRACK: Duration = ease::TOGGLE_TRACK.dur;
/// The toggle's press, widening the knob ([`ease::TOGGLE_PRESS`]).
pub const TOGGLE_PRESS: Duration = ease::TOGGLE_PRESS.dur;
/// 001: thumb scale 1 to 1.18 on hover, 100 ms ease-out.
pub const SLIDER_HOVER: Duration = Duration::from_millis(100);
/// 001: value tip fades in over 80 ms.
pub const SLIDER_TIP: Duration = Duration::from_millis(80);
/// 001: release or arrow key snaps to step, 120 ms ease-out.
pub const SLIDER_SNAP: Duration = Duration::from_millis(120);
/// README: the tray rises from the composer over about 200 ms.
pub const TRAY: Duration = Duration::from_millis(200);
/// The shimmer on a running tool call is a
/// 1400 ms linear loop with a band about 30 % of the text width; reduced motion shows a static colour.
/// The work-line shimmer (the old one was a little choppy): a slower sweep with a wider feather. It moves on
/// every display frame ([`fluid_frame_in`]) and its band is never narrower than [`SHIMMER_LETTERS`].
pub const SHIMMER: Duration = Duration::from_millis(2400);
/// A skeleton's one shimmer sweep when what it waits for comes into focus; nothing moves after it. A loop's length,
/// like [`SHIMMER`], so it sits beside it and not in the [`ease`] table of moves (the four tiers end at 260 ms).
pub const SWEEP_EASE: Ease = Ease::ms(1600, Curve::Linear);
pub const SWEEP: Duration = SWEEP_EASE.dur;
pub const SHIMMER_BAND: f32 = 0.42;
/// One turn of the loading ring ([`crate::controls::spinner::ring`]); the indeterminate bar's sweep is [`SWEEP`].
pub const SPIN: Duration = Duration::from_millis(900);
/// 001: pilot mark frames loop at 900 ms.
pub const MARK_LOOP: Duration = Duration::from_millis(900);
/// The working eyes blink once this often while something works.
pub const BLINK_EVERY: Duration = Duration::from_millis(1600);
/// A blink closes and opens the eyes over this long.
pub const BLINK: Duration = Duration::from_millis(180);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    Linear,
    /// CSS `ease-out`: cubic-bezier(0, 0, .58, 1).
    EaseOut,
    /// 001 toggle knob: cubic-bezier(.2, .8, .2, 1).
    Knob,
    /// A calm deceleration for things that travel (pages, steps, the selection): cubic-bezier(.22, 1, .36, 1).
    Soft,
    /// Spec `in`: exits only, cubic-bezier(.55, 0, 1, .45).
    In,
    /// Spec `in-out`: moves between two positions on screen (glides, tab indicators), cubic-bezier(.65, 0, .35, 1).
    InOut,
    Shake,
    /// Panels and drawers that slide in from an edge (UI-RULES section 7): cubic-bezier(.32, .72, 0, 1).
    Drawer,
    /// Reason Machines' `--ease-in-out`, cubic-bezier(.77, 0, .175, 1): a selection that lifts quickly and settles long.
    Quart,
    /// A settle past the end and back (the Pilot's lids opening): cubic-bezier(.34, 1.4, .64, 1).
    Overshoot,
    /// CSS `ease-in-out`, cubic-bezier(.42, 0, .58, 1): a gentle start and end with an even middle, so no slice of the
    /// travel jumps (the sidebar's slide).
    Glide,
}

impl Curve {
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Curve::Linear => t,
            Curve::EaseOut => cubic_bezier(0.0, 0.0, 0.58, 1.0, t),
            Curve::Knob => cubic_bezier(0.2, 0.8, 0.2, 1.0, t),
            Curve::Soft => cubic_bezier(0.22, 1.0, 0.36, 1.0, t),
            Curve::In => cubic_bezier(0.55, 0.0, 1.0, 0.45, t),
            Curve::InOut => cubic_bezier(0.65, 0.0, 0.35, 1.0, t),
            Curve::Shake => cubic_bezier(0.36, 0.07, 0.19, 0.97, t),
            Curve::Drawer => cubic_bezier(0.32, 0.72, 0.0, 1.0, t),
            Curve::Quart => cubic_bezier(0.77, 0.0, 0.175, 1.0, t),
            Curve::Overshoot => cubic_bezier(0.34, 1.4, 0.64, 1.0, t),
            Curve::Glide => cubic_bezier(0.42, 0.0, 0.58, 1.0, t),
        }
    }
}

/// One row of the easing table: how long a transition runs and on which curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ease {
    pub dur: Duration,
    pub curve: Curve,
}

impl Ease {
    const fn ms(ms: u64, curve: Curve) -> Self {
        Self { dur: Duration::from_millis(ms), curve }
    }
    /// This row for a colour or opacity change: under reduced motion its duration is capped by [`fade`].
    pub fn faded(self, reduce: bool) -> Self {
        Self { dur: fade(self.dur, reduce), ..self }
    }
    /// This row for a move: under reduced motion it lands at once ([`dur`]).
    pub fn moved(self, reduce: bool) -> Self {
        Self { dur: dur(self.dur, reduce), ..self }
    }
}

/// The app's one easing table: every transition takes its timing from a row here (calm and soft,
/// smooth on every click and move, never jagged).
///
/// Every row sits in one of four tiers (motion pass, Nov 22 2026), so the app has four speeds, not twenty:
///
/// | Tier  | Duration   | For                                                              |
/// |-------|------------|------------------------------------------------------------------|
/// | press | 80–100 ms  | pointer-down, exits (`PRESS`, `POP_OUT`)                         |
/// | fast  | 120–150 ms | hover, highlight, focus ring, chevrons, menus in, rows arriving  |
/// | base  | 160–200 ms | tabs and selections gliding, pages, sheets, trays, drawers       |
/// | slow  | 220–260 ms | going deeper, onboarding steps, the theme cross-fade             |
///
/// Curves: things arriving use `Soft` or `EaseOut`, things leaving `In`, things travelling between two places on
/// screen `InOut`. Reduced motion: [`dur`] lands a travel at once and [`fade`] caps a colour change at
/// [`REDUCED_FADE`]; nothing slides, turns or scales.
pub mod ease {
    use super::{Curve, Ease};
    /// A hover wash or tint arriving and leaving: 120 ms ease-out, Reason Machines' button and settings-row hover
    /// (it was the README's 150).
    pub const HOVER: Ease = Ease::ms(120, Curve::EaseOut);
    /// The keyboard highlight leaving a row in a menu or picker (it arrives at once, like a row hover).
    pub const HIGHLIGHT: Ease = Ease::ms(120, Curve::EaseOut);
    /// The focus ring fading in when the keyboard takes a control.
    pub const RING: Ease = Ease::ms(120, Curve::EaseOut);
    /// A disclosure chevron turning as its section opens or closes.
    pub const TURN: Ease = Ease::ms(150, Curve::Soft);
    /// The underline of a tab row gliding to the picked tab (travel between two places: `in-out`).
    pub const TAB: Ease = Ease::ms(180, Curve::InOut);
    /// A route change: the content area fades and rises into place.
    pub const PAGE: Ease = Ease::ms(160, Curve::Soft);
    /// The sidebar's selection glides to the new row (spec 4.3: travel-to-position moves on `in-out`).
    /// Matched to Reason Machines' settings nav: 120 ms on (.77, 0, .175, 1) (it was 180 on `InOut`).
    pub const SELECT: Ease = Ease::ms(120, Curve::Quart);
    /// Popovers and menus come in from their anchor on `out`, and leave on `in` at 0.7x (spec 4.4).
    pub const POP_IN: Ease = Ease::ms(120, Curve::Soft);
    pub const POP_OUT: Ease = Ease::ms(80, Curve::In);
    /// Every kit menu and popover (the overlay layer's) grows from its anchor and fades in on this, and leaves on
    /// [`MENU_OUT`]; reduced motion opens and closes them at once (so the @ menu's pop up
    /// shows its motion and blur; was `POP_IN` and `POP_OUT`, which read as a pop).
    pub const MENU_IN: Ease = Ease::ms(160, Curve::EaseOut);
    pub const MENU_OUT: Ease = Ease::ms(100, Curve::In);
    /// A surface closed while it still comes in (a menu, a popover, a sheet): it fades from where it is on `out`, so it
    /// dims on the very next frame. An exit's `in` would hold its opacity for the first frames, which read as the menu
    /// stopping half-faded before it turned back.
    pub const TURN_BACK: Ease = Ease::ms(100, Curve::EaseOut);
    /// A page pushed in beside the one it replaces (opening a Settings page, going deeper): the new page travels
    /// [`super::present::PUSH_DIST`] from the side it comes from as it fades in (M3 shared axis X, docs/brand/MOTION.md).
    pub const PUSH: Ease = Ease::ms(260, Curve::Drawer);
    /// A move deeper (chat to thread, settings to a sub-page) slides the new view in, `step` 260 (spec 4.7).
    pub const DEEPER: Ease = Ease::ms(260, Curve::Soft);
    /// Sheets and modals rise in as they fade in, on the iOS sheet curve (Vaul's .32, .72, 0, 1). Going from the model
    /// picker to Settings snapped with no motion: it was the menus' 120 on `Soft`, a fade with no travel that read as a
    /// cut.
    pub const SHEET_IN: Ease = Ease::ms(240, Curve::Drawer);
    /// A sheet or modal dropping away as it fades: faster than it came, on `in` (exits run about 0.7x).
    pub const SHEET_OUT: Ease = Ease::ms(160, Curve::In);
    /// 001: a toggle's knob slides on cubic-bezier(.2,.8,.2,1) over 120 ms (walkthrough T9: it felt stiff at 160).
    pub const TOGGLE_KNOB: Ease = Ease::ms(120, Curve::Knob);
    /// 001: a toggle's track colour crossfades, 120 ms linear.
    pub const TOGGLE_TRACK: Ease = Ease::ms(120, Curve::Linear);
    /// 001: a press widens the knob, 90 ms.
    pub const TOGGLE_PRESS: Ease = Ease::ms(90, Curve::EaseOut);
    /// Toasts rise in on `out`, and slide out on `in` at about 0.7x (spec 4.4, as popovers leave).
    pub const TOAST: Ease = Ease::ms(150, Curve::Soft);
    pub const TOAST_OUT: Ease = Ease::ms(100, Curve::In);
    /// A message, row or card arriving (height and opacity) or leaving.
    pub const INSERT: Ease = Ease::ms(150, Curve::EaseOut);
    /// A row leaving a list: its height closes as it fades, faster than a row arrives.
    pub const REMOVE: Ease = Ease::ms(120, Curve::In);
    /// The newest characters of a streaming reply fading in behind the pacer (Vercel AI `smoothStream` paces words;
    /// this softens each slice's edge so no word pops).
    pub const STREAM: Ease = Ease::ms(200, Curve::EaseOut);
    /// The composer growing a line.
    pub const GROW: Ease = Ease::ms(120, Curve::EaseOut);
    /// The goal tray opening and closing (README: about 200 ms).
    pub const TRAY: Ease = Ease::ms(200, Curve::Soft);
    /// A panel or drawer sliding in from an edge (the goal tray off the composer), at most 200 ms (UI-RULES section 7).
    pub const DRAWER: Ease = Ease::ms(200, Curve::Drawer);
    /// The sidebar sliding open or shut, with the header's room and the page's edge (the slide starts slower,
    /// ease-in-out instead of front-loaded, so no 1/8 step moves more than 60 px): DRAWER's time on `Glide`.
    pub const SIDEBAR: Ease = Ease::ms(200, Curve::Glide);
    /// A page's content fading in over its skeleton.
    pub const REVEAL: Ease = Ease::ms(140, Curve::EaseOut);
    /// Onboarding steps slide; the dots follow.
    pub const STEP: Ease = Ease::ms(220, Curve::Soft);
    /// A wheel notch scrolls smoothly over about this long.
    pub const WHEEL: Ease = Ease::ms(140, Curve::EaseOut);
    /// A thread scrolling down to its newest line from the Scroll to end or New messages pill: a travel between two
    /// places on screen (`in-out`), at most a screen of it shown ([`Glide::push_on`]).
    pub const JUMP: Ease = Ease::ms(240, Curve::InOut);
    /// Light, dark or system: the whole window's colours cross-fade (a hard switch read as choppy).
    pub const THEME: Ease = Ease::ms(260, Curve::EaseOut);
    /// Spec `press` tier: pointer-down feedback, the only motion allowed under pointer-down.
    pub const PRESS: Ease = Ease::ms(100, Curve::EaseOut);
}

/// The async-action feedback ladder (spec 2.3, measured off HextaUI `use-button-feedback`).
pub mod feedback {
    use std::time::Duration;
    /// An action that answers inside this shows no spinner at all.
    pub const SPINNER_DELAY: Duration = Duration::from_millis(150);
    /// Once shown, the spinner stays at least this long.
    pub const SPINNER_MIN: Duration = Duration::from_millis(400);
    /// A success mark holds in place this long, then advances or reverts.
    pub const SUCCESS_HOLD: Duration = Duration::from_millis(600);
    /// An error holds this long, or while hovered or focused.
    pub const ERROR_HOLD: Duration = Duration::from_millis(4000);
    /// The success check draws in over this, then holds [`SUCCESS_HOLD`] (HextaUI `button-draw`, 180 ms).
    pub const SUCCESS_DRAW: Duration = Duration::from_millis(180);
    pub const ERROR_SHAKE: Duration = Duration::from_millis(320);
    /// A press's ring going out from the button's edge and fading, like a shockwave.
    pub const WAVE: Duration = Duration::from_millis(360);
    pub const ERROR_RESUME: Duration = Duration::from_millis(600);
    /// A Copy button holds its check mark this long before returning to Copy.
    pub const COPIED_HOLD: Duration = Duration::from_millis(1500);
}

/// Overlay holds (UI-RULES 5): how long a tooltip waits and how long a toast stays.
pub mod overlay {
    use std::time::Duration;
    /// The pointer rests this long on a control before its tooltip shows.
    pub const TOOLTIP_DELAY: Duration = Duration::from_millis(300);
    /// A toast's dwell is reading time: this base plus [`TOAST_PER_WORD`] a word, capped at [`TOAST_CAP`].
    pub const TOAST_BASE: Duration = Duration::from_millis(2000);
    pub const TOAST_PER_WORD: Duration = Duration::from_millis(240);
    pub const TOAST_CAP: Duration = Duration::from_secs(15);
}

/// A damped-harmonic spring from the spec table (2.2), evaluated in closed form: [`Spring::at`]
/// gives the 0 to 1 position `t` seconds in, starting from rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    /// Angular frequency, rad/s.
    pub omega: f32,
    /// Damping ratio: 1.0 is critically damped (no overshoot), under 1.0 overshoots.
    pub zeta: f32,
    /// When the motion reads as done.
    pub settle: Duration,
}

impl Spring {
    const fn new(omega: f32, zeta: f32, settle_ms: u64) -> Self {
        Self { omega, zeta, settle: Duration::from_millis(settle_ms) }
    }

    /// The 0 to 1 position `t` seconds in (negative `t` reads as the start pose).
    pub fn at(&self, t: f32) -> f32 {
        if t <= 0.0 {
            return 0.0;
        }
        let (w, z) = (self.omega, self.zeta);
        if z < 1.0 {
            let wd = w * (1.0 - z * z).sqrt();
            1.0 - (-z * w * t).exp() * ((wd * t).cos() + z * w / wd * (wd * t).sin())
        } else if z == 1.0 {
            1.0 - (-w * t).exp() * (1.0 + w * t)
        } else {
            let r = w * (z * z - 1.0).sqrt();
            let (r1, r2) = (-z * w + r, -z * w - r);
            1.0 - (r2 * (r1 * t).exp() - r1 * (r2 * t).exp()) / (r2 - r1)
        }
    }
}

/// The two spec springs (2.2): `snap` for retargeted moves, `arrive` for spring-feel arrivals.
pub mod spring {
    use super::Spring;
    /// omega 14, critically damped: settles in about 300 ms with no overshoot.
    pub const SNAP: Spring = Spring::new(14.0, 1.0, 300);
    /// omega 10, zeta .85: settles in about 420 ms with one overshoot of 4% or less.
    pub const ARRIVE: Spring = Spring::new(10.0, 0.85, 420);
    /// The chat box growing as its words wrap (it bounces up a little): omega 18,
    /// zeta .62, one overshoot of about 8% of the move, settled by 380 ms.
    pub const GROW: Spring = Spring::new(18.0, 0.62, 380);
    /// A pressed control springing back on release (a bounce on the button): omega 26, zeta .45,
    /// one overshoot of about 20% of the press, settled by 340 ms.
    pub const PRESS: Spring = Spring::new(26.0, 0.45, 340);
    /// An anchored surface (popover, menu, picker flyout) growing from its anchor ([`super::Sprung`]): omega 30,
    /// critically damped, so what shows of it runs like `ease::MENU_IN`'s 160 ms ease-out, and it rests by 310 ms.
    pub const POP_IN: Spring = Spring::new(30.0, 1.0, 310);
    /// The same surface shrinking back to its anchor: quicker than it came (exits run about 0.7x).
    pub const POP_OUT: Spring = Spring::new(40.0, 1.0, 235);
    /// A sheet or dialog rising into place, the iOS sheet's critically damped spring at this distance.
    pub const SHEET_IN: Spring = Spring::new(28.0, 1.0, 330);
    /// A sheet or dialog dropping away.
    pub const SHEET_OUT: Spring = Spring::new(40.0, 1.0, 235);
    /// A box following its content's height or width ([`super::present::fit`], [`super::present::fold`]).
    pub const SIZE: Spring = Spring::new(26.0, 1.0, 360);
    /// A decided card swiped off its deck (a swipe as it is dismissed, out of the way): omega 17, critically damped,
    /// two fifths of the way by 80 ms and settled by 280 ms.
    pub const SWIPE: Spring = Spring::new(17.0, 1.0, 280);
}

/// How long after a deck card starts its [`spring::SWIPE`] the next card starts up: at 80 ms the swipe is two fifths
/// of the way off, so the two never show over each other at partial opacity.
pub const SWIPE_RISE_AFTER: Duration = Duration::from_millis(80);

/// The per-index delay of a staggered reveal: item `i` starts `i` steps in. The step is an easing
/// row (a stagger uses existing tokens, never a literal delay).
pub fn stagger(step: Ease, i: usize) -> Duration {
    step.dur * i as u32
}

thread_local! {
    /// Scene renders draw every transition at rest (set by `overlays::settle`).
    static REST: Cell<bool> = const { Cell::new(false) };
}

/// Draws every [`Transition`] at rest from now on (scene renders: the clock is frozen, so a transition started in a
/// render would otherwise hold its first frame).
pub fn set_rest(on: bool) {
    REST.with(|r| r.set(on));
}

pub fn resting() -> bool {
    REST.with(Cell::get)
}

/// `overlays::settle` stamps overlay and toast history this far in the past so every enter
/// animation reads as already finished when a scene renders at rest.
pub const SETTLE_PAST: Duration = Duration::from_secs(2);

/// What a [`Transition`] runs on: one easing-table row, or a spec [`Spring`].
#[derive(Clone, Copy, Debug)]
enum Timing {
    Ease(Ease),
    Spring(Spring),
}

/// A one-shot transition from 0 to 1 over its [`Ease`] or [`Spring`], from when it started. At
/// rest (1) once it ran, and always while scenes draw at rest.
#[derive(Clone, Copy, Debug)]
pub struct Transition {
    start: Instant,
    timing: Timing,
}

impl Transition {
    pub fn start(ease: Ease) -> Self {
        Self { start: now(), timing: Timing::Ease(ease) }
    }
    /// A transition on a spec spring (`spring::SNAP`, `spring::ARRIVE`); rests at `spring.settle`.
    pub fn spring(spring: Spring) -> Self {
        Self { start: now(), timing: Timing::Spring(spring) }
    }
    /// Starts `delay` from now: item `i` of a staggered reveal passes [`stagger`]'s delay.
    pub fn start_delayed(ease: Ease, delay: Duration) -> Self {
        Self { start: now() + delay, timing: Timing::Ease(ease) }
    }
    /// Starts at `at`, which may be past or still to come: a beat of a sequence timed from one moment.
    pub fn start_at(ease: Ease, at: Instant) -> Self {
        Self { start: at, timing: Timing::Ease(ease) }
    }
    /// [`Self::spring`] starting at `at`.
    pub fn spring_at(spring: Spring, at: Instant) -> Self {
        Self { start: at, timing: Timing::Spring(spring) }
    }
    /// Already at rest.
    pub fn done(ease: Ease) -> Self {
        Self { start: now() - ease.dur - Duration::from_millis(1), timing: Timing::Ease(ease) }
    }
    fn raw(&self) -> f32 {
        self.raw_at(now())
    }
    fn raw_at(&self, at: Instant) -> f32 {
        if resting() {
            return 1.0;
        }
        let total = match self.timing {
            Timing::Ease(e) => e.dur,
            Timing::Spring(s) => s.settle,
        };
        if total.is_zero() {
            return 1.0;
        }
        (at.saturating_duration_since(self.start).as_secs_f32() / total.as_secs_f32()).min(1.0)
    }
    /// Eased or sprung progress: 0 to 1, past 1 while an underdamped spring overshoots.
    pub fn progress(&self) -> f32 {
        self.progress_at(now())
    }
    /// [`Self::progress`] at moment `at` (a motion-blur sample a little in the past).
    pub fn progress_at(&self, at: Instant) -> f32 {
        match self.timing {
            Timing::Ease(e) => e.curve.apply(self.raw_at(at)),
            Timing::Spring(s) => {
                if self.raw_at(at) >= 1.0 {
                    1.0
                } else {
                    s.at(at.saturating_duration_since(self.start).as_secs_f32())
                }
            }
        }
    }
    pub fn active(&self) -> bool {
        self.raw() < 1.0
    }
    /// [`Self::progress`] while drawing: asks for the next frame while it moves, none once it rests. Under reduced
    /// motion it is at rest at once (BRAND 19), so nothing asks for a frame.
    pub fn tick(&self, window: &mut Window, cx: &App) -> f32 {
        if cx.reduce_motion() {
            return 1.0;
        }
        if self.active() {
            window.request_animation_frame();
        }
        self.progress()
    }
    /// The distance still to travel from `from` px: none under reduced motion (fades stay, movement goes).
    pub fn offset(&self, from: f32, cx: &App) -> f32 {
        if cx.reduce_motion() {
            0.0
        } else {
            (1.0 - self.progress()) * from
        }
    }
}

/// A mouse wheel's smooth scroll: a notch eases over [`ease::WHEEL`] instead of jumping, and a notch that lands while
/// one runs carries on from where the scroll is. Touchpads scroll by pixels with the platform's own inertia and do not
/// go through here.
#[derive(Clone, Copy, Debug, Default)]
pub struct Glide {
    pos: Option<Tween>,
    applied: f32,
}

impl Glide {
    /// A notch (or a fraction of one) of `px`, positive down the page.
    pub fn push(&mut self, px: f32, reduce: bool) {
        self.push_on(px, ease::WHEEL, reduce);
    }
    /// `px` more to scroll on easing row `e` (a jump to the newest line on [`ease::JUMP`]); at once under reduced motion.
    pub fn push_on(&mut self, px: f32, e: Ease, reduce: bool) {
        let mut pos = self.pos.unwrap_or_else(|| Tween::new(0.0));
        pos.to(pos.target() + px, dur(e.dur, reduce || resting()), e.curve);
        self.pos = Some(pos);
    }
    /// The distance to scroll on this frame, and whether more frames follow.
    pub fn step(&mut self) -> (f32, bool) {
        let Some(pos) = self.pos else { return (0.0, false) };
        let v = pos.value();
        let d = v - self.applied;
        self.applied = v;
        if !pos.active() {
            *self = Self::default();
        }
        (d, self.pos.is_some())
    }
    pub fn active(&self) -> bool {
        self.pos.is_some()
    }
}

/// Whether the OS asks for less motion: Windows "Animation effects" off (`SPI_GETCLIENTAREAANIMATION`), macOS
/// Reduce motion (`com.apple.universalaccess reduceMotion`). The root view applies it with `App::set_reduce_motion`.
pub fn os_reduce_motion() -> bool {
    #[cfg(target_os = "windows")]
    {
        #[link(name = "user32")]
        extern "system" {
            fn SystemParametersInfoW(action: u32, param: u32, out: *mut core::ffi::c_void, ini: u32) -> i32;
        }
        const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
        let mut on: i32 = 1;
        // SAFETY: the action writes one BOOL to `out`, which points at a live i32.
        let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&mut on as *mut i32).cast(), 0) };
        ok != 0 && on == 0
    }
    #[cfg(target_os = "macos")]
    {
        use core::ffi::{c_char, c_void};
        type Ref = *const c_void;
        #[link(name = "CoreFoundation", kind = "framework")]
        extern "C" {
            fn CFStringCreateWithCString(alloc: Ref, s: *const c_char, encoding: u32) -> Ref;
            fn CFPreferencesCopyAppValue(key: Ref, app: Ref) -> Ref;
            fn CFBooleanGetTypeID() -> usize;
            fn CFGetTypeID(r: Ref) -> usize;
            fn CFBooleanGetValue(b: Ref) -> u8;
            fn CFRelease(r: Ref);
        }
        const UTF8: u32 = 0x0800_0100;
        // SAFETY: CoreFoundation calls on strings we create and release; the copied value is checked to be a boolean
        // before it is read, and released after.
        unsafe {
            let key = CFStringCreateWithCString(core::ptr::null(), c"reduceMotion".as_ptr(), UTF8);
            let app = CFStringCreateWithCString(core::ptr::null(), c"com.apple.universalaccess".as_ptr(), UTF8);
            let v = CFPreferencesCopyAppValue(key, app);
            let on = !v.is_null() && CFGetTypeID(v) == CFBooleanGetTypeID() && CFBooleanGetValue(v) != 0;
            if !v.is_null() {
                CFRelease(v);
            }
            CFRelease(key);
            CFRelease(app);
            on
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        false
    }
}

/// CSS cubic-bezier(x1, y1, x2, y2) evaluated at time `x` (bisection on the x polynomial).
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let bez = |a: f32, b: f32, t: f32| 3.0 * (1.0 - t) * (1.0 - t) * t * a + 3.0 * (1.0 - t) * t * t * b + t * t * t;
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    let mut t = x;
    for _ in 0..32 {
        let v = bez(x1, x2, t);
        if (v - x).abs() < 1e-6 {
            break;
        }
        if v < x {
            lo = t
        } else {
            hi = t
        }
        t = (lo + hi) / 2.0;
    }
    bez(y1, y2, t)
}

thread_local! {
    /// A fixed clock for offscreen shots and tests; `None` reads the real clock.
    static VIRTUAL_NOW: Cell<Option<Instant>> = const { Cell::new(None) };
    /// How far tests have moved the real clock on ([`skip_ahead`]): zero in the app.
    static SKIPPED: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

pub fn now() -> Instant {
    VIRTUAL_NOW.with(|v| v.get()).unwrap_or_else(|| Instant::now() + skipped())
}

/// For tests: the real clock moves on by `d` at once, so a wait on it (a guard's 500 ms) costs no sleep. A pinned
/// clock ([`set_virtual_now`]) still reads as pinned.
pub fn skip_ahead(d: Duration) {
    SKIPPED.with(|s| s.set(s.get() + d));
}

/// The sum of [`skip_ahead`] on this thread.
pub fn skipped() -> Duration {
    SKIPPED.with(Cell::get)
}

/// Whether the clock is held (an offscreen shot or a test): nothing that starts "now" can ever advance.
pub fn fixed_clock() -> bool {
    VIRTUAL_NOW.with(|v| v.get()).is_some()
}

/// Decorative loops (live pilot marks, spinners, the recording waveform) redraw at most this often: 30 a second, not
/// every vsync (PERFORMANCE.md slice B). The shimmer's band is the one loop on display frames ([`fluid_frame_in`]).
pub const DECORATIVE_FRAME: Duration = Duration::from_millis(33);

/// One frame of the spec's 60 Hz clock.
pub const FRAME: Duration = Duration::from_millis(16);

thread_local! {
    /// Views with a decorative redraw scheduled, and whether the one timer that redraws them all is set.
    static TICKING: RefCell<std::collections::HashSet<EntityId>> = Default::default();
    static ARMED: Cell<bool> = const { Cell::new(false) };
}

/// Asks for the next frame of a decorative loop. User-driven motion (hover, toggles, sliders,
/// overlays) keeps `request_animation_frame`; loops that only decorate use this instead: one redraw
/// of the drawing view 33 ms later, and none while the window is in the background (the loop holds
/// its pose until the window is active again) or while the clock is frozen (scene renders). One
/// timer serves every loop, so loops never drift apart into extra frames.
pub fn decorative_frame(window: &mut Window, cx: &App) {
    if resting() || VIRTUAL_NOW.with(|v| v.get()).is_some() || !window.is_window_active() {
        return;
    }
    ASKS.with(|a| a.set(a.get() + 1));
    TICKING.with(|t| t.borrow_mut().insert(window.current_view()));
    if ARMED.with(|a| a.replace(true)) {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(DECORATIVE_FRAME).await;
        ARMED.with(|a| a.set(false));
        let views = TICKING.with(|t| std::mem::take(&mut *t.borrow_mut()));
        cx.update(|cx| views.into_iter().for_each(|v| cx.notify(v)));
    })
    .detach();
}

/// [`decorative_frame`] for a loop painted in `bounds` (call it while painting): nothing is scheduled
/// while no part of `bounds` is on screen (scrolled out of a clipped box, or outside the window), so a
/// loop out of view costs nothing until a scroll or an event draws it into view.
pub fn decorative_frame_in(bounds: gpui::Bounds<gpui::Pixels>, window: &mut gpui::Window, cx: &gpui::App) {
    if window.content_mask().bounds.intersects(&bounds) {
        decorative_frame(window, cx);
    }
}

thread_local! {
    static WAKES: RefCell<std::collections::HashMap<EntityId, Instant>> = Default::default();
}

/// A loop that holds still asks for no frames, only one redraw of its view `after` from now (no frame is requested before
/// it); nothing is scheduled while no part of `bounds` is on screen, or while the window is in the background or the
/// clock is frozen. A wake already pending for the view that is no later than this one serves it.
pub fn decorative_wake_in(bounds: gpui::Bounds<gpui::Pixels>, after: Duration, window: &mut Window, cx: &App) {
    if resting() || VIRTUAL_NOW.with(|v| v.get()).is_some() || !window.is_window_active() || !window.content_mask().bounds.intersects(&bounds) {
        return;
    }
    let (view, at) = (window.current_view(), Instant::now() + after);
    if WAKES.with(|w| w.borrow().get(&view).is_some_and(|due| *due <= at && *due > Instant::now())) {
        return;
    }
    WAKES.with(|w| w.borrow_mut().insert(view, at));
    cx.spawn(async move |cx| {
        cx.background_executor().timer(after).await;
        WAKES.with(|w| {
            let mut w = w.borrow_mut();
            if w.get(&view) == Some(&at) {
                w.remove(&view);
            }
        });
        cx.update(|cx| cx.notify(view));
    })
    .detach();
}

/// A live count of seconds (a run's "Working for 10s") wakes this long after its second turns, so the second it
/// reads has turned.
const SECOND_LATE: Duration = Duration::from_millis(20);

/// How long a live count of seconds that has run `elapsed_ms` waits for its next whole second: a timer's wait, not a
/// motion, a little after the second turns ([`SECOND_LATE`]).
pub fn until_next_second(elapsed_ms: u64) -> Duration {
    Duration::from_millis(1000 - elapsed_ms % 1000) + SECOND_LATE
}

/// How many display frames in a row a draw that waits on a layout (an anchor's first bounds, a scroller's height) may ask
/// for before it gives up: one that is hidden or 0 high never gets a layout, and an unbounded wait drew forever.
pub const LAYOUT_RETRIES: u8 = 8;

/// How long a theme fade waits for a display frame before it lands: twice its own length. A window the system does not
/// draw (minimized, covered) gets no frames, and the switch must never hold the old colours.
pub const THEME_STALL: Duration = ease::THEME.dur.saturating_mul(2);

/// A draw's wait for a layout, a frame at a time and at most [`LAYOUT_RETRIES`] frames in a row.
#[derive(Debug, Default)]
pub struct LayoutWait(Cell<u8>);

impl LayoutWait {
    pub const fn new() -> Self {
        Self(Cell::new(0))
    }
    /// Asks for the next frame while tries are left and says so; false once they are spent, and the caller drops
    /// what it waited to do.
    pub fn retry(&self, window: &mut Window) -> bool {
        let n = self.0.get();
        if n >= LAYOUT_RETRIES {
            return false;
        }
        self.0.set(n + 1);
        window.request_animation_frame();
        true
    }
    /// The layout came: the next wait starts with every try.
    pub fn reset(&self) {
        self.0.set(0);
    }
}

/// [`decorative_frame_in`] for a loop that reads as fluid only when it moves on every display frame: the shimmer's
/// band, which stepped at the timer's 30 a second. It asks for the drawing view's next frame, under the same rules:
/// nothing at rest, with the clock held, in a background window or while no part of `bounds` is on screen.
pub fn fluid_frame_in(bounds: gpui::Bounds<gpui::Pixels>, window: &mut gpui::Window) {
    if resting() || VIRTUAL_NOW.with(|v| v.get()).is_some() || !window.is_window_active() || !window.content_mask().bounds.intersects(&bounds) {
        return;
    }
    ASKS.with(|a| a.set(a.get() + 1));
    window.request_animation_frame();
}

/// [`decorative_probe`] on display frames ([`fluid_frame_in`]).
pub fn fluid_probe() -> impl gpui::IntoElement {
    use gpui::Styled;
    gpui::canvas(|_, _, _| (), |bounds, _, window, _| fluid_frame_in(bounds, window)).absolute().size_full()
}

/// For a loop built while rendering (the spinner, the recording waveform): an invisible
/// full-size probe to put inside the animated element, which asks for the loop's next frame only
/// when the element is painted on screen ([`decorative_frame_in`]).
pub fn decorative_probe() -> impl gpui::IntoElement {
    use gpui::Styled;
    gpui::canvas(|_, _, _| (), |bounds, _, window, cx| decorative_frame_in(bounds, window, cx)).absolute().size_full()
}

thread_local! {
    static ASKS: Cell<usize> = const { Cell::new(0) };
    static DRAWS: Cell<usize> = const { Cell::new(0) };
}

/// Renders of staged loops and of [`still`] parts so far on this thread (tests count them).
pub fn renders() -> (usize, usize) {
    (DRAWS.with(Cell::get), STILLS.with(Cell::get))
}

// Loops drawn above cached views ------------------------------------------------------------------

/// How a decorative loop draws: in place (`None`, its own size) or on a stage (`Some`, its stand-in's).
pub type Draw = Rc<dyn Fn(Option<Size<Pixels>>, &mut Window, &mut App) -> AnyElement>;

struct Spot {
    key: ElementId,
    bounds: Bounds<Pixels>,
    mask: ContentMask<Pixels>,
    text: TextStyle,
    draw: Draw,
}

#[derive(Default)]
struct Spots {
    list: Vec<Spot>,
    layer: bool,
    /// The stages of views drawn inside the owner ([`Stage::adopt`]), drawn with its own.
    kids: Vec<Stage>,
}

/// The decorative loops of a cached view (`Entity::cached`), drawn above it by [`Stage::layer`]: the view
/// lays out a still stand-in where a loop sits, and the loop is a small view of its own, so a loop frame
/// re-renders that view alone and the cached view is reused as drawn.
#[derive(Clone, Default)]
pub struct Stage(Rc<RefCell<Spots>>);

thread_local! {
    /// The stage loops built now go to: the part being built and how many loops it has so far.
    static SCOPE: RefCell<Option<(Stage, Arc<ElementId>, usize)>> = const { RefCell::new(None) };
}

impl Stage {
    /// Forgets the loops of the last render: the owning view calls it first thing as it renders.
    pub fn clear(&self) {
        let mut s = self.0.borrow_mut();
        s.list.clear();
        s.kids.clear();
    }

    /// `kid`'s loops draw with this stage's: `kid` is the stage of a view drawn inside this stage's owner (a
    /// sub-thread in a panel beside its chat). Staged where this stage is drawn above the owner, in place where it is
    /// not. A view that had been a page of its own kept its loops on a stage only that page drew, so beside a chat its
    /// moving words were never drawn. The owner calls it as it renders, on every render.
    pub fn adopt(&self, kid: &Stage) {
        if Rc::ptr_eq(&self.0, &kid.0) {
            return;
        }
        let layer = self.0.borrow().layer;
        kid.0.borrow_mut().layer = layer;
        let mut s = self.0.borrow_mut();
        if !s.kids.iter().any(|k| Rc::ptr_eq(&k.0, &kid.0)) {
            s.kids.push(kid.clone());
        }
    }

    /// Builds part `key` of the owner with its loops staged here. Before a layer is placed (a view drawn
    /// on its own, as in tests) loops draw in place.
    pub fn scope<R>(&self, key: impl Into<ElementId>, f: impl FnOnce() -> R) -> R {
        if !self.0.borrow().layer {
            return f();
        }
        let outer = SCOPE.with(|s| s.replace(Some((self.clone(), Arc::new(key.into()), 0))));
        let r = f();
        SCOPE.with(|s| *s.borrow_mut() = outer);
        r
    }

    /// Draws the staged loops, each over its stand-in and in its clip. Place it after the cached view,
    /// in the same parent, on every frame.
    pub fn layer(&self) -> impl IntoElement {
        Layer(Stages::of(vec![self.live()]))
    }

    /// The stage, its loops staged from now on: an owner that draws its layer elsewhere (outside a cached view
    /// around this one, see [`Stages`]) marks it live before the view it serves renders.
    pub fn live(&self) -> Stage {
        self.0.borrow_mut().layer = true;
        self.clone()
    }
}

/// The live stages of a cached view's content, drawn above that view by [`Stages::layer`]: the content hands them
/// over as it renders ([`Stages::set`]) and the layer reads them as it draws, after the view, so a frame that
/// reuses the view as drawn still draws the loops of its last render.
#[derive(Clone, Default)]
pub struct Stages(Rc<RefCell<Vec<Stage>>>);

impl Stages {
    fn of(list: Vec<Stage>) -> Self {
        Self(Rc::new(RefCell::new(list)))
    }

    /// The stages the content drew last (each marked live).
    pub fn set(&self, list: Vec<Stage>) {
        *self.0.borrow_mut() = list.iter().map(Stage::live).collect();
    }

    /// Draws the loops of every stage set last, each over its stand-in and in its clip. Place it after the
    /// cached view, on every frame.
    pub fn layer(&self) -> impl IntoElement {
        Layer(self.clone())
    }
}

/// True while a loop built now goes to a stage (see [`stand_in`]).
pub fn staging() -> bool {
    SCOPE.with(|s| s.borrow().is_some())
}

/// Builds `f` with its loops drawn in place, not on the stage: a part that moves or fades on its own (a card swiping
/// out) keeps its loops in its offset and opacity, which a stage above the view cannot see.
pub fn in_place<R>(f: impl FnOnce() -> R) -> R {
    let outer = SCOPE.with(|s| s.replace(None));
    let r = f();
    SCOPE.with(|s| *s.borrow_mut() = outer);
    r
}

/// Inside a [`Stage::scope`]: `stand_in`, laid out like the loop and drawn invisible, records where the
/// loop goes; `draw` draws the loop there on the stage's layer.
pub fn stand_in(stand_in: Div, draw: impl Fn(Option<Size<Pixels>>, &mut Window, &mut App) -> AnyElement + 'static) -> Div {
    let Some((stage, key)) = SCOPE.with(|s| {
        s.borrow_mut().as_mut().map(|(stage, part, n)| {
            *n += 1;
            (stage.clone(), ElementId::NamedChild(part.clone(), n.to_string().into()))
        })
    }) else {
        return stand_in.child(InPlace(Rc::new(draw)));
    };
    let draw: Draw = Rc::new(draw);
    let probe = canvas(
        move |bounds, window, _| {
            let mut s = stage.0.borrow_mut();
            s.list.retain(|o| o.key != key);
            s.list.push(Spot { key, bounds, mask: window.content_mask(), text: window.text_style(), draw });
        },
        |_, _, _, _| {},
    );
    stand_in.child(probe.absolute().top_0().left_0().size_full())
}

#[derive(IntoElement)]
struct InPlace(Draw);

impl RenderOnce for InPlace {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        (self.0)(None, window, cx)
    }
}

/// A staged loop's identity: the view a loop frame notifies.
struct LoopId;

struct Loop {
    id: Entity<LoopId>,
    size: Size<Pixels>,
    draw: Draw,
}

impl gpui::View for Loop {
    fn entity_id(&self) -> Option<EntityId> {
        Some(self.id.entity_id())
    }

    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Read, so the window tracks the loop and its notify draws a frame.
        self.id.read(cx);
        DRAWS.with(|d| d.set(d.get() + 1));
        (self.draw)(Some(self.size), window, cx)
    }
}

struct Layer(Stages);

impl IntoElement for Layer {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

/// Every field of `s` as a refinement: a staged loop inherits the text style its stand-in had.
fn refinement(s: &TextStyle) -> TextStyleRefinement {
    TextStyleRefinement {
        color: Some(s.color),
        font_family: Some(s.font_family.clone()),
        font_features: Some(s.font_features.clone()),
        font_fallbacks: s.font_fallbacks.clone(),
        font_size: Some(s.font_size),
        line_height: Some(s.line_height),
        font_weight: Some(s.font_weight),
        font_style: Some(s.font_style),
        background_color: s.background_color,
        underline: s.underline,
        strikethrough: s.strikethrough,
        white_space: Some(s.white_space),
        text_overflow: s.text_overflow.clone(),
        text_align: Some(s.text_align),
        line_clamp: s.line_clamp,
    }
}

impl Element for Layer {
    type RequestLayoutState = ();
    type PrepaintState = Vec<(ContentMask<Pixels>, TextStyleRefinement, AnyElement)>;

    fn id(&self) -> Option<ElementId> {
        Some("stage".into())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let style = Style { position: gpui::Position::Absolute, ..Style::default() };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) -> Self::PrepaintState {
        // Each stage, then the stages it adopted.
        let stages: Vec<Stage> = self.0 .0.borrow().iter().flat_map(|s| std::iter::once(s.clone()).chain(s.0.borrow().kids.clone())).collect();
        let spots: Vec<_> = stages
            .iter()
            .enumerate()
            .flat_map(|(i, stage)| stage.0.borrow().list.iter().map(|s| (i, s.key.clone(), s.bounds, s.mask, refinement(&s.text), s.draw.clone())).collect::<Vec<_>>())
            .collect();
        spots
            .into_iter()
            .map(|(i, key, bounds, mask, text, draw)| {
                let id = window.with_id(i, |window| {
                    window.with_global_id(key, |gid, window| {
                        window.with_element_state(gid, |id: Option<Entity<LoopId>>, _| {
                            let id = id.unwrap_or_else(|| cx.new(|_| LoopId));
                            (id.clone(), id)
                        })
                    })
                });
                let mut el = ViewElement::new(Loop { id, size: bounds.size, draw }).into_any_element();
                window.with_content_mask(Some(mask), |window| {
                    window.with_text_style(Some(text.clone()), |window| {
                        el.layout_as_root(bounds.size.into(), window, cx);
                        el.prepaint_at(bounds.origin, window, cx);
                    })
                });
                (mask, text, el)
            })
            .collect()
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), loops: &mut Self::PrepaintState, window: &mut Window, cx: &mut App) {
        for (mask, text, el) in loops {
            window.with_content_mask(Some(*mask), |window| window.with_text_style(Some(text.clone()), |window| el.paint(window, cx)));
        }
    }
}

// Parts that stay as drawn ------------------------------------------------------------------------

thread_local! {
    static STILLS: Cell<usize> = const { Cell::new(0) };
}

/// Builds a [`still`] part's root (its style is the part's layout while it is cached).
pub type Build = Rc<dyn Fn(&mut Window, &mut App) -> Div>;

#[derive(Default)]
struct Still {
    key: Option<u64>,
    build: Option<Build>,
    style: Option<StyleRefinement>,
    stage: Stage,
}

impl Render for Still {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        STILLS.with(|s| s.set(s.get() + 1));
        self.stage.clear();
        let build = self.build.clone().expect("a still part is built after its key is set");
        let mut root = self.stage.scope("still", || build(window, cx));
        self.style = Some(root.style().clone());
        root
    }
}

/// A part of a page drawn again only when `key` (a digest of everything it shows) changes, or when GPUI
/// refreshes, resizes or notifies it: otherwise a cached view, reused as drawn by a loop frame elsewhere.
/// `make` gives the part's builder (called only when `key` changed). The part's own loops go to the
/// returned stage: draw its [`Stage::layer`] right after the part.
pub fn still(id: impl Into<ElementId>, key: u64, make: impl FnOnce() -> Build, window: &mut Window, cx: &mut App) -> (AnyElement, Stage) {
    let part = window.use_keyed_state(id, cx, |_, _| Still::default());
    let (fresh, stage) = part.update(cx, |s, _| {
        let fresh = s.key != Some(key) || s.style.is_none();
        if fresh {
            s.key = Some(key);
            s.build = Some(make());
        }
        (fresh, s.stage.clone())
    });
    // A new key draws uncached this frame (a notify now would only reach the next frame), then cached.
    let el = match part.read(cx).style.clone() {
        Some(style) if !fresh => part.cached(style).into_any_element(),
        _ => part.into_any_element(),
    };
    (el, stage)
}

/// Decorative frames asked for so far on this thread: one per loop drawn on screen (tests count them).
pub fn decorative_asks() -> usize {
    ASKS.with(Cell::get)
}

/// True while `view` has a decorative redraw pending (tests).
pub fn decorative_pending(view: gpui::EntityId) -> bool {
    TICKING.with(|t| t.borrow().contains(&view))
}

pub fn set_virtual_now(t: Option<Instant>) {
    VIRTUAL_NOW.with(|v| v.set(t));
}

/// For tests: every motion started so far runs out. The motion clock (pinned with [`set_virtual_now`], or the real one
/// through [`skip_ahead`]) moves on by [`SETTLE_PAST`], past the longest token; the caller then draws a frame. A test
/// that checks a surface the frame after it opens or closes waits out its motion this way (round 2, lane M).
pub fn run_out() {
    match VIRTUAL_NOW.with(|v| v.get()) {
        Some(t) => set_virtual_now(Some(t + SETTLE_PAST)),
        None => skip_ahead(SETTLE_PAST),
    }
}

/// A value animated from where it is now to a target over a duration on a curve.
#[derive(Clone, Copy, Debug)]
pub struct Tween {
    from: f32,
    to: f32,
    start: Instant,
    dur: Duration,
    curve: Curve,
}

impl Tween {
    pub fn new(v: f32) -> Self {
        Self { from: v, to: v, start: now(), dur: Duration::ZERO, curve: Curve::Linear }
    }
    fn progress(&self) -> f32 {
        self.progress_at(now())
    }
    fn progress_at(&self, at: Instant) -> f32 {
        if resting() || self.dur.is_zero() {
            1.0
        } else {
            (at.saturating_duration_since(self.start).as_secs_f32() / self.dur.as_secs_f32()).min(1.0)
        }
    }
    pub fn value(&self) -> f32 {
        self.value_at(now())
    }
    /// [`Self::value`] at moment `at` (a motion-blur sample a little in the past).
    pub fn value_at(&self, at: Instant) -> f32 {
        self.from + (self.to - self.from) * self.curve.apply(self.progress_at(at))
    }
    pub fn target(&self) -> f32 {
        self.to
    }
    pub fn active(&self) -> bool {
        self.progress() < 1.0
    }
    /// Retarget from the current value, so an interrupted animation never jumps.
    pub fn to(&mut self, to: f32, dur: Duration, curve: Curve) {
        self.to_at(to, dur, curve, now());
    }
    /// [`Self::to`] as from moment `at` (a frame ago: a surface first drawn one frame into its entrance).
    pub fn to_at(&mut self, to: f32, dur: Duration, curve: Curve, at: Instant) {
        self.from = self.value_at(at);
        self.to = to;
        self.start = at;
        self.dur = dur;
        self.curve = curve;
    }
    /// Jump to `v` with no animation.
    pub fn set(&mut self, v: f32) {
        *self = Self::new(v);
    }
}

/// A value on a [`Spring`] that a retarget never restarts: [`Sprung::to`] heads for the new target from where the value
/// is, so a move reversed mid-flight turns back instead of jumping or starting over (people open things
/// several times in a row, or close one at once). A retarget the same way keeps its speed; a reversal drops it, so
/// the value turns back on the next frame rather than coasting on toward what it left. GPUI's `with_animation` restarts
/// per element id; this is an interruptible spring in closed form on the motion clock. It rests once it is within
/// `rest` of its target and all but still, and always while scenes draw at rest.
#[derive(Clone, Copy, Debug)]
pub struct Sprung {
    from: f32,
    vel: f32,
    to: f32,
    start: Instant,
    spring: Spring,
    rest: f32,
}

impl Sprung {
    /// Still at `v`; it rests within a thousandth of its target (a 0 to 1 share or presence).
    pub fn new(v: f32) -> Self {
        Self { from: v, vel: 0.0, to: v, start: now(), spring: spring::SNAP, rest: 1e-3 }
    }
    /// The same, resting within `rest` of its target (a quarter pixel for a length in CSS px).
    pub fn resting_within(mut self, rest: f32) -> Self {
        self.rest = rest;
        self
    }
    /// Offset from the target and velocity (per second) `t` seconds after the last retarget.
    fn state(&self, t: f32) -> (f32, f32) {
        let (w, z, c1, v0) = (self.spring.omega, self.spring.zeta, self.from - self.to, self.vel);
        if z < 1.0 {
            let wd = w * (1.0 - z * z).sqrt();
            let c2 = (v0 + z * w * c1) / wd;
            let (e, (s, c)) = ((-z * w * t).exp(), (wd * t).sin_cos());
            (e * (c1 * c + c2 * s), e * ((c2 * wd - z * w * c1) * c - (c1 * wd + z * w * c2) * s))
        } else if z == 1.0 {
            let (c2, e) = (v0 + w * c1, (-w * t).exp());
            ((c1 + c2 * t) * e, (c2 - w * (c1 + c2 * t)) * e)
        } else {
            let r = w * (z * z - 1.0).sqrt();
            let (r1, r2) = (-z * w + r, -z * w - r);
            let a = (v0 - r2 * c1) / (r1 - r2);
            let (e1, e2) = ((r1 * t).exp(), (r2 * t).exp());
            (a * e1 + (c1 - a) * e2, r1 * a * e1 + r2 * (c1 - a) * e2)
        }
    }
    /// The live offset and velocity at `at`, or `None` once it rests there.
    fn moving_at(&self, at: Instant) -> Option<(f32, f32)> {
        let t = at.saturating_duration_since(self.start).as_secs_f32();
        if resting() || t >= SETTLE_PAST.as_secs_f32() {
            return None;
        }
        let (d, v) = self.state(t);
        (d.abs() > self.rest || v.abs() > self.rest * self.spring.omega).then_some((d, v))
    }
    pub fn value(&self) -> f32 {
        self.value_at(now())
    }
    /// [`Self::value`] at moment `at` (a motion-blur sample a little in the past).
    pub fn value_at(&self, at: Instant) -> f32 {
        self.moving_at(at).map_or(self.to, |(d, _)| self.to + d)
    }
    /// How fast it moves now, per second: zero at rest.
    pub fn velocity(&self) -> f32 {
        self.velocity_at(now())
    }
    pub fn velocity_at(&self, at: Instant) -> f32 {
        self.moving_at(at).map_or(0.0, |(_, v)| v)
    }
    pub fn target(&self) -> f32 {
        self.to
    }
    pub fn active(&self) -> bool {
        self.moving_at(now()).is_some()
    }
    /// Heads for `to` on `spring` from where it is: as fast as it moves now when that is toward `to`, from still when
    /// it reverses.
    pub fn to(&mut self, to: f32, spring: Spring) {
        self.to_at(to, spring, now());
    }
    /// [`Self::to`] as from moment `at`.
    pub fn to_at(&mut self, to: f32, spring: Spring, at: Instant) {
        let (x, v) = (self.value_at(at), self.velocity_at(at));
        let v = if v * (to - x) > 0.0 { v } else { 0.0 };
        *self = Self { from: x, vel: v, to, start: at, spring, rest: self.rest };
    }
    /// Jumps to `v`, still (reduced motion).
    pub fn set(&mut self, v: f32) {
        *self = Self { from: v, vel: 0.0, to: v, start: now(), spring: self.spring, rest: self.rest };
    }
}

/// Motion blur (it passes for motion). GPUI has no blur filter for an element, so a
/// moving surface is drawn as the camera would see it over a short shutter: a solid fill as the exact coverage of its
/// sweep ([`blur::sweep`]), content as a few sub-frame samples averaged ([`blur::layers`]). Only while it moves, never
/// at rest, never under reduced motion, and on unless switched off (`SEQUENCE_MOTION_BLUR=0`).
pub mod blur {
    use std::sync::atomic::{AtomicU8, Ordering};
    use std::time::{Duration, Instant};

    /// How many sub-frame samples a content layer draws while it moves.
    pub const SAMPLES: usize = 3;
    /// The shutter: a 180 degree shutter at 60 Hz, so a move smears the same length at 60 and 120 Hz.
    pub const SHUTTER: Duration = Duration::from_millis(8);
    /// A sweep shorter than this (px) draws as the plain surface: no blur on a move too slow to see one.
    pub const MIN_SWEEP: f32 = 0.75;

    /// 0 off, 1 on, 2 not read yet.
    static SWITCH: AtomicU8 = AtomicU8::new(2);

    /// What `SEQUENCE_MOTION_BLUR` asks for: on unless it is `0` (motion blur is on by
    /// default). Reduced motion still turns it off ([`on`]).
    pub fn switch_from(env: Option<&str>) -> bool {
        env.map(str::trim) != Some("0")
    }

    /// The one switch: on by default; `SEQUENCE_MOTION_BLUR=0` turns it off for the run.
    pub fn enabled() -> bool {
        match SWITCH.load(Ordering::Relaxed) {
            2 => {
                let on = switch_from(std::env::var("SEQUENCE_MOTION_BLUR").ok().as_deref());
                SWITCH.store(on as u8, Ordering::Relaxed);
                on
            }
            v => v == 1,
        }
    }

    /// Sets the switch for this run (tests, the frame bench).
    pub fn set_enabled(on: bool) {
        SWITCH.store(on as u8, Ordering::Relaxed);
    }

    /// Whether moves draw blurred now: switched on, motion not reduced, not a scene drawn at rest.
    pub fn on(cx: &gpui::App) -> bool {
        enabled() && !cx.reduce_motion() && !super::resting()
    }

    /// The moments a frame's samples are taken, oldest first, across the shutter that closes at `now`.
    pub fn moments(now: Instant) -> [Instant; SAMPLES] {
        std::array::from_fn(|i| now - SHUTTER.mul_f32((SAMPLES - 1 - i) as f32 / (SAMPLES - 1) as f32))
    }

    /// Content samples, each a value that grows with how much the surface covers (a pane's drawn width), with the
    /// alpha to paint it at: ordered from the least covering to the most, sample `i` at `1/i`, so painting them in
    /// order leaves on every pixel the average of the samples that cover it (the box filter of a shutter).
    pub fn layers(cover: [f32; SAMPLES]) -> [(f32, f32); SAMPLES] {
        let mut v = cover;
        v.sort_by(f32::total_cmp);
        std::array::from_fn(|i| (v[i], 1.0 / (i + 1) as f32))
    }

    /// A solid span of length `len` that moved from `from` to `to` (its leading coordinate) during the shutter: the
    /// three bands of its time-averaged coverage, as `(start, end, alpha at start, alpha at end)` along the move. A
    /// short sweep (under [`MIN_SWEEP`]) is the span itself.
    pub fn sweep(from: f32, to: f32, len: f32) -> Vec<(f32, f32, f32, f32)> {
        let d = (to - from).abs();
        if d < MIN_SWEEP || len <= 0.0 {
            return vec![(to, to + len, 1.0, 1.0)];
        }
        let lo = from.min(to);
        let (short, long) = (d.min(len), d.max(len));
        let peak = (len / d).min(1.0);
        let mut out = vec![(lo, lo + short, 0.0, peak)];
        if long > short {
            out.push((lo + short, lo + long, peak, peak));
        }
        out.push((lo + long, lo + d + len, peak, 0.0));
        out
    }

    /// A solid selection fill `len` long that moved along one axis from `then` to `now` (its leading coordinate) over
    /// the shutter, drawn as its [`sweep`]: a div placed and sized along that axis (`top`/`h` when `vertical`, else
    /// `left`/`w`), its bands inside. The caller places it on the other axis. A sweep too short to see is the plain fill.
    pub fn swept(vertical: bool, then: f32, now: f32, len: f32, fill: gpui::Hsla, radius: f32) -> gpui::Div {
        use gpui::{div, ParentElement, Styled};
        let u = crate::units::u;
        let bands = sweep(then, now, len);
        let start = bands[0].0;
        let span = bands.last().map_or(len, |b| b.1) - start;
        let ink = |k: f32| gpui::Hsla { a: fill.a * k, ..fill };
        let mut out = div().absolute();
        out = if vertical { out.top(u(start)).h(u(span)) } else { out.left(u(start)).w(u(span)) };
        for (a0, a1, k0, k1) in bands {
            let band = div().absolute();
            let band = if vertical { band.left_0().right_0().top(u(a0 - start)).h(u(a1 - a0)) } else { band.top_0().bottom_0().left(u(a0 - start)).w(u(a1 - a0)) };
            out = out.child(if k0 == k1 {
                band.rounded(u(radius)).bg(ink(k0))
            } else {
                band.bg(gpui::linear_gradient(if vertical { 180. } else { 90. }, gpui::linear_color_stop(ink(k0), 0.), gpui::linear_color_stop(ink(k1), 1.)))
            });
        }
        out
    }
}

/// The morphing selection (it holds the same sidebar element and changes size as it lands, morphing with the
/// motion). A selection's highlight is one element: when the selection jumps it travels
/// from the old place to the new one, keeping the old shape for the first part of the move and resolving its size and
/// corner radius into the new one as it lands. Only the highlight moves: what it selects is live on the first frame.
pub mod morph {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use gpui::{div, Div, Styled, Window};

    use super::{ease, Transition};

    /// A highlight's box and corner radius (CSS px).
    #[derive(Clone, Copy, Debug, PartialEq, Default)]
    pub struct Shape {
        pub x: f32,
        pub y: f32,
        pub w: f32,
        pub h: f32,
        pub r: f32,
    }

    impl Shape {
        pub const fn new(x: f32, y: f32, w: f32, h: f32, r: f32) -> Self {
            Self { x, y, w, h, r }
        }
    }

    /// The share of the move the old shape is held for before it starts to resolve into the new one.
    pub const HOLD: f32 = 0.35;

    /// How far the size and radius have resolved when the travel is at `p` (0 to 1): nothing while it is held, then a
    /// smooth step that lands with the travel.
    pub fn size_k(p: f32) -> f32 {
        let s = ((p - HOLD) / (1.0 - HOLD)).clamp(0.0, 1.0);
        s * s * (3.0 - 2.0 * s)
    }

    /// The highlight `p` of the way from `a` to `b`: its centre travels on `p`, its size and radius on [`size_k`].
    pub fn at(a: Shape, b: Shape, p: f32) -> Shape {
        let l = |x: f32, y: f32, k: f32| x + (y - x) * k;
        let k = size_k(p);
        let (cx, cy) = (l(a.x + a.w / 2.0, b.x + b.w / 2.0, p), l(a.y + a.h / 2.0, b.y + b.h / 2.0, p));
        let (w, h) = (l(a.w, b.w, k), l(a.h, b.h, k));
        Shape { x: cx - w / 2.0, y: cy - h / 2.0, w, h, r: l(a.r, b.r, k) }
    }

    /// The highlight drawn `tr` of the way from `a` to `b`, filled with `ink`. With motion blur on and the move long
    /// enough to see, it is its sweep along the move's main axis over the shutter ([`super::blur::swept`]).
    pub fn fill(a: Shape, b: Shape, tr: Transition, ink: gpui::Hsla, window: &mut Window, cx: &gpui::App) -> Div {
        let u = crate::units::u;
        let s = at(a, b, tr.tick(window, cx));
        let plain = || div().absolute().left(u(s.x)).top(u(s.y)).w(u(s.w)).h(u(s.h)).rounded(u(s.r)).bg(ink);
        if !tr.active() || !super::blur::on(cx) {
            return plain();
        }
        let [then, .., now] = super::blur::moments(super::now()).map(|m| at(a, b, tr.progress_at(m)));
        if (now.y - then.y).abs() >= (now.x - then.x).abs() {
            super::blur::swept(true, then.y, now.y, s.h, ink, s.r).left(u(s.x)).w(u(s.w))
        } else {
            super::blur::swept(false, then.x, now.x, s.w, ink, s.r).top(u(s.y)).h(u(s.h))
        }
    }

    struct Track {
        from: Shape,
        to: Shape,
        pick: u64,
        tr: Transition,
    }

    thread_local! {
        /// Each keyed highlight's move, kept by key so it survives a page that redraws the whole control.
        static TRACKS: RefCell<HashMap<String, Track>> = Default::default();
    }

    /// The highlight keyed `key` over the selection `pick`, which sits at `want` now. A new pick morphs the highlight
    /// from where it is drawn to `want` over [`ease::SELECT`]; the same pick at a new place (a re-layout, a zoom)
    /// follows at once. Reduced motion lands at once, and so does a pick drawn while the window is covered: it gets no
    /// more frames, so that frame (a shot, the first one back) is the one seen. Returns the move to draw ([`fill`]).
    pub fn track(key: &str, pick: u64, want: Shape, window: &mut Window, cx: &gpui::App) -> (Shape, Shape, Transition) {
        track_with(key, pick, want, ease::SELECT, window, cx)
    }

    /// [`track`] over `e` (a tab indicator travels on [`ease::TAB`]).
    pub fn track_with(key: &str, pick: u64, want: Shape, e: super::Ease, window: &mut Window, cx: &gpui::App) -> (Shape, Shape, Transition) {
        let reduce = cx.reduce_motion() || !window.is_visible();
        let out = TRACKS.with(|m| {
            let mut m = m.borrow_mut();
            let t = m.entry(key.to_string()).or_insert_with(|| Track { from: want, to: want, pick, tr: Transition::done(e) });
            if t.pick != pick {
                let here = if t.tr.active() { at(t.from, t.to, t.tr.progress()) } else { t.to };
                *t = Track { from: here, to: want, pick, tr: if reduce { Transition::done(e) } else { Transition::start(e) } };
            } else if t.to != want {
                if t.tr.active() {
                    t.to = want;
                } else {
                    *t = Track { from: want, to: want, pick, tr: Transition::done(e) };
                }
            }
            (t.from, t.to, t.tr)
        });
        if out.2.active() {
            window.request_animation_frame();
        }
        out
    }
}

/// Spec 6: under reduced motion a colour or opacity change keeps a fade of at most this long.
pub const REDUCED_FADE: Duration = Duration::from_millis(120);

/// Duration `d`, or zero when motion is reduced.
pub fn dur(d: Duration, reduce: bool) -> Duration {
    if reduce {
        Duration::ZERO
    } else {
        d
    }
}

/// Duration `d` for a colour or opacity tween: reduced motion keeps the fade but caps it at
/// [`REDUCED_FADE`] (spec 6); movement uses [`dur`], which zeroes instead.
pub fn fade(d: Duration, reduce: bool) -> Duration {
    if reduce {
        d.min(REDUCED_FADE)
    } else {
        d
    }
}

/// Geometry of a toggle: track, knob, travel and the pressed knob width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToggleGeometry {
    pub track_w: f32,
    pub track_h: f32,
    pub knob: f32,
    pub inset: f32,
    pub pressed_knob: f32,
}

impl ToggleGeometry {
    /// Every toggle on the screens: 34 x 20, knob 16, 2 inset, travel 14 (UI pass OVERRIDE 5, grok.com measured). The
    /// press width scales 001's 18 to 22 by the knob ratio: 16 to 19.6.
    /// Good Company BRAND 16 had 46 x 28, big beside a 14 / 18 row, so it
    /// is 36 x 20 now, T3 Code's switch: a 16 knob at 2 in, travel 16; the press widens the knob by the same 22%.
    pub const SCREEN: Self = Self { track_w: 36.0, track_h: 20.0, knob: 16.0, inset: 2.0, pressed_knob: 19.5 };
    /// The 001 motion demo: 38 x 22, knob 18, travel 16, press widens to 22.
    pub const DEMO: Self = Self { track_w: 38.0, track_h: 22.0, knob: 18.0, inset: 2.0, pressed_knob: 22.0 };

    pub fn travel(&self) -> f32 {
        self.track_w - 2.0 * self.inset - self.knob
    }
    /// The track is a pill in every state (#345): half its height.
    pub fn track_radius(&self) -> f32 {
        self.track_h / 2.0
    }
    /// The thumb is a pill at rest and pressed (it widens along the track, never taller).
    pub fn knob_radius(&self) -> f32 {
        self.knob / 2.0
    }
}

/// The toggle's state machine: knob position, track colour mix and knob width.
#[derive(Clone, Copy, Debug)]
pub struct ToggleMotion {
    pub on: bool,
    pub geo: ToggleGeometry,
    knob_x: Tween,
    track: Tween,
    knob_w: Tween,
}

impl ToggleMotion {
    pub fn new(on: bool, geo: ToggleGeometry) -> Self {
        Self {
            on,
            geo,
            knob_x: Tween::new(if on { geo.travel() } else { 0.0 }),
            track: Tween::new(if on { 1.0 } else { 0.0 }),
            knob_w: Tween::new(geo.knob),
        }
    }
    pub fn press(&mut self, reduce: bool) {
        if !reduce {
            self.knob_w.to(self.geo.pressed_knob, ease::TOGGLE_PRESS.dur, ease::TOGGLE_PRESS.curve);
        }
    }
    /// The pointer left before release: the knob returns to its width, the state stays.
    pub fn cancel_press(&mut self, reduce: bool) {
        self.knob_w.to(self.geo.knob, dur(ease::TOGGLE_PRESS.dur, reduce), ease::TOGGLE_PRESS.curve);
    }
    /// Flips the toggle (on pointer release or Space).
    pub fn release(&mut self, reduce: bool) {
        self.set(!self.on, reduce);
    }
    pub fn set(&mut self, on: bool, reduce: bool) {
        self.on = on;
        let (x, c) = if on { (self.geo.travel(), 1.0) } else { (0.0, 0.0) };
        if reduce {
            // Reduced motion: no translate, colour change only.
            self.knob_x.set(x);
            self.knob_w.set(self.geo.knob);
            self.track.to(c, ease::TOGGLE_TRACK.dur, ease::TOGGLE_TRACK.curve);
        } else {
            self.knob_x.to(x, ease::TOGGLE_KNOB.dur, ease::TOGGLE_KNOB.curve);
            self.track.to(c, ease::TOGGLE_TRACK.dur, ease::TOGGLE_TRACK.curve);
            self.knob_w.to(self.geo.knob, ease::TOGGLE_PRESS.dur, ease::TOGGLE_PRESS.curve);
        }
    }
    /// Knob left edge relative to the inset, and its width. A pressed knob widens towards the
    /// middle of the track: rightwards at the off end, leftwards at the on end.
    pub fn knob(&self) -> (f32, f32) {
        let x = self.knob_x.value();
        let w = self.knob_w.value();
        let travel = self.geo.travel().max(1e-3);
        (x - (w - self.geo.knob) * (x / travel), w)
    }
    /// 0 = off colour, 1 = on colour.
    pub fn track_mix(&self) -> f32 {
        self.track.value()
    }
    pub fn active(&self) -> bool {
        self.knob_x.active() || self.track.active() || self.knob_w.active()
    }
}

/// The slider's state machine: value (0..1), thumb scale and value tip opacity.
#[derive(Clone, Copy, Debug)]
pub struct SliderMotion {
    pub steps: u32,
    pub dragging: bool,
    hovered: bool,
    value: Tween,
    thumb: Tween,
    tip: Tween,
}

impl SliderMotion {
    pub fn new(value: f32, steps: u32) -> Self {
        Self {
            steps: steps.max(1),
            dragging: false,
            hovered: false,
            value: Tween::new(value.clamp(0.0, 1.0)),
            thumb: Tween::new(1.0),
            tip: Tween::new(0.0),
        }
    }
    pub fn hover(&mut self, on: bool, reduce: bool) {
        self.hovered = on;
        if !self.dragging && !reduce {
            self.thumb.to(if on { 1.18 } else { 1.0 }, SLIDER_HOVER, Curve::EaseOut);
        }
    }
    /// Pointer down at `at` (0..1 along the track): the thumb jumps there and the tip fades in.
    pub fn press(&mut self, at: f32, reduce: bool) {
        self.dragging = true;
        // A click glides there in 120 ms (thumb and fill); a drag that follows takes over 1:1.
        self.value.to(at.clamp(0.0, 1.0), dur(SLIDER_SNAP, reduce), Curve::EaseOut);
        self.tip.to(1.0, SLIDER_TIP, Curve::Linear);
    }
    /// Drag: the thumb tracks the pointer with no easing.
    pub fn drag(&mut self, at: f32) {
        if self.dragging {
            self.value.set(at.clamp(0.0, 1.0));
        }
    }
    /// Release: snap to the nearest step over 120 ms ease-out, tip fades out.
    pub fn release(&mut self, reduce: bool) {
        self.dragging = false;
        let n = self.steps as f32;
        let snapped = (self.value.target() * n).round() / n;
        self.value.to(snapped, dur(SLIDER_SNAP, reduce), Curve::EaseOut);
        self.tip.to(0.0, SLIDER_TIP, Curve::Linear);
        if !self.hovered && !reduce {
            self.thumb.to(1.0, SLIDER_HOVER, Curve::EaseOut);
        }
    }
    /// Arrow key: one step, snapped, 120 ms ease-out.
    pub fn step(&mut self, by: i32, reduce: bool) {
        let n = self.steps as f32;
        let cur = (self.value.target() * n).round();
        let next = ((cur + by as f32) / n).clamp(0.0, 1.0);
        self.value.to(next, dur(SLIDER_SNAP, reduce), Curve::EaseOut);
    }
    pub fn value(&self) -> f32 {
        self.value.value()
    }
    /// Where the value is heading (the snapped step after a release).
    pub fn target(&self) -> f32 {
        self.value.target()
    }
    pub fn thumb_scale(&self) -> f32 {
        self.thumb.value()
    }
    pub fn tip_opacity(&self) -> f32 {
        self.tip.value()
    }
    pub fn active(&self) -> bool {
        self.value.active() || self.thumb.active() || self.tip.active()
    }
}

enum ButtonPhase {
    Idle,
    Pending { since: Instant, settle: Option<(bool, Instant)> },
    Success { since: Instant },
    Error { since: Instant, until: Instant, paused: Option<Instant> },
}

pub enum ButtonStage {
    Loading,
    Success,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ButtonPose {
    Idle,
    Pending { spinner: bool },
    Success { draw: f32 },
    Error { shake: f32 },
}

fn error_phase(at: Instant) -> ButtonPhase {
    ButtonPhase::Error { since: at, until: at + feedback::ERROR_HOLD, paused: None }
}

pub struct ButtonMotion {
    press: Tween,
    /// The spring back on release: from this press amount, starting then.
    back: Option<(Instant, f32)>,
    /// When the press sent its ring out ([`feedback::WAVE`]).
    wave: Option<Instant>,
    wave_pin: Option<f32>,
    phase: ButtonPhase,
}

impl Default for ButtonMotion {
    fn default() -> Self {
        Self::new()
    }
}

impl ButtonMotion {
    pub const PRESS_SCALE: f32 = 0.97;
    pub const PRESS_SCALE_ICON: f32 = 0.94;
    pub const PRESS_DROP: f32 = 1.0;
    pub const PRESS_DARKEN: f32 = 0.06;
    /// An icon button's press is a wash of its ink inside its own shape at M3's pressed state layer (.10), never a
    /// ring past its edge (on the sidebar button that read as "a big chalk wave").
    pub const PRESS_WASH: f32 = 0.10;
    /// The press's ring: it goes this far out from the edge, starts this wide and this opaque, and fades as it goes.
    pub const WAVE_SPREAD: f32 = 6.0;
    pub const WAVE_WIDTH: f32 = 2.0;
    pub const WAVE_ALPHA: f32 = 0.3;

    pub fn new() -> Self {
        Self { press: Tween::new(0.0), back: None, wave: None, wave_pin: None, phase: ButtonPhase::Idle }
    }
    /// Pointer down: in over the press tier, from wherever a bounce has it, and the ring goes out. Reduced motion
    /// lands the press at once (the render draws it as a tint only) and sends no ring.
    pub fn press(&mut self, reduce: bool) {
        let v = self.press_amount();
        self.back = None;
        if reduce {
            self.press.set(1.0);
        } else {
            self.press.set(v);
            self.press.to(1.0, ease::PRESS.dur, ease::PRESS.curve);
            self.wave = Some(now());
        }
    }
    /// Pointer up (inside or out): back to rest on [`spring::PRESS`], past it a little and settling. Reduced motion
    /// fades the tint out instead.
    pub fn release(&mut self, reduce: bool) {
        if reduce {
            self.press.to(0.0, fade(HOVER, true), Curve::EaseOut);
        } else {
            let v = self.press_amount();
            self.press.set(0.0);
            self.back = Some((now(), v));
        }
    }
    /// How far in the press is: 1 pressed, 0 at rest, below 0 while the release bounces past rest.
    pub fn press_amount(&self) -> f32 {
        match self.back {
            Some((at, v)) if !resting() => {
                let t = now().saturating_duration_since(at);
                if t >= spring::PRESS.settle {
                    0.0
                } else {
                    v * (1.0 - spring::PRESS.at(t.as_secs_f32()))
                }
            }
            _ => self.press.value(),
        }
    }
    /// Held down, or still on its way back to rest.
    pub fn pressed(&self) -> bool {
        self.press.target() > 0.0 || self.press_amount() != 0.0
    }
    pub fn set_press(&mut self, v: f32) {
        self.back = None;
        self.press.set(v.clamp(0.0, 1.0));
    }
    /// The press's ring while it runs: how far out it has gone (0 at the edge, 1 at its widest) and how much of it is
    /// left to see (1 to 0). `None` once it has run, and at rest.
    pub fn wave(&self) -> Option<(f32, f32)> {
        let p = match (self.wave_pin, self.wave) {
            (Some(p), _) => p,
            (None, Some(at)) if !resting() => now().saturating_duration_since(at).as_secs_f32() / feedback::WAVE.as_secs_f32(),
            _ => return None,
        };
        (p < 1.0).then(|| (Curve::Soft.apply(p), 1.0 - Curve::EaseOut.apply(p)))
    }
    /// Holds the ring `p` (0 to 1) of the way out, for a frozen pose (a scene shot draws at rest).
    pub fn pin_wave(&mut self, p: f32) {
        self.wave_pin = Some(p.clamp(0.0, 1.0));
    }
    pub fn begin(&mut self) -> bool {
        if !matches!(self.phase, ButtonPhase::Idle) {
            return false;
        }
        self.phase = ButtonPhase::Pending { since: now(), settle: None };
        true
    }
    pub fn resolve(&mut self, ok: bool, now: Instant) {
        if let ButtonPhase::Pending { since, settle: None } = self.phase {
            let due = since + feedback::SPINNER_DELAY;
            let at = if now >= due { now.max(due + feedback::SPINNER_MIN) } else { now };
            self.phase = ButtonPhase::Pending { since, settle: Some((ok, at)) };
        }
    }
    pub fn stage(&mut self, stage: ButtonStage, now: Instant) {
        self.phase = match stage {
            ButtonStage::Loading => ButtonPhase::Pending { since: now - feedback::SPINNER_DELAY - HOVER, settle: None },
            ButtonStage::Success => ButtonPhase::Success { since: now - feedback::SUCCESS_DRAW },
            ButtonStage::Error => error_phase(now),
        };
    }

    pub fn pose(&mut self, now: Instant, attentive: bool, reduce: bool) -> ButtonPose {
        match self.phase {
            ButtonPhase::Idle => ButtonPose::Idle,
            ButtonPhase::Pending { since, settle } => {
                if let Some((ok, at)) = settle {
                    if now >= at {
                        self.phase = if ok { ButtonPhase::Success { since: at } } else { error_phase(at) };
                        return self.pose(now, attentive, reduce);
                    }
                }
                ButtonPose::Pending { spinner: now.saturating_duration_since(since) >= feedback::SPINNER_DELAY }
            }
            ButtonPhase::Success { since } => {
                let elapsed = now.saturating_duration_since(since);
                if elapsed >= feedback::SUCCESS_HOLD {
                    self.phase = ButtonPhase::Idle;
                    return ButtonPose::Idle;
                }
                let draw = if reduce { 1.0 } else { (elapsed.as_secs_f32() / feedback::SUCCESS_DRAW.as_secs_f32()).min(1.0) };
                ButtonPose::Success { draw }
            }
            ButtonPhase::Error { since, until, paused } => {
                let elapsed = now.saturating_duration_since(since);
                if elapsed < feedback::ERROR_SHAKE {
                    let shake = if reduce { 0.0 } else { button_shake_x(elapsed.as_secs_f32() / feedback::ERROR_SHAKE.as_secs_f32()) };
                    return ButtonPose::Error { shake };
                }
                if attentive {
                    if paused.is_none() {
                        self.phase = ButtonPhase::Error { since, until, paused: Some(now) };
                    }
                    return ButtonPose::Error { shake: 0.0 };
                }
                if let Some(p) = paused {
                    self.phase = ButtonPhase::Error { since, until: until + now.saturating_duration_since(p) + feedback::ERROR_RESUME, paused: None };
                    return self.pose(now, attentive, reduce);
                }
                if now >= until {
                    self.phase = ButtonPhase::Idle;
                    ButtonPose::Idle
                } else {
                    ButtonPose::Error { shake: 0.0 }
                }
            }
        }
    }
    pub fn next_wake(&self, now: Instant) -> Option<Instant> {
        match self.phase {
            ButtonPhase::Idle => None,
            ButtonPhase::Pending { since, settle } => {
                let due = since + feedback::SPINNER_DELAY;
                let at = settle.map_or(now, |(_, at)| at);
                [due, at].into_iter().filter(|&t| now < t).min()
            }
            ButtonPhase::Success { since } => {
                let end = since + feedback::SUCCESS_HOLD;
                (now < end).then_some(end)
            }
            ButtonPhase::Error { since, until, paused } => {
                let shake_end = since + feedback::ERROR_SHAKE;
                if now < shake_end {
                    Some(shake_end)
                } else if paused.is_some() {
                    None
                } else {
                    (now < until).then_some(until)
                }
            }
        }
    }
    pub fn animating(&self, now: Instant) -> bool {
        self.press.active()
            || self.back.is_some_and(|(at, _)| !resting() && now.saturating_duration_since(at) < spring::PRESS.settle)
            || self.wave.is_some_and(|at| !resting() && now.saturating_duration_since(at) < feedback::WAVE)
            || match self.phase {
                ButtonPhase::Success { since } => now.saturating_duration_since(since) < feedback::SUCCESS_DRAW,
                ButtonPhase::Error { since, .. } => now.saturating_duration_since(since) < feedback::ERROR_SHAKE,
                _ => false,
            }
    }
}

/// HextaUI `button-shake` keyframes on [`Curve::Shake`].
pub fn button_shake_x(p: f32) -> f32 {
    const STOPS: [(f32, f32); 6] = [(0.0, 0.0), (0.2, -3.0), (0.4, 3.0), (0.6, -2.0), (0.8, 2.0), (1.0, 0.0)];
    let p = p.clamp(0.0, 1.0);
    let i = (0..5).find(|&i| p <= STOPS[i + 1].0).unwrap_or(4);
    let t = Curve::Shake.apply((p - STOPS[i].0) / (STOPS[i + 1].0 - STOPS[i].0));
    STOPS[i].1 + (STOPS[i + 1].1 - STOPS[i].1) * t
}

/// Shimmer band centre (0..1 across the text, starting off the left edge) at `t` since start.
pub fn shimmer_phase(t: Duration) -> f32 {
    let p = (t.as_secs_f32() / SHIMMER.as_secs_f32()).fract();
    -SHIMMER_BAND + p * (1.0 + 2.0 * SHIMMER_BAND)
}

/// Brightness weight (0..1) of a point at `x` (0..1 across the text) under a band at `phase`.
pub fn shimmer_weight(x: f32, phase: f32) -> f32 {
    let d = (x - phase).abs() / (SHIMMER_BAND / 2.0);
    if d >= 1.0 {
        0.0
    } else {
        0.5 + 0.5 * (std::f32::consts::PI * d).cos()
    }
}

/// The shimmer's band is at least this many letters wide. A band [`SHIMMER_BAND`] of the text is three letters on
/// "Working", so the light jumped from letter to letter; over twelve, a letter's brightness is within about a quarter
/// of its neighbour's.
pub const SHIMMER_LETTERS: f32 = 12.0;

/// The shimmer's brightness (0..1) on letter `i` of a text of `n` letters, `t` after its loop began: the band of
/// [`shimmer_weight`], [`SHIMMER_BAND`] of the text wide and never under [`SHIMMER_LETTERS`], sweeping from off the
/// text's left to off its right once every [`SHIMMER`].
pub fn shimmer_at(i: usize, n: usize, t: Duration) -> f32 {
    let n = n.max(1) as f32;
    let band = SHIMMER_BAND.max(SHIMMER_LETTERS / n);
    let p = (t.as_secs_f32() / SHIMMER.as_secs_f32()).fract();
    let phase = -band + p * (1.0 + 2.0 * band);
    let d = ((i as f32 + 0.5) / n - phase).abs() / (band / 2.0);
    if d >= 1.0 {
        0.0
    } else {
        0.5 + 0.5 * (std::f32::consts::PI * d).cos()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t0: Instant, ms: u64) {
        set_virtual_now(Some(t0 + Duration::from_millis(ms)));
    }

    #[test]
    fn skip_ahead_moves_the_real_clock_on_and_never_a_pinned_one() {
        let before = now();
        skip_ahead(Duration::from_secs(60));
        assert!(now() >= before + Duration::from_secs(60), "moved on without a sleep");
        assert_eq!(skipped(), Duration::from_secs(60));
        let t0 = Instant::now();
        set_virtual_now(Some(t0));
        assert_eq!(now(), t0, "a pinned clock reads as pinned");
        set_virtual_now(None);
        assert!(now() >= Instant::now() + Duration::from_secs(59), "skipped again once freed");
    }

    /// Every row of the easing table, read from this file's source so a row nobody listed is still checked.
    fn ease_rows() -> Vec<(String, u64)> {
        let src = include_str!("motion.rs");
        let start = src.find("pub mod ease {").expect("the ease table");
        let body = &src[start..start + src[start..].find("\n}\n").expect("its end")];
        body.lines()
            .filter_map(|l| {
                let l = l.trim();
                let name = l.strip_prefix("pub const ")?.split(':').next()?.to_string();
                let ms = l.split("Ease::ms(").nth(1)?.split(',').next()?.trim().parse().ok()?;
                Some((name, ms))
            })
            .collect()
    }

    /// The motion pass's four tiers: press, fast, base and slow. A row outside them is a fifth speed.
    #[test]
    fn every_easing_row_sits_in_one_of_four_tiers() {
        let rows = ease_rows();
        assert!(rows.len() >= 20, "the scan read the table ({} rows)", rows.len());
        assert!(rows.iter().any(|(n, ms)| n == "TAB" && *ms == 180), "the scan finds a planted row: {rows:?}");
        let tier = |ms: u64| match ms {
            80..=100 => Some("press"),
            120..=150 => Some("fast"),
            160..=200 => Some("base"),
            220..=260 => Some("slow"),
            _ => None,
        };
        let off: Vec<_> = rows.iter().filter(|(_, ms)| tier(*ms).is_none()).collect();
        assert!(off.is_empty(), "rows off the four tiers: {off:?}");
        assert_eq!(tier(110), None, "the gap between press and fast is not a tier");
        assert_eq!(tier(300), None, "nothing runs past slow");
    }

    #[test]
    fn the_loose_hover_constant_is_the_tables_hover_row() {
        assert_eq!(HOVER, ease::HOVER.dur);
    }

    #[test]
    fn curves_hit_their_ends_and_known_points() {
        for c in [Curve::Linear, Curve::EaseOut, Curve::Knob, Curve::InOut] {
            assert!(c.apply(0.0).abs() < 1e-4);
            assert!((c.apply(1.0) - 1.0).abs() < 1e-4);
        }
        // CSS ease-out at half time is 0.684 (cubic-bezier(0,0,.58,1)).
        assert!((Curve::EaseOut.apply(0.5) - 0.684).abs() < 0.005, "{}", Curve::EaseOut.apply(0.5));
        // The knob curve front-loads: cubic-bezier(.2,.8,.2,1) is at 0.767 a quarter of the way in.
        assert!((Curve::Knob.apply(0.25) - 0.767).abs() < 0.005, "{}", Curve::Knob.apply(0.25));
    }

    #[test]
    fn tween_runs_for_its_duration_and_retargets_without_jumping() {
        let t0 = Instant::now();
        at(t0, 0);
        let mut tw = Tween::new(0.0);
        // Timed from HOVER itself (120 ms since Nov 27 2026, 150 before), so the test follows the token.
        let ms = HOVER.as_millis() as u64;
        tw.to(1.0, HOVER, Curve::EaseOut);
        at(t0, ms / 2);
        let mid = tw.value();
        assert!(mid > 0.5 && mid < 0.95 && tw.active(), "{mid}");
        tw.to(0.0, HOVER, Curve::EaseOut);
        assert!((tw.value() - mid).abs() < 1e-6, "retarget jumped");
        at(t0, ms / 2 + ms - 1);
        assert!(tw.active());
        at(t0, ms / 2 + ms);
        assert_eq!(tw.value(), 0.0);
        assert!(!tw.active());
        set_virtual_now(None);
    }

    #[test]
    fn toggle_travels_in_120ms_and_crossfades_in_120ms() {
        let t0 = Instant::now();
        at(t0, 0);
        let mut m = ToggleMotion::new(false, ToggleGeometry::SCREEN);
        // Contract change ("toggles are big, make them fit"): the toggle is 36 x 20, so the 16
        // knob travels 16 and the press widens it to 19.5. It was 46 x 28 with a 22 knob travelling 18.
        assert_eq!((m.geo.track_w, m.geo.track_h), (36.0, 20.0), "the switch fits a 14 / 18 row");
        assert_eq!(m.geo.travel(), 16.0);
        m.press(false);
        at(t0, 90);
        assert!((m.knob().1 - 19.5).abs() < 1e-3, "press widens the knob in 90 ms");
        assert_eq!(m.knob().0, 0.0, "a pressed knob at the off end grows rightwards");
        m.release(false);
        assert!(m.on);
        at(t0, 90 + 60);
        let mid = m.knob().0;
        assert!(mid > 0.0 && mid < 16.0, "the knob is part way at 60 ms: {mid}");
        assert!(m.track_mix() > 0.45 && m.track_mix() < 0.55, "linear crossfade: {}", m.track_mix());
        at(t0, 90 + 120);
        assert_eq!(m.track_mix(), 1.0);
        assert!(!m.active(), "knob and track are done at 120 ms");
        assert_eq!(m.knob(), (16.0, 16.0));
        assert!(!m.active());
        set_virtual_now(None);
    }

    #[test]
    fn toggle_reduced_motion_changes_colour_only() {
        let t0 = Instant::now();
        at(t0, 0);
        let mut m = ToggleMotion::new(false, ToggleGeometry::DEMO);
        m.press(true);
        assert_eq!(m.knob().1, 18.0, "no widening");
        m.release(true);
        assert_eq!(m.knob().0, 16.0, "knob jumps, no translate");
        at(t0, 60);
        assert!(m.track_mix() > 0.0 && m.track_mix() < 1.0, "colour still crossfades");
        set_virtual_now(None);
    }

    #[test]
    fn slider_hover_drag_release_and_keys() {
        let t0 = Instant::now();
        at(t0, 0);
        let mut s = SliderMotion::new(0.3, 10);
        s.hover(true, false);
        at(t0, 100);
        assert!((s.thumb_scale() - 1.18).abs() < 1e-4);
        s.press(0.42, false);
        assert_eq!(s.value(), 0.3, "a click glides: nothing has moved at the instant of the press");
        at(t0, 140);
        assert!(s.tip_opacity() > 0.4 && s.tip_opacity() < 0.6, "tip fades in over 80 ms");
        assert!(s.value() > 0.3 && s.value() < 0.42, "thumb and fill are part way at 40 ms: {}", s.value());
        at(t0, 220);
        assert!((s.value() - 0.42).abs() < 1e-6, "thumb and fill arrive in 120 ms");
        s.drag(0.47);
        assert_eq!(s.value(), 0.47, "drag tracks the pointer with no easing");
        s.release(false);
        at(t0, 220 + 60);
        assert!(s.value() > 0.47 && s.value() < 0.5, "snapping eases towards 0.5");
        at(t0, 220 + 120);
        assert!((s.value() - 0.5).abs() < 1e-6, "snaps to the step in 120 ms");
        s.step(1, false);
        at(t0, 220 + 240);
        assert!((s.value() - 0.6).abs() < 1e-6);
        s.step(-10, true);
        assert_eq!(s.value(), 0.0, "reduced motion snaps at once and clamps");
        set_virtual_now(None);
    }

    #[test]
    fn the_easing_table_keeps_the_owner_timings() {
        // Route changes 120 to 180 ms, popovers in 120 and out 80, arrivals 150, all decelerating.
        assert!((120..=180).contains(&ease::PAGE.dur.as_millis()));
        assert_eq!((ease::POP_IN.dur.as_millis(), ease::POP_OUT.dur.as_millis(), ease::INSERT.dur.as_millis()), (120, 80, 150));
        assert_eq!(ease::TRAY.dur, TRAY, "the tray keeps the README's 200 ms");
        for e in [ease::PAGE, ease::POP_IN, ease::SHEET_IN, ease::TOAST, ease::INSERT, ease::GROW, ease::TRAY, ease::REVEAL, ease::STEP, ease::WHEEL, ease::DEEPER, ease::DRAWER] {
            assert!(e.curve.apply(0.5) > 0.5, "{e:?} decelerates: more than half way at half time");
            assert!((e.curve.apply(1.0) - 1.0).abs() < 1e-4);
        }
        // The selection glide travels between two positions on an in-out curve (slow at both ends), not a
        // decelerating one. Matched to Reason Machines' settings nav (lane M): 120 ms on
        // its `--ease-in-out` (.77, 0, .175, 1), a quick lift and a long settle. It was 180 ms on `InOut`.
        assert_eq!(ease::SELECT, Ease::ms(120, Curve::Quart));
        assert!((Curve::Quart.apply(0.5) - cubic_bezier(0.77, 0.0, 0.175, 1.0, 0.5)).abs() < 1e-6);
        assert!((Curve::Quart.apply(0.5) - 0.596).abs() < 0.005, "{}", Curve::Quart.apply(0.5));
        assert!(Curve::Quart.apply(0.25) < 0.1 && Curve::Quart.apply(0.75) > 0.9, "slow at both ends");
        assert!((Curve::InOut.apply(0.5) - 0.5).abs() < 1e-3, "{}", Curve::InOut.apply(0.5));
        assert!(Curve::InOut.apply(0.25) < 0.25 && Curve::InOut.apply(0.75) > 0.75, "slow at both ends");
        // Hover, matched to Reason's buttons and settings rows: 120 ms ease-out (was 150).
        assert_eq!(ease::HOVER, Ease::ms(120, Curve::EaseOut));
        assert!(Curve::Soft.apply(0.25) > Curve::EaseOut.apply(0.25), "the soft curve moves early and settles long");
    }

    #[test]
    fn popovers_enter_on_out_and_leave_on_in_and_deeper_nav_takes_the_step_tier() {
        // Spec 4.4: entrances run the `out` curve, exits `in` at 0.7x (the kept 80 of 120).
        assert_eq!((ease::POP_IN.curve, ease::POP_OUT.curve), (Curve::Soft, Curve::In));
        // Spec 4.7: deeper navigation takes the `step` tier's 260 ms on `out`.
        assert_eq!((ease::DEEPER.dur.as_millis(), ease::DEEPER.curve), (260, Curve::Soft));
    }

    #[test]
    fn a_transition_runs_once_and_scenes_draw_it_at_rest() {
        let t0 = Instant::now();
        at(t0, 0);
        let tr = Transition::start(ease::INSERT);
        assert_eq!(tr.progress(), 0.0);
        assert!(tr.active());
        at(t0, 75);
        let mid = tr.progress();
        assert!(mid > 0.5 && mid < 0.9, "{mid}");
        at(t0, 150);
        assert_eq!(tr.progress(), 1.0);
        assert!(!tr.active(), "it stops asking for frames at its end");
        at(t0, 0);
        assert!(!Transition::done(ease::PAGE).active());
        // Scene renders freeze the clock: a transition started in one is drawn where it ends, not where it starts.
        set_rest(true);
        assert_eq!(Transition::start(ease::PAGE).progress(), 1.0);
        set_rest(false);
        set_virtual_now(None);
    }

    #[test]
    fn a_wheel_notch_glides_and_the_next_one_carries_on() {
        let t0 = Instant::now();
        at(t0, 0);
        let mut g = Glide::default();
        g.push(60.0, false);
        assert_eq!(g.step(), (0.0, true), "nothing moves before the first frame");
        at(t0, 35);
        let (a, more) = g.step();
        assert!(a > 0.0 && a < 60.0 && more, "a frame moves part of the notch: {a}");
        at(t0, 70);
        g.push(60.0, false);
        let (b, _) = g.step();
        at(t0, 70 + 140);
        let (c, more) = g.step();
        assert!((a + b + c - 120.0).abs() < 1e-3, "two notches end exactly two notches down: {}", a + b + c);
        assert!(!more && !g.active(), "and then it rests");
        g.push(-60.0, true);
        assert_eq!(g.step(), (-60.0, false), "reduced motion scrolls the notch at once");
        set_virtual_now(None);
    }

    #[test]
    fn exits_accelerate_on_the_in_curve_and_press_is_100ms() {
        assert!((Curve::In.apply(0.0)).abs() < 1e-4);
        assert!((Curve::In.apply(1.0) - 1.0).abs() < 1e-4);
        // cubic-bezier(.55,0,1,.45): 0.135 at half time (slow start, fast end).
        assert!((Curve::In.apply(0.5) - 0.135).abs() < 0.01, "{}", Curve::In.apply(0.5));
        assert!(Curve::In.apply(0.5) < Curve::EaseOut.apply(0.5), "an exit accelerates, an entrance decelerates");
        // UI-RULES section 10: the press tier is retuned from 80 to 100 ms (HextaUI `active:duration-100`).
        assert_eq!(ease::PRESS.dur, Duration::from_millis(100));
        assert_eq!(ease::PRESS.curve, Curve::EaseOut);
    }

    /// UI-RULES section 7: panels and drawers slide on cubic-bezier(.32, .72, 0, 1) for at most 200 ms.
    #[test]
    fn panels_and_drawers_slide_on_the_drawer_curve_within_200ms() {
        assert!(Curve::Drawer.apply(0.0).abs() < 1e-4);
        assert!((Curve::Drawer.apply(1.0) - 1.0).abs() < 1e-4);
        // The bezier at x = .5, solved independently (bisection in f64): 0.9548.
        assert!((Curve::Drawer.apply(0.5) - 0.9548).abs() < 0.002, "{}", Curve::Drawer.apply(0.5));
        assert!((Curve::Drawer.apply(0.5) - cubic_bezier(0.32, 0.72, 0.0, 1.0, 0.5)).abs() < 1e-6);
        assert_eq!(ease::DRAWER, Ease::ms(200, Curve::Drawer));
        for panel in [ease::DRAWER, ease::TRAY] {
            assert!(panel.dur <= Duration::from_millis(200), "{panel:?} runs no longer than 200 ms");
        }
    }

    #[test]
    fn feedback_constants_match_the_spec_ladder() {
        assert_eq!(feedback::SPINNER_DELAY, Duration::from_millis(150));
        assert_eq!(feedback::SPINNER_MIN, Duration::from_millis(400));
        assert_eq!(feedback::SUCCESS_HOLD, Duration::from_millis(600));
        assert_eq!(feedback::ERROR_HOLD, Duration::from_millis(4000));
    }

    #[test]
    fn springs_hit_their_spec_values() {
        assert_eq!((spring::SNAP.omega, spring::SNAP.zeta), (14.0, 1.0));
        assert_eq!((spring::ARRIVE.omega, spring::ARRIVE.zeta), (10.0, 0.85));
        assert_eq!(spring::SNAP.settle, Duration::from_millis(300));
        assert_eq!(spring::ARRIVE.settle, Duration::from_millis(420));
        assert_eq!((spring::SWIPE.omega, spring::SWIPE.zeta, spring::SWIPE.settle), (17.0, 1.0, Duration::from_millis(280)));

        for s in [spring::SNAP, spring::ARRIVE, spring::SWIPE] {
            assert_eq!(s.at(0.0), 0.0, "a spring starts at its rest pose");
            assert!((s.at(10.0) - 1.0).abs() < 1e-3, "and ends on it");
            assert!(s.at(0.05) > 0.0 && s.at(0.05) < 1.0, "and moves between: {}", s.at(0.05));
        }
        // snap and swipe are critically damped: they never overshoot.
        for s in [spring::SNAP, spring::SWIPE] {
            for i in 0..=60 {
                let v = s.at(i as f32 * 0.01);
                assert!(v <= 1.0 + 1e-4, "{s:?} overshot at {} ms: {v}", i * 10);
            }
        }
        // arrive keeps one overshoot at or under 4%.
        let peak = (0..=120).map(|i| spring::ARRIVE.at(i as f32 * 0.01)).fold(0.0f32, f32::max);
        assert!(peak > 1.001 && peak <= 1.04, "arrive overshoots once, <=4%: {peak}");
        for s in [spring::SNAP, spring::ARRIVE, spring::SWIPE] {
            let at_settle = s.at(s.settle.as_secs_f32());
            assert!(at_settle > 0.9 && at_settle < 1.1, "settled by its spec time: {at_settle}");
        }
    }

    /// The largest step between neighbouring samples of `f` over `ms` (every millisecond), and the largest change of
    /// slope: a jump shows in the first, a velocity that resets in the second.
    fn steps(t0: Instant, ms: std::ops::Range<u64>, mut f: impl FnMut() -> f32) -> (f32, f32) {
        let xs: Vec<f32> = ms.map(|m| {
            at(t0, m);
            f()
        }).collect();
        let d: Vec<f32> = xs.windows(2).map(|w| w[1] - w[0]).collect();
        (d.iter().fold(0.0f32, |a, x| a.max(x.abs())), d.windows(2).fold(0.0f32, |a, w| a.max((w[1] - w[0]).abs())))
    }

    /// People open things several times in a row, or close and open them at once: a spring reversed mid-flight turns
    /// back from where it is. Its value never jumps, and 16 ms on (the next frame) it has already gone back rather than
    /// coasting on toward what it left. The control: the same spring retargeted the same way keeps its speed and has
    /// gone on by then, and the same reading sees it.
    #[test]
    fn a_sprung_value_reversed_mid_flight_turns_back_at_once_from_its_place() {
        let t0 = Instant::now();
        at(t0, 0);
        let (mut s, mut same) = (Sprung::new(0.0), Sprung::new(0.0));
        s.to(1.0, spring::POP_IN);
        same.to(1.0, spring::POP_IN);
        at(t0, 40);
        let (x, v) = (s.value(), s.velocity());
        assert!(x > 0.2 && x < 0.6 && v > 1.0, "mid-flight on the way in: {x} at {v}/s");
        s.to(0.0, spring::POP_OUT);
        same.to(1.0, spring::POP_OUT);
        assert!((s.value() - x).abs() < 1e-6, "it turns from {x}, not from its origin");
        at(t0, 56);
        assert!(s.value() < x, "16 ms on it has gone back: {} vs {x}", s.value());
        assert!(same.value() > x, "the control: a retarget the same way keeps its speed and has gone on: {}", same.value());
        at(t0, 0);
        let mut c = Sprung::new(0.0);
        c.to(1.0, spring::POP_IN);
        let (jump, _) = steps(t0, 0..200, || {
            if motion_ms(t0) == 40 && c.target() == 1.0 {
                c.to(0.0, spring::POP_OUT);
            }
            c.value()
        });
        assert!(jump < 0.03, "no jump across the reversal: step {jump}");
        set_virtual_now(None);
    }

    fn motion_ms(t0: Instant) -> u64 {
        now().saturating_duration_since(t0).as_millis() as u64
    }

    /// A spring at rest asks for nothing: it lands exactly on its target with no velocity once it is within its rest
    /// band, a scene drawn at rest reads the target, and `set` (reduced motion) lands at once.
    #[test]
    fn a_sprung_value_rests_on_its_target_and_lands_at_once_when_set() {
        let t0 = Instant::now();
        at(t0, 0);
        let mut s = Sprung::new(0.0);
        assert!(!s.active(), "still at rest where it starts");
        s.to(1.0, spring::POP_IN);
        assert!(s.active(), "the control: moving, it is active");
        at(t0, spring::POP_IN.settle.as_millis() as u64);
        assert!(!s.active() && s.value() == 1.0 && s.velocity() == 0.0, "rests on the target by its settle time: {}", s.value());
        s.to(0.0, spring::POP_OUT);
        at(t0, spring::POP_IN.settle.as_millis() as u64 + 10);
        assert!(s.active());
        set_rest(true);
        assert!(!s.active() && s.value() == 0.0, "a scene at rest draws the target");
        set_rest(false);
        s.set(1.0);
        assert!(!s.active() && s.value() == 1.0, "set lands at once");
        let mut px = Sprung::new(0.0).resting_within(0.25);
        px.to(300.0, spring::SIZE);
        at(t0, 2000);
        assert!(!px.active() && px.value() == 300.0, "a length rests within its quarter pixel");
        set_virtual_now(None);
    }

    /// The overlay and size springs are critically damped (nothing grows past its place) and rest by their settle time.
    #[test]
    fn the_presentation_springs_never_overshoot_and_rest_on_time() {
        let t0 = Instant::now();
        for sp in [spring::POP_IN, spring::POP_OUT, spring::SHEET_IN, spring::SHEET_OUT, spring::SIZE] {
            assert_eq!(sp.zeta, 1.0, "{sp:?} is critically damped");
            at(t0, 0);
            let mut s = Sprung::new(0.0);
            s.to(1.0, sp);
            for ms in 0..sp.settle.as_millis() as u64 {
                at(t0, ms);
                assert!(s.value() <= 1.0 + 1e-5, "{sp:?} overshot at {ms} ms: {}", s.value());
            }
            at(t0, sp.settle.as_millis() as u64);
            assert!(!s.active(), "{sp:?} rests by its settle time");
        }
        // What shows of a popover's spring runs like the menus' 160 ms ease-out it replaces: most of the way by then.
        at(t0, 0);
        let mut s = Sprung::new(0.0);
        s.to(1.0, spring::POP_IN);
        at(t0, ease::MENU_IN.dur.as_millis() as u64);
        assert!(s.value() > 0.9, "{}", s.value());
        set_virtual_now(None);
    }

    /// A part that moves on its own builds its loops in place, so they take its offset and opacity; the stage is back
    /// for what is built after it.
    #[test]
    fn in_place_builds_off_the_stage_and_hands_it_back() {
        let stage = super::Stage::default().live();
        stage.scope("part", || {
            assert!(super::staging(), "control: inside a live stage's scope a loop is staged");
            assert!(!super::in_place(super::staging), "in place, none is");
            assert!(super::staging(), "and the stage is back after it");
        });
        assert!(!super::staging(), "outside any scope nothing is staged");
    }

    #[test]
    fn a_spring_transition_ends_on_time_and_rests_under_set_rest() {
        let t0 = Instant::now();
        at(t0, 0);
        let tr = Transition::spring(spring::ARRIVE);
        assert_eq!(tr.progress(), 0.0);
        assert!(tr.active());
        at(t0, 210);
        let mid = tr.progress();
        assert!(mid > 0.4 && mid < 1.1, "mid-flight (overshoot allowed): {mid}");
        at(t0, 420);
        assert_eq!(tr.progress(), 1.0);
        assert!(!tr.active(), "the spring rests at its settle time");
        // Scene renders freeze the clock: a spring started in one draws its settled pose.
        set_rest(true);
        assert_eq!(Transition::spring(spring::ARRIVE).progress(), 1.0);
        set_rest(false);
        set_virtual_now(None);
    }

    #[test]
    fn a_stagger_delays_each_row_by_one_easing_step() {
        assert_eq!(stagger(ease::PRESS, 0), Duration::ZERO);
        // PRESS is 100 ms (UI-RULES section 10), so three steps are 300 and two are 200.
        assert_eq!(stagger(ease::PRESS, 3), Duration::from_millis(300));
        let t0 = Instant::now();
        at(t0, 0);
        let tr = Transition::start_delayed(ease::INSERT, stagger(ease::PRESS, 2));
        assert_eq!(tr.progress(), 0.0);
        at(t0, 100);
        assert_eq!(tr.progress(), 0.0, "still waiting out its delay");
        at(t0, 200 + 150);
        assert_eq!(tr.progress(), 1.0, "its own row ran after the delay");
        assert!(!tr.active());
        set_virtual_now(None);
    }

    #[test]
    fn a_colour_fade_keeps_120ms_under_reduced_motion() {
        assert_eq!(fade(HOVER, false), HOVER);
        assert_eq!(fade(HOVER, true), REDUCED_FADE, "the hover fade is capped");
        assert_eq!(fade(TOGGLE_TRACK, true), TOGGLE_TRACK, "a fade already under the cap is kept");
        assert_eq!(dur(HOVER, true), Duration::ZERO, "movement still zeroes");
    }

    #[test]
    fn a_tween_rests_at_its_target_when_scenes_draw_at_rest() {
        let t0 = Instant::now();
        at(t0, 0);
        let mut tw = Tween::new(0.0);
        tw.to(1.0, HOVER, Curve::EaseOut);
        at(t0, 10);
        assert!(tw.active());
        set_rest(true);
        assert_eq!(tw.value(), 1.0, "the frozen pose is the tween's target");
        assert!(!tw.active(), "and it asks for no frames");
        set_rest(false);
        set_virtual_now(None);
    }

    #[test]
    fn shimmer_sweeps_left_to_right_and_loops() {
        let a = shimmer_phase(Duration::from_millis(0));
        let b = shimmer_phase(Duration::from_millis(1200));
        let c = shimmer_phase(Duration::from_millis(2400));
        assert!(a < 0.0 && b > 0.4 && b < 0.6);
        assert!((a - c).abs() < 1e-5, "loops every 2400 ms (Good Company: 2.4 s, linear)");
        assert_eq!(shimmer_weight(0.5, 0.5), 1.0);
        assert_eq!(shimmer_weight(0.9, 0.5), 0.0);
    }
}

#[cfg(test)]
mod blur_tests {
    use super::blur::{layers, moments, sweep, SAMPLES, SHUTTER};
    use std::time::Instant;

    /// The box filter of a moving solid span keeps its area: what the sweep spreads out it takes from the plateau.
    #[test]
    fn a_sweep_keeps_the_span_s_area_and_lands_on_the_span_at_rest() {
        for (from, to, len) in [(0.0, 10.0, 32.0), (100.0, 20.0, 32.0), (0.0, 60.0, 32.0), (0.0, 32.0, 32.0)] {
            let area: f32 = sweep(from, to, len).iter().map(|(a, b, p, q)| (b - a) * (p + q) / 2.0).sum();
            assert!((area - len).abs() < 1e-3, "{from} to {to}: area {area} for a span of {len}");
            let bands = sweep(from, to, len);
            assert_eq!(bands.first().unwrap().0, f32::min(from, to), "starts where the span started");
            assert!((bands.last().unwrap().1 - (f32::max(from, to) + len)).abs() < 1e-3, "ends past where it ended");
            assert!(bands.iter().all(|b| (0.0..=1.0).contains(&b.2) && (0.0..=1.0).contains(&b.3)));
        }
        assert_eq!(sweep(5.0, 5.2, 32.0), vec![(5.2, 37.2, 1.0, 1.0)], "a move too slow to see draws plain");
    }

    /// Painting the samples in order at their alphas leaves each pixel the average of the samples that cover it.
    #[test]
    fn layers_paint_the_running_average_of_the_samples() {
        let cover = [30.0, 10.0, 20.0];
        let ls = layers(cover);
        assert_eq!(ls.map(|l| l.0), [10.0, 20.0, 30.0], "least covering first");
        // A pixel at x is covered by every sample whose cover exceeds x; ink 1 over ground 0.
        for x in [5.0, 15.0, 25.0, 35.0] {
            let mut px = 0.0f32;
            for (c, a) in ls {
                if x < c {
                    px = px * (1.0 - a) + a;
                }
            }
            let want = cover.iter().filter(|c| x < **c).count() as f32 / SAMPLES as f32;
            assert!((px - want).abs() < 1e-5, "at {x}: {px} against the average {want}");
        }
    }

    #[test]
    fn the_samples_span_one_shutter_and_end_now() {
        let now = Instant::now();
        let m = moments(now);
        assert_eq!(m[SAMPLES - 1], now);
        assert_eq!(now - m[0], SHUTTER);
        assert!(m.windows(2).all(|w| w[0] < w[1]));
    }

    /// On unless switched off with `SEQUENCE_MOTION_BLUR=0`; when on, never at rest (scene renders): the clock-free half
    /// of `on`. Contract change: blur is on by default; it was off unless switched on.
    #[test]
    fn the_switch_is_on_by_default_and_never_draws_at_rest() {
        assert!(super::blur::switch_from(None), "on when the variable is not set");
        assert!(super::blur::switch_from(Some("1")) && super::blur::switch_from(Some("")));
        assert!(!super::blur::switch_from(Some("0")) && !super::blur::switch_from(Some(" 0")), "0 turns it off");
        super::blur::set_enabled(false);
        assert!(!super::blur::enabled());
        super::blur::set_enabled(true);
        assert!(super::blur::enabled());
        super::set_rest(true);
        assert!(super::resting(), "a scene at rest draws no blur (on() checks resting)");
        super::set_rest(false);
        super::blur::set_enabled(false);
    }
}

#[cfg(test)]
mod morph_tests {
    use super::morph::{at, size_k, Shape, HOLD};

    #[test]
    fn the_highlight_holds_its_shape_then_resolves_as_it_lands() {
        assert_eq!(size_k(0.0), 0.0);
        assert_eq!(size_k(HOLD), 0.0, "held for the first part of the move");
        assert_eq!(size_k(1.0), 1.0);
        let (a, b) = (Shape::new(0., 0., 60., 28., 14.), Shape::new(200., 0., 100., 28., 6.));
        assert_eq!(at(a, b, 0.0), a);
        assert_eq!(at(a, b, 1.0), b);
        let mid = at(a, b, 0.2);
        assert_eq!((mid.w, mid.r), (60., 14.), "early, the old size and radius: {mid:?}");
        assert!((mid.x + mid.w / 2. - (30. + 0.2 * 220.)).abs() < 1e-3, "the centre travels on the move: {mid:?}");
    }

    /// The slide curve starts slower (ease-in-out instead of front-loaded) so no 1/8 step moves more than 60 px: the
    /// sidebar's slide starts slow and moves no eighth of its time more than a fifth of the way.
    #[test]
    fn the_sidebars_slide_starts_slow_and_never_jumps() {
        let c = crate::motion::ease::SIDEBAR.curve;
        assert!(c.apply(0.125) < 0.05, "a slow start: {}", c.apply(0.125));
        for i in 0..8 {
            let step = c.apply((i + 1) as f32 / 8.) - c.apply(i as f32 / 8.);
            assert!(step <= 0.21, "eighth {i} moves {step} of the way");
        }
        assert!((c.apply(1.0) - 1.0).abs() < 1e-4 && c.apply(0.0).abs() < 1e-4);
    }
}
