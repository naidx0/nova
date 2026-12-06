//! Colour tokens, light and dark, from the Good Company brand book
//! (`docs/brand/concepts/good-company/tokens.json`, adopted as the UI source of truth Nov 19 2026).
//! Alpha borders and a few unlisted fills keep the steps the kit's contrast-floor tests measure.

use gpui::{hsla, rgb, App, BoxShadow, Global, Hsla, Window};

use crate::units::u;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Mode {
    #[default]
    Light,
    Dark,
}

fn hex(v: u32) -> Hsla {
    rgb(v).into()
}

#[derive(Clone, Debug)]
pub struct Theme {
    pub mode: Mode,
    // Surfaces (1.1)
    pub bg: Hsla,
    pub sidebar: Hsla,
    pub card: Hsla,
    pub raised: Hsla,
    /// The person's own bubble in a direct thread: the raised grey (council 105w, Nov 6 2026: #E4E4E9 light).
    pub bubble: Hsla,
    pub composer: Hsla,
    /// The chat box's own fill (and the Ask tray's on it); the pills and shelf buttons that borrow `composer` keep its grey.
    pub composer_box: Hsla,
    pub fill: Hsla,
    /// A shelf on the chat box (a notice, the goal and queue tray): light's grey; dark's the box's own fill.
    pub fill_tray: Hsla,
    pub selected: Hsla,
    pub selected_dm: Hsla,
    pub hover: Hsla,
    /// Row hover on a raised surface (menus, popovers): the dark rows measure #2c2c2e (overlays lane).
    pub hover_raised: Hsla,
    /// Row hover on the sidebar's grey: the plain hover (#f5f5f5) on the light
    /// sidebar (#fafafa) measured 1.045:1 and did not read; this one sits between the sidebar and its selected grey.
    pub sidebar_hover: Hsla,
    pub input_bg: Hsla,
    pub secondary_bg: Hsla,
    pub segmented_track: Hsla,
    pub segmented_track_card: Hsla,
    pub segment_selected: Hsla,
    pub segment_border: Hsla,
    pub pill: Hsla,
    pub logo_tile: Hsla,
    // Lines (1.2)
    pub hairline: Hsla,
    pub border_card: Hsla,
    pub border_control: Hsla,
    pub border_popover: Hsla,
    pub border_input: Hsla,
    pub border_secondary: Hsla,
    pub border_composer: Hsla,
    /// A shelf's edge: none in light, where its grey stands off the white page; in dark, where the shelf is the box's
    /// ground fill, the box's own hairline.
    pub border_shelf: Hsla,
    pub border_tooltip: Hsla,
    pub border_strong: Hsla,
    // Text (1.3)
    pub text1: Hsla,
    pub text2: Hsla,
    pub text3: Hsla,
    pub on_primary: Hsla,
    pub send: Hsla,
    pub send_glyph: Hsla,
    // Accent and status (1.4)
    pub primary: Hsla,
    /// "It needs you" (Good Company BRAND 2): a dot or a count in the sidebar and the digest, nowhere else. Sky by
    /// default; every component reads it from here, never a hardcoded sky.
    pub signal: Hsla,
    pub ok: Hsla,
    pub ok_dot: Hsla,
    pub warn: Hsla,
    pub bad: Hsla,
    pub bad_text: Hsla,
    /// A merged pull request (Reason's purple "Merged" chip).
    pub merged: Hsla,
    pub record: Hsla,
    pub scrim: Hsla,
    /// The backdrop behind a window-sized card (Settings): what it covers recedes, so no text cut at the card's edge
    /// reads. In light a pale wash (a black dim leaves black text as sharp as before); in dark a dim.
    pub scrim_deep: Hsla,
    // Controls (7)
    pub toggle_on: Hsla,
    pub toggle_on_knob: Hsla,
    pub toggle_off: Hsla,
    pub toggle_off_knob: Hsla,
    /// A hairline ring around a near-black avatar or swatch, so it does not sink into the dark ground (UI pass
    /// decisions 2026-11-13, batch 1). Clear in light, where the ground already separates it.
    pub avatar_ring: Hsla,
    pub slider_rest: Hsla,
    pub slider_thumb: Hsla,
    pub slider_thumb_border: Hsla,
    // Pilot marks (1.5)
    pub researcher: Hsla,
    pub scout: Hsla,
    pub atlas: Hsla,
    pub iris: Hsla,
    // Composer chip inks (T13): a skill, a command and a slash entry each carry one; the chip's tint is the ink at low alpha.
    pub tag_skill: Hsla,
    pub tag_command: Hsla,
    pub tag_slash: Hsla,
    // Windows caption close hover (platform standard, not in the PNGs)
    pub caption_hover: Hsla,
}

impl Theme {
    pub fn light() -> Self {
        // Good Company (docs/brand/concepts/good-company/tokens.json colour.roles.light): white, one grey, ink.
        let ink = |a: f32| Hsla { a, ..hex(0x141414) };
        Self {
            mode: Mode::Light,
            bg: hex(0xffffff),
            sidebar: hex(0xfafafa),
            card: hex(0xffffff),
            raised: hex(0xffffff),
            // Both bubbles are the one grey (BRAND 16: your message and a Pilot's answer).
            bubble: hex(0xf5f5f5),
            // The pills and shelf buttons that borrow the box's old grey keep it.
            composer: hex(0xf5f5f5),
            // Reason's white box on its #ebebeb edge: ours matches Reason's.
            composer_box: hex(0xffffff),
            fill: hex(0xf5f5f5),
            fill_tray: hex(0xf5f5f5),
            selected: hex(0xececec),
            selected_dm: hex(0xececec),
            hover: hex(0xf5f5f5),
            hover_raised: hex(0xf5f5f5),
            sidebar_hover: hex(0xf0f0f0),
            input_bg: hex(0xffffff),
            secondary_bg: hex(0xffffff),
            segmented_track: hex(0xf5f5f5),
            segmented_track_card: hex(0xf5f5f5),
            segment_selected: hex(0xffffff),
            segment_border: ink(0.14),
            pill: hex(0xececec),
            logo_tile: hex(0x141414),
            hairline: ink(0.06),
            // Ink at 14% flattened over white, nudged a step so the card keeps its 1.35:1 floor.
            border_card: hex(0xdcdcdc),
            border_control: hex(0xdcdcdc),
            border_popover: ink(0.16),
            border_input: ink(0.18),
            border_secondary: ink(0.15),
            // Reason's #ebebeb edge on the white box.
            border_composer: ink(0.08),
            border_shelf: ink(0.0),
            border_tooltip: ink(0.09),
            border_strong: hex(0x141414),
            text1: hex(0x141414),
            text2: hex(0x525252),
            text3: hex(0x6b6b6b),
            on_primary: hex(0xffffff),
            send: hex(0x141414),
            send_glyph: hex(0xffffff),
            // Deep sky: links, mentions and focus on light (BRAND 2).
            primary: hex(0x0b63bd),
            signal: hex(0x7cc4ff),
            ok: hex(0x14753f),
            ok_dot: hex(0x14753f),
            warn: hex(0xa8560c),
            bad: hex(0xc62d24),
            bad_text: hex(0xc62d24),
            merged: hex(0x0b63bd),
            record: hex(0xc62d24),
            scrim: hsla(0., 0., 0., 0.4),
            scrim_deep: hsla(0., 0., 0.92, 0.82),
            // Ink when on, grey when off (BRAND 16).
            toggle_on: hex(0x141414),
            toggle_on_knob: hex(0xffffff),
            toggle_off: ink(0.19),
            toggle_off_knob: hex(0xffffff),
            avatar_ring: hsla(0., 0., 0., 0.),
            slider_rest: hex(0xececec),
            slider_thumb: hex(0xffffff),
            slider_thumb_border: hex(0x8a8a8a),
            // Pilot defaults (tokens.json colour.pilotDefaults).
            researcher: hex(0x6e6e6e),
            scout: hex(0x12a594),
            atlas: hex(0x27408f),
            iris: hex(0xa8693f),
            tag_skill: hex(0x0b63bd),
            tag_command: hex(0x8a4f26),
            tag_slash: hex(0x0f6b5f),
            caption_hover: ink(0.06),
        }
    }

    pub fn dark() -> Self {
        // Good Company (tokens.json colour.roles.dark): black, one grey that lifts above the ground, paper text.
        let paper = |a: f32| Hsla { a, ..hex(0xffffff) };
        // The ground, and the hairline the chat box and its shelves read by on it.
        let (ground, edge) = (hex(0x121212), hex(0x252525));
        Self {
            mode: Mode::Dark,
            bg: ground,
            // Grok's layers: the sidebar is the darkest layer, a step under the page.
            sidebar: hex(0x0e0e0e),
            card: hex(0x121212),
            raised: hex(0x1f1f1f),
            bubble: hex(0x1f1f1f),
            // The pills and shelf buttons that borrow the composer's grey keep it.
            composer: hex(0x242424),
            // The grey chat box goes a couple of shades darker. The box was #242424, reading #1f1f1f at its 0.74 fill
            // over the ground (Grok's box, 07); it is two steps under the composer's grey on the dark ramp, the
            // ground's own, and stands off the page by its hairline as light's white box does. A shelf on it the same.
            composer_box: ground,
            fill: hex(0x1f1f1f),
            fill_tray: ground,
            selected: hex(0x262626),
            selected_dm: hex(0x262626),
            hover: hex(0x1f1f1f),
            hover_raised: hex(0x292929),
            sidebar_hover: hex(0x1f1f1f),
            input_bg: hex(0x121212),
            secondary_bg: hex(0x121212),
            segmented_track: hex(0x1f1f1f),
            segmented_track_card: hex(0x1f1f1f),
            // The chosen segment is the ground colour (BRAND 16).
            segment_selected: hex(0x121212),
            segment_border: paper(0.12),
            pill: hex(0x292929),
            logo_tile: hex(0x292929),
            hairline: paper(0.07),
            // White at 14% flattened over night.
            // One step up from #2e so the card hairline keeps its 1.4:1 on the lifted #121212 ground.
            border_card: hex(0x303030),
            border_control: hex(0x303030),
            border_popover: hex(0x333333),
            border_input: hex(0x3a3a3a),
            border_secondary: hex(0x333333),
            border_composer: edge,
            border_shelf: edge,
            border_tooltip: hex(0x262626),
            border_strong: hex(0xf5f5f5),
            text1: hex(0xf5f5f5),
            text2: hex(0xb0b0b0),
            text3: hex(0x8a8a8a),
            on_primary: hex(0x121212),
            send: hex(0xf5f5f5),
            send_glyph: hex(0x121212),
            primary: hex(0x7cc4ff),
            signal: hex(0x7cc4ff),
            ok: hex(0x3fc27a),
            ok_dot: hex(0x3fc27a),
            warn: hex(0xf0a65a),
            bad: hex(0xff6b5e),
            bad_text: hex(0xff6b5e),
            merged: hex(0x7cc4ff),
            record: hex(0xff6b5e),
            scrim: hsla(0., 0., 0., 0.5),
            scrim_deep: hsla(0., 0., 0., 0.72),
            // Paper when on (the filled colour on dark), grey when off.
            toggle_on: hex(0xf5f5f5),
            toggle_on_knob: hex(0x121212),
            // The lowest alpha of the ink that keeps the off track at 1.5:1 on the ground (ui_pass_atoms).
            toggle_off: Hsla { a: 0.15, ..hex(0xf5f5f5) },
            toggle_off_knob: hex(0xf5f5f5),
            avatar_ring: hsla(0., 0., 1., 0.16),
            slider_rest: hex(0x363636),
            slider_thumb: hex(0x2e2e2e),
            slider_thumb_border: hex(0x6b6b6b),
            researcher: hex(0x8a8a8a),
            scout: hex(0x12a594),
            atlas: hex(0x5b7bd6),
            iris: hex(0xc08a5f),
            tag_skill: hex(0x7cc4ff),
            tag_command: hex(0xe0a77c),
            tag_slash: hex(0x3fc27a),
            caption_hover: paper(0.08),
        }
    }

    pub fn for_mode(mode: Mode) -> Self {
        match mode {
            Mode::Light => Self::light(),
            Mode::Dark => Self::dark(),
        }
    }

    /// The one shadow (Good Company BRAND 6): only what floats over the page. The old one cast too much
    /// shadow: `0 6px 18px` ink at 8%, down from `0 10px 26px` at 16%; the hairline carries the edge.
    pub fn shadow_popover(&self) -> Vec<BoxShadow> {
        vec![shadow(6.0, 18.0, 0.08)]
    }
    /// A toast floats too, so it takes the same one shadow.
    pub fn shadow_toast(&self) -> Vec<BoxShadow> {
        self.shadow_popover()
    }
    /// A slider's thumb: a 1 px soft drop under the knob, so it reads as the part you hold.
    pub fn shadow_thumb(&self) -> Vec<BoxShadow> {
        vec![shadow(1.0, 2.0, 0.10)]
    }
    /// An approval card's fill: ink at 3.5% on light, white at 5.5% on dark (the light grey reads
    /// better, with a hint of the signal; it was once washed in the signal). The hint of
    /// the signal stays in its hairline ([`Theme::approval_line`]).
    pub fn approval_fill(&self) -> Hsla {
        match self.mode {
            Mode::Light => Hsla { a: APPROVAL_FILL_LIGHT, ..self.text1 },
            Mode::Dark => hsla(0., 0., 1., APPROVAL_FILL_DARK),
        }
    }
    /// The approval card's hairline: the signal at 35%, the hint that it is the one card waiting for you; a person's
    /// chosen signal follows.
    pub fn approval_line(&self) -> Hsla {
        Hsla { a: APPROVAL_LINE, ..self.signal }
    }
    /// The composer is one hairline with no shadow (BRAND 16).
    pub fn shadow_composer(&self) -> Vec<BoxShadow> {
        Vec::new()
    }
}

/// The approval card's grey (see [`Theme::approval_fill`]) and its signal hairline (see [`Theme::approval_line`]).
pub const APPROVAL_FILL_LIGHT: f32 = 0.035;
pub const APPROVAL_FILL_DARK: f32 = 0.055;
pub const APPROVAL_LINE: f32 = 0.35;

fn shadow(y: f32, blur: f32, alpha: f32) -> BoxShadow {
    BoxShadow {
        color: hsla(0., 0., 0., alpha),
        offset: gpui::point(gpui::px(0.), u(y)),
        blur_radius: u(blur),
        spread_radius: gpui::px(0.),
        inset: false,
    }
}

impl Global for Theme {}

pub trait ActiveTheme {
    fn theme(&self) -> &Theme;
}

impl ActiveTheme for App {
    fn theme(&self) -> &Theme {
        self.global::<Theme>()
    }
}

pub fn init(cx: &mut App) {
    cx.set_global(Theme::light());
}

/// A theme switch in flight (the light, dark and system switch was choppy, not smooth as Apple's): every colour
/// glides from the old theme to the new one over [`crate::motion::ease::THEME`].
struct Crossfade {
    from: Theme,
    to: Theme,
    t: crate::motion::Transition,
}

impl Global for Crossfade {}

/// Which loop steps the fade: a landed fade moves it on, so a frame asked for before it ends that loop and a new switch
/// never runs a second one beside it.
#[derive(Default)]
struct FadeLoop {
    run: u64,
    /// Frames the fade has stepped on, so a watch can tell one that gets none.
    frames: u64,
}

impl Global for FadeLoop {}

impl Theme {
    /// The theme `k` of the way from `a` to `b` (0 is `a`, 1 is `b`), each colour mixed in RGB; the mode is `b`'s.
    pub fn mix(a: &Theme, b: &Theme, k: f32) -> Theme {
        let k = k.clamp(0.0, 1.0);
        let m = |x: Hsla, y: Hsla| -> Hsla {
            if k <= 0.0 {
                return x;
            }
            if k >= 1.0 {
                return y;
            }
            let (p, q) = (x.to_rgb(), y.to_rgb());
            let l = |u: f32, v: f32| u + (v - u) * k;
            gpui::Rgba {
                r: l(p.r, q.r),
                g: l(p.g, q.g),
                b: l(p.b, q.b),
                a: l(p.a, q.a),
            }
            .into()
        };
        Theme {
            mode: b.mode,
            bg: m(a.bg, b.bg),
            sidebar: m(a.sidebar, b.sidebar),
            card: m(a.card, b.card),
            raised: m(a.raised, b.raised),
            bubble: m(a.bubble, b.bubble),
            composer: m(a.composer, b.composer),
            composer_box: m(a.composer_box, b.composer_box),
            fill: m(a.fill, b.fill),
            fill_tray: m(a.fill_tray, b.fill_tray),
            selected: m(a.selected, b.selected),
            selected_dm: m(a.selected_dm, b.selected_dm),
            hover: m(a.hover, b.hover),
            hover_raised: m(a.hover_raised, b.hover_raised),
            sidebar_hover: m(a.sidebar_hover, b.sidebar_hover),
            input_bg: m(a.input_bg, b.input_bg),
            secondary_bg: m(a.secondary_bg, b.secondary_bg),
            segmented_track: m(a.segmented_track, b.segmented_track),
            segmented_track_card: m(a.segmented_track_card, b.segmented_track_card),
            segment_selected: m(a.segment_selected, b.segment_selected),
            segment_border: m(a.segment_border, b.segment_border),
            pill: m(a.pill, b.pill),
            logo_tile: m(a.logo_tile, b.logo_tile),
            hairline: m(a.hairline, b.hairline),
            border_card: m(a.border_card, b.border_card),
            border_control: m(a.border_control, b.border_control),
            border_popover: m(a.border_popover, b.border_popover),
            border_input: m(a.border_input, b.border_input),
            border_secondary: m(a.border_secondary, b.border_secondary),
            border_composer: m(a.border_composer, b.border_composer),
            border_shelf: m(a.border_shelf, b.border_shelf),
            border_tooltip: m(a.border_tooltip, b.border_tooltip),
            border_strong: m(a.border_strong, b.border_strong),
            text1: m(a.text1, b.text1),
            text2: m(a.text2, b.text2),
            text3: m(a.text3, b.text3),
            on_primary: m(a.on_primary, b.on_primary),
            send: m(a.send, b.send),
            send_glyph: m(a.send_glyph, b.send_glyph),
            signal: m(a.signal, b.signal),
            primary: m(a.primary, b.primary),
            ok: m(a.ok, b.ok),
            ok_dot: m(a.ok_dot, b.ok_dot),
            warn: m(a.warn, b.warn),
            bad: m(a.bad, b.bad),
            bad_text: m(a.bad_text, b.bad_text),
            merged: m(a.merged, b.merged),
            record: m(a.record, b.record),
            scrim: m(a.scrim, b.scrim),
            scrim_deep: m(a.scrim_deep, b.scrim_deep),
            toggle_on: m(a.toggle_on, b.toggle_on),
            toggle_on_knob: m(a.toggle_on_knob, b.toggle_on_knob),
            toggle_off: m(a.toggle_off, b.toggle_off),
            toggle_off_knob: m(a.toggle_off_knob, b.toggle_off_knob),
            avatar_ring: m(a.avatar_ring, b.avatar_ring),
            slider_rest: m(a.slider_rest, b.slider_rest),
            slider_thumb: m(a.slider_thumb, b.slider_thumb),
            slider_thumb_border: m(a.slider_thumb_border, b.slider_thumb_border),
            researcher: m(a.researcher, b.researcher),
            scout: m(a.scout, b.scout),
            atlas: m(a.atlas, b.atlas),
            iris: m(a.iris, b.iris),
            tag_skill: m(a.tag_skill, b.tag_skill),
            tag_command: m(a.tag_command, b.tag_command),
            tag_slash: m(a.tag_slash, b.tag_slash),
            caption_hover: m(a.caption_hover, b.caption_hover),
        }
    }
}

/// Whether a theme switch is still fading (the colours are a mix of two themes).
pub fn fading(cx: &App) -> bool {
    cx.has_global::<Crossfade>()
}

/// The mode the app is in, or is fading to.
pub fn target_mode(cx: &App) -> Mode {
    cx.try_global::<Crossfade>()
        .map(|f| f.to.mode)
        .unwrap_or(cx.theme().mode)
}

/// Switches the whole app to `mode`: the colours cross-fade over the kit's motion, at once under reduced motion (and
/// in scene renders, which draw at rest). The theme's `mode` reads the new mode from the first frame.
pub fn set_mode(mode: Mode, cx: &mut App) {
    if target_mode(cx) == mode {
        return;
    }
    let from = cx.theme().clone();
    let mut to = Theme::for_mode(mode);
    // A chosen accent stays through the switch (the shell writes it over the default every frame).
    if from.primary != Theme::for_mode(from.mode).primary {
        to.primary = from.primary;
    }
    if from.signal != Theme::for_mode(from.mode).signal {
        to.signal = from.signal;
    }
    if cx.reduce_motion() || crate::motion::resting() {
        land(to, cx);
        return;
    }
    let start = Theme::mix(&from, &to, 0.0);
    let running = cx.has_global::<Crossfade>();
    cx.set_global(Crossfade {
        from: Theme {
            mode,
            ..start.clone()
        },
        to,
        t: crate::motion::Transition::start(crate::motion::ease::THEME),
    });
    cx.set_global(Theme { mode, ..start });
    cx.refresh_windows();
    if !running {
        drive(cx);
    }
}

/// Steps a cross-fade on the display's frames of one window (the active one, else the first): 120 steps a second on a
/// 120 Hz display, where a 16 ms timer stepped it at 60, and only that window redraws while it fades; every window
/// redraws once as it lands. With no window to step on, or one the system is not drawing, it lands at once; one that
/// stops getting frames mid-fade lands after [`crate::motion::THEME_STALL`].
fn drive(cx: &mut App) {
    let Some(win) = cx.active_window().or_else(|| cx.windows().first().copied()) else {
        land_fade(cx);
        return;
    };
    let run = cx.default_global::<FadeLoop>().run;
    // Deferred: a switch made inside a window's own update cannot reach that window until the update ends.
    cx.defer(move |cx| {
        let drawn = win.update(cx, |_, window, _| {
            let drawn = window.is_visible();
            if drawn {
                window.on_next_frame(move |w, cx| crossfade_frame(run, w, cx));
            }
            drawn
        });
        if !matches!(drawn, Ok(true)) {
            land_fade(cx);
            return;
        }
        let mut seen = cx.default_global::<FadeLoop>().frames;
        cx.spawn(async move |cx| loop {
            cx.background_executor().timer(crate::motion::THEME_STALL).await;
            let watching = cx.update(|cx| {
                let l = cx.default_global::<FadeLoop>();
                let (same, frames) = (l.run == run, l.frames);
                if !same || !fading(cx) {
                    return false;
                }
                if frames == seen {
                    land_fade(cx);
                    return false;
                }
                seen = frames;
                true
            });
            if !watching {
                break;
            }
        })
        .detach();
    });
}

/// One display frame of a cross-fade: the mixed theme for this frame, and the next frame asked for until it rests.
fn crossfade_frame(run: u64, window: &mut Window, cx: &mut App) {
    if cx.default_global::<FadeLoop>().run != run {
        return;
    }
    cx.default_global::<FadeLoop>().frames += 1;
    if crossfade_step(cx) {
        window.refresh();
        window.on_next_frame(move |w, cx| crossfade_frame(run, w, cx));
    } else {
        cx.refresh_windows();
    }
}

/// Ends a fade in flight on its new theme.
fn land_fade(cx: &mut App) {
    if let Some(to) = cx.try_global::<Crossfade>().map(|f| f.to.clone()) {
        land(to, cx);
    }
}

/// Sets `to` at once, ending any fade in flight.
fn land(to: Theme, cx: &mut App) {
    if cx.has_global::<Crossfade>() {
        cx.remove_global::<Crossfade>();
        cx.default_global::<FadeLoop>().run += 1;
    }
    cx.set_global(to);
    cx.refresh_windows();
}

/// The mode a window opens in: set at once, with no fade. A saved Dark opened on light colours and faded to dark over
/// the first frames, so every launch looked like a theme switch.
pub fn open_in(mode: Mode, cx: &mut App) {
    if cx.theme().mode == mode && !cx.has_global::<Crossfade>() {
        return;
    }
    let mut to = Theme::for_mode(mode);
    let from = cx.theme().clone();
    if from.primary != Theme::for_mode(from.mode).primary {
        to.primary = from.primary;
    }
    if from.signal != Theme::for_mode(from.mode).signal {
        to.signal = from.signal;
    }
    land(to, cx);
}

/// One frame of a cross-fade: sets the mixed theme; false once it rests (the new theme set).
fn crossfade_step(cx: &mut App) -> bool {
    let Some(f) = cx.try_global::<Crossfade>() else {
        return false;
    };
    let (active, k) = (f.t.active(), f.t.progress());
    let next = if active {
        Theme::mix(&f.from, &f.to, k)
    } else {
        f.to.clone()
    };
    if !active {
        cx.remove_global::<Crossfade>();
    }
    cx.set_global(next);
    active
}

/// Sets the person's text size: the UI type scales by it ([`crate::typeface::TextSize`]) and every window redraws.
pub fn set_text_size(size: crate::typeface::TextSize, cx: &mut App) {
    if crate::typeface::text_scale() != size.scale() {
        crate::typeface::set_text_scale(size.scale());
        cx.refresh_windows();
    }
}

/// Avatar fills (TOKENS 1.5); the same in both themes. A person's default fill is their own bright colour
/// (`marks::person_fill`), never one of these.
pub mod avatar {
    pub const MAX: u32 = 0x2a2a2e;
    pub const PRIYA: u32 = 0xc98b6b;
    pub const JORDAN: u32 = 0x7c93a8;
    /// The monogram of a provider or agent with no logo (T346: never a default glyph).
    pub const UNKNOWN: u32 = 0x8e8e93;
}

/// macOS traffic lights (drawn by macOS itself; listed for the placement only) and the
/// Windows caption metrics (TOKENS 9).
pub mod chrome {
    /// Centre of the first light in window coordinates: x 40 - 18, y 44 - 18; 20 apart, 12 across.
    pub const LIGHTS_CENTRE: (f32, f32) = (22.0, 26.0);
    pub const CAPTION_W: f32 = 46.0;
    /// Glyphs centre on window y 36 (y 31 to 41): a 36 tall button centres them.
    pub const CAPTION_H: f32 = 36.0;
    /// Header right content ends 20 from the edge on macOS and 150 on Windows (130 + 20).
    pub const RIGHT_INSET_MAC: f32 = 20.0;
    pub const RIGHT_INSET_WIN: f32 = 150.0;
}

#[cfg(test)]
mod tests {
    /// A sidebar row's hover reads on the sidebar's grey in both themes (the plain
    /// light hover measured 1.045:1), and stays lighter than the selected row so the two never read alike.
    #[test]
    fn the_sidebar_hover_reads_on_the_sidebar_and_under_the_selected_grey() {
        fn lum(c: Hsla) -> f32 {
            let r = c.to_rgb();
            let f = |x: f32| if x <= 0.03928 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) };
            0.2126 * f(r.r) + 0.7152 * f(r.g) + 0.0722 * f(r.b)
        }
        let ratio = |a: Hsla, b: Hsla| {
            let (x, y) = (lum(a), lum(b));
            (x.max(y) + 0.05) / (x.min(y) + 0.05)
        };
        for t in [Theme::light(), Theme::dark()] {
            let on_sidebar = ratio(t.sidebar_hover, t.sidebar);
            assert!(on_sidebar >= 1.08, "{:?}: hover on the sidebar {on_sidebar:.3}:1", t.mode);
            assert!(ratio(t.selected_dm, t.sidebar) > on_sidebar, "{:?}: selected stays stronger than hover", t.mode);
        }
    }

    use super::*;

    fn lum(c: Hsla) -> f32 {
        let r = gpui::Rgba::from(c);
        let f = |v: f32| {
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(r.r) + 0.7152 * f(r.g) + 0.0722 * f(r.b)
    }

    fn contrast(a: Hsla, b: Hsla) -> f32 {
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// Reason R1 (SOT Tokens): one ground for the sidebar and the main pane in both themes (#fcfcfc / #141414), split by
    /// the hairline only. Readability (decision made with R1): text-1 and text-2 hold WCAG AA (4.5:1) on every surface they
    /// are drawn on (the ground, the card, the fill, the pill, the selected rows and the person's bubble); text-3 is meta
    /// only and holds 3:1 there. UI pass batch 2: a card has no fill, so its `border_card` reads on the page (1.2:1+).
    #[test]
    fn one_ground_for_sidebar_and_main_with_readable_text() {
        let mut bad = vec![];
        for t in [Theme::light(), Theme::dark()] {
            // Edition 3: the sidebar is the token's own step under the ground, close enough to read as one pane.
            assert_ne!(t.sidebar, t.bg, "{:?}: the sidebar has its own step", t.mode);
            assert!(
                contrast(t.sidebar, t.bg) < 1.35,
                "{:?}: the sidebar step stays quiet ({:.2}:1)",
                t.mode,
                contrast(t.sidebar, t.bg)
            );
            let r = contrast(t.border_card, t.bg);
            assert!(
                r >= 1.2,
                "{:?}: the card hairline is {r:.2}:1 on the ground, too faint to read",
                t.mode
            );
            let surfaces: Vec<(&str, Hsla)> = vec![
                ("bg", t.bg),
                ("card", t.card),
                ("fill", t.fill),
                ("pill", t.pill),
                ("selected", t.selected),
                ("selected_dm", t.selected_dm),
                // 1089: the person's bubble carries text3 (the message's meta lines).
                ("bubble", t.bubble),
            ];
            for (sn, s) in surfaces {
                for (name, ink, floor) in [
                    ("text1", t.text1, 4.5),
                    ("text2", t.text2, 4.5),
                    ("text3", t.text3, 3.0),
                ] {
                    let r = contrast(ink, s);
                    if r < floor {
                        bad.push(format!(
                            "{:?} {name} on {sn} {r:.2} (floor {floor})",
                            t.mode
                        ));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "text under its floor: {bad:?}");
        // Negative control: Reason's raw light text-2 (#191919 at 56%, #7d7d7d) misses AA on the tint, so the test bites.
        let t = Theme::light();
        assert!(
            contrast(hex(0x7d7d7d), t.selected) < 4.5,
            "the raw Reason text-2 would pass unchanged"
        );
    }

    /// Good Company (tokens.json colour.roles, adopted Nov 19 2026; contract change from edition 3): white or black
    /// with one grey, neutral only, no cream and no peach; both bubbles are the grey; the send is the ink button.
    #[test]
    fn surfaces_and_ink_follow_the_brand_tokens() {
        let l = Theme::light();
        assert_eq!((l.bg, l.sidebar, l.fill, l.selected), (hex(0xffffff), hex(0xfafafa), hex(0xf5f5f5), hex(0xececec)));
        assert_eq!((l.text1, l.text2, l.text3), (hex(0x141414), hex(0x525252), hex(0x6b6b6b)));
        assert_eq!((l.bubble, l.primary, l.signal), (hex(0xf5f5f5), hex(0x0b63bd), hex(0x7cc4ff)));
        assert_eq!((l.send, l.send_glyph), (hex(0x141414), hex(0xffffff)), "light send is the ink button");
        let d = Theme::dark();
        // Contract change (dark mode like Grok, Reason's dark as the reference): the
        // ground lifts from #0c0c0c to Reason's computed #121212 page and #141414 sidebar, the grey to its #1f1f1f surface.
        // Contract change: the sidebar steps under the page to #0e0e0e (was Reason's #141414).
        let r = reason_dark();
        assert_eq!((d.bg, d.sidebar, d.fill, d.selected), (r.0, hex(0x0e0e0e), r.2, r.3));
        assert_eq!((d.text1, d.text2, d.text3), (hex(0xf5f5f5), hex(0xb0b0b0), hex(0x8a8a8a)));
        for t in [&l, &d] {
            for (n, c) in [("bg", t.bg), ("sidebar", t.sidebar), ("fill", t.fill), ("selected", t.selected), ("bubble", t.bubble), ("text1", t.text1), ("text2", t.text2), ("text3", t.text3)] {
                assert_eq!(c.s, 0.0, "{:?} {n}: neutral grey only, no tint", t.mode);
            }
            assert!(contrast(t.text1, t.bubble) >= 7.0, "the words stay high-contrast on a bubble");
        }
    }

    /// Ticket 1089: light primary is link and accent text — AA on the ground, card and raised like dark's.
    #[test]
    fn light_primary_reads_at_aa_on_card_and_raised() {
        let t = Theme::light();
        for (sn, s) in [("bg", t.bg), ("card", t.card), ("raised", t.raised)] {
            let r = contrast(t.primary, s);
            assert!(r >= 4.5, "light primary is {r:.2}:1 on {sn}, under AA");
        }
    }

    /// Ticket 1030: dark primary is link text on the card and raised surfaces (Open Usage), so it reads at AA there.
    #[test]
    fn dark_primary_reads_at_aa_on_card_and_raised() {
        let t = Theme::dark();
        for (sn, s) in [("bg", t.bg), ("card", t.card), ("raised", t.raised)] {
            let r = contrast(t.primary, s);
            assert!(r >= 4.5, "dark primary is {r:.2}:1 on {sn}, under AA");
        }
    }

    /// Grok's layers: the sidebar is the darkest, the page a step lighter, the messages
    /// clear on it, and the chat box a moderate grey: plainly off the page, never the palest thing on screen. Light keeps
    /// the sidebar a step under the white page, and the box is Reason's white box on its hairline. Text reads at AA
    /// (4.5:1) on every layer, the box's placeholder (text-3) included.
    #[test]
    fn the_layers_step_from_the_sidebar_to_the_page_to_the_box() {
        for t in [Theme::light(), Theme::dark()] {
            let (fill, ground, k) = (gpui::Rgba::from(t.composer_box), gpui::Rgba::from(t.bg), crate::controls::composer::FILL_ALPHA);
            let shown: Hsla = gpui::Rgba { r: fill.r * k + ground.r * (1.0 - k), g: fill.g * k + ground.g * (1.0 - k), b: fill.b * k + ground.b * (1.0 - k), a: 1.0 }.into();
            let m = t.mode;
            match m {
                Mode::Dark => {
                    assert!(lum(t.sidebar) < lum(t.bg), "{m:?}: the sidebar is darker than the page");
                    // Contract change (the dark mode looked too light; it read
                    // #242424 at 1.2:1 or more): the box read Grok's #1f1f1f on its #121212 ground (07). Contract change
                    // (the grey chat box a couple of shades darker): it is the ground's own fill and stands off
                    // the page by its hairline, as light's white box does on its edge (the next test).
                    assert_eq!(shown, t.bg, "{m:?}: the box reads the ground");
                    assert!(contrast(t.border_composer, t.bg) >= 1.2, "{m:?}: its edge stands off the page ({:.2}:1)", contrast(t.border_composer, t.bg));
                }
                Mode::Light => {
                    assert!(lum(t.sidebar) < lum(t.bg), "{m:?}: the sidebar is a step under the page");
                    // Contract change (ours matches Reason's light box; it was the bubbles' grey since Nov 28):
                    // Reason's box (demo.reasonmachines.com, computed) is #ffffff with a
                    // 1px #ebebeb edge and no shadow, so ours reads pure white and stands off the page on that hairline.
                    let seen = gpui::Rgba::from(shown);
                    assert!(seen.r.min(seen.g).min(seen.b) * 255.0 >= 254.5, "{m:?}: the box reads #ffffff, Reason's white: {}", seen.r * 255.0);
                    assert!(t.shadow_composer().is_empty(), "{m:?}: no shadow, as Reason's");
                    let e = gpui::Rgba::from(t.border_composer);
                    let edge = 255.0 * (1.0 - e.a) + e.r * 255.0 * e.a;
                    assert!((edge - 235.0).abs() <= 1.5, "{m:?}: its edge reads Reason's #ebebeb: {edge}");
                    assert_eq!(t.composer, t.bubble, "{m:?}: the pills that borrow the composer keep the bubbles' grey");
                }
            }
            for (n, ground) in [("sidebar", t.sidebar), ("page", t.bg), ("bubble", t.bubble), ("box", shown)] {
                for (tn, ink) in [("text1", t.text1), ("text2", t.text2), ("text3", t.text3)] {
                    let r = contrast(ink, ground);
                    assert!(r >= 4.5, "{m:?}: {tn} on the {n} is {r:.2}:1, under AA");
                }
            }
        }
    }

    /// The grey chat box goes a couple of shades darker (the dark box and the failover note on it were both too light
    /// on the page). On the dark surface ramp (the sidebar, the ground, the grey,
    /// the composer's grey, the selected tint, the raised hover) the box's fill is two steps under the composer's grey:
    /// the ground. The note and the trays on it take the same fill, and the box and its shelves read by their hairline,
    /// as light's white box on its edge. Light keeps its white box, its grey shelves and no shelf edge.
    #[test]
    fn the_dark_box_and_its_note_are_two_steps_under_the_composer_grey() {
        let d = Theme::dark();
        let mut ramp = vec![d.sidebar, d.bg, d.raised, d.composer, d.selected, d.hover_raised];
        ramp.sort_by(|a, b| lum(*a).partial_cmp(&lum(*b)).unwrap());
        ramp.dedup();
        assert_eq!(ramp.len(), 6, "control: six steps on the ramp: {ramp:?}");
        let at = |c: Hsla| ramp.iter().position(|x| *x == c).unwrap_or_else(|| panic!("{c:?} is a step of the ramp"));
        assert_eq!(at(d.composer_box) + 2, at(d.composer), "the box's fill is two steps under the composer's grey");
        assert_eq!(d.composer_box, d.bg, "which is the ground");
        assert_eq!(d.fill_tray, d.composer_box, "the note on the box takes the box's fill");
        assert_eq!(d.border_shelf, d.border_composer, "a shelf on the box reads by the box's own hairline");
        assert!(contrast(d.border_composer, d.bg) >= 1.2, "which stands off the page");
        let l = Theme::light();
        assert_eq!((l.composer_box, l.fill_tray, l.border_composer), (hex(0xffffff), hex(0xf5f5f5), Hsla { a: 0.08, ..hex(0x141414) }), "light is unchanged");
        assert_eq!(l.border_shelf.a, 0.0, "and its shelves draw no edge");
    }

    /// Reason's dark (demo.reasonmachines.com, Nov 27 2026, computed styles): page, sidebar, surface, selected tint.
    fn reason_dark() -> (Hsla, Hsla, Hsla, Hsla) {
        (hex(0x121212), hex(0x141414), hex(0x1f1f1f), hex(0x262626))
    }

    /// Good Company: the dark ground is Reason's night and the grey lifts above it (dark is not light inverted); a card has no
    /// fill, so its hairline is lighter than the ground and reads at 1.2:1 at least.
    #[test]
    fn dark_ground_is_the_brand_night_and_the_card_a_hairline() {
        let t = Theme::dark();
        assert_eq!(t.bg, reason_dark().0, "the dark ground");
        assert!(lum(t.bg) > lum(hex(0x000000)) && lum(t.bg) < lum(t.raised), "the grey lifts above the ground");
        assert!(lum(t.border_card) > lum(t.bg), "the card hairline is lighter than the ground");
        let r = contrast(t.border_card, t.bg);
        assert!(r >= 1.2, "the card hairline is {r:.2}:1 on the ground, too faint to read");
    }

    /// The chip's tint is the ink at 14% over the composer; the ink on that tint reads at 4.5:1 in both themes.
    /// Since Nov 27 2026 the base is the box as drawn: its fill at the composer's alpha over the ground (the dark fill
    /// token is lighter than what shows, so that the box reads Reason's #2f2f2f).
    #[test]
    fn the_chip_inks_read_at_4_5_to_1_on_their_tint_in_both_themes() {
        for t in [Theme::light(), Theme::dark()] {
            let (fill, ground, k) = (gpui::Rgba::from(t.composer_box), gpui::Rgba::from(t.bg), crate::controls::composer::FILL_ALPHA);
            let base = gpui::Rgba { r: fill.r * k + ground.r * (1.0 - k), g: fill.g * k + ground.g * (1.0 - k), b: fill.b * k + ground.b * (1.0 - k), a: 1.0 };
            for ink in [t.tag_skill, t.tag_command, t.tag_slash] {
                let i = gpui::Rgba::from(ink);
                let mix = |a: f32, b: f32| a * 0.86 + b * 0.14;
                let tint = gpui::Rgba {
                    r: mix(base.r, i.r),
                    g: mix(base.g, i.g),
                    b: mix(base.b, i.b),
                    a: 1.0,
                };
                let (a, b) = (lum(ink), lum(tint.into()));
                let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(
                    ratio >= 4.5,
                    "{:?}: ink {ink:?} on its tint is {ratio:.2}:1",
                    t.mode
                );
            }
        }
    }

    /// The light grey reads better, with a hint of the signal: an approval card is the light grey again (ink at 3.5%,
    /// white at 5.5% on dark) and keeps the signal's hint in its hairline; a person who picks another signal gets the
    /// hint in that one. Contract change: it once washed the fill in the signal.
    #[test]
    fn an_approval_is_light_grey_with_the_signal_as_its_hint() {
        for t in [Theme::light(), Theme::dark()] {
            let (fill, line) = (t.approval_fill(), t.approval_line());
            let want = match t.mode {
                Mode::Light => Hsla { a: APPROVAL_FILL_LIGHT, ..t.text1 },
                Mode::Dark => hsla(0., 0., 1., APPROVAL_FILL_DARK),
            };
            assert_eq!(fill, want, "{:?}: ink at 3.5% on light, white at 5.5% on dark", t.mode);
            assert_eq!((line.h, line.s, line.l, line.a), (t.signal.h, t.signal.s, t.signal.l, APPROVAL_LINE), "{:?}: the hairline is the hint", t.mode);
            let mut peach = t.clone();
            peach.signal = hex(0xffb894);
            assert_eq!(peach.approval_line().h, peach.signal.h, "{:?}: a chosen signal carries over to the hint", t.mode);
            assert_eq!(peach.approval_fill(), fill, "{:?}: the grey does not follow the signal", t.mode);
        }
    }

    /// Good Company BRAND 2 and 16 (contract change from edition 3's sky switch): a toggle is ink when on, grey when
    /// off, never sky (sky means "needs you") and never green; the knob is the ground colour on the filled track.
    #[test]
    fn the_on_switch_is_ink_never_sky() {
        for t in [Theme::light(), Theme::dark()] {
            assert_eq!(t.toggle_on, t.text1, "{:?}: the on-track is the filled colour", t.mode);
            assert_eq!(t.toggle_on_knob, t.bg, "{:?}: the knob is the ground", t.mode);
            assert_ne!(t.toggle_on, t.signal, "{:?}: never the signal", t.mode);
            assert_ne!(t.toggle_on, t.ok_dot, "{:?}: never green", t.mode);
        }
    }

    use crate::typeface::{label, Role, TextSize};
    use gpui::{
        Context, InteractiveElement, IntoElement, ParentElement, Render, TestAppContext,
        VisualTestContext, Window,
    };
    use std::time::Duration;

    struct Probe;
    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            // A row, so the label takes its own width rather than the window's.
            gpui::Styled::items_start(gpui::Styled::flex(gpui::div())).child(
                label("Text size", Role::BODY, gpui::black()).debug_selector(|| "probe".into()),
            )
        }
    }

    /// Text size small, medium and large once did nothing. Each size draws the same label at its own size.
    #[gpui::test]
    fn the_text_size_scales_a_label(cx: &mut TestAppContext) {
        cx.update(init);
        let (_, cx) = cx.add_window_view(|_, _| Probe);
        // The text's width follows its size exactly; its line box rounds up to a whole pixel (Small at 13.4 keeps
        // Medium's 14 line), so the order is read off the width and the reference off the height.
        let measure = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            let b = cx.debug_bounds("probe").expect("the label draws");
            (f32::from(b.size.width), f32::from(b.size.height))
        };
        let mut sizes = Vec::new();
        for size in TextSize::ALL {
            cx.update(|_, cx| set_text_size(size, cx));
            sizes.push(measure(cx));
        }
        cx.update(|_, cx| set_text_size(TextSize::Default, cx));
        assert!(
            sizes[0].0 < sizes[1].0 && sizes[1].0 < sizes[2].0,
            "Small, Medium, Large measure {sizes:?}"
        );
        // Contract change: the probe is 14 reading text, which now sets Reason's 20 line (was 18).
        assert_eq!(sizes[1].1, crate::typeface::MESSAGE_LINE, "Medium is the reference size, 14 on its 20 line");
        assert_eq!(
            TextSize::parse("default"),
            Some(TextSize::Default),
            "the core keeps Medium as default"
        );
        assert_eq!(
            (TextSize::parse("large"), TextSize::parse("Small")),
            (Some(TextSize::Large), Some(TextSize::Small))
        );
    }

    /// The theme switch was choppy. The colours cross-fade over the kit's motion; the
    /// mode is the new one at once; under reduced motion the switch is instant.
    /// Contract change (120 Hz): the fade stepped on a 16 ms timer, so a 120 Hz display drew it at 60 and every window,
    /// the inactive ones too, redrew on each step. It steps on the display's frames of one window: a timer's tick alone
    /// moves nothing, each delivered frame moves it, and once it lands no frame is asked for.
    #[gpui::test]
    fn a_theme_switch_cross_fades_and_is_instant_under_reduced_motion(cx: &mut TestAppContext) {
        cx.update(init);
        let (_probe, cx) = cx.add_window_view(|_, _| Probe);
        let (light, dark) = (Theme::light().bg, Theme::dark().bg);
        let t0 = std::time::Instant::now();
        crate::motion::set_virtual_now(Some(t0));
        cx.update(|_, cx| set_mode(Mode::Dark, cx));
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| (cx.theme().mode, cx.theme().bg)),
            (Mode::Dark, light),
            "the colours start where they were"
        );
        let third = crate::motion::ease::THEME.dur.as_millis() as u64 / 3;
        crate::motion::set_virtual_now(Some(t0 + Duration::from_millis(third)));
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| cx.theme().bg), light, "a timer's tick alone moves nothing: it waits for the display");
        let frame = |cx: &mut VisualTestContext| cx.update(|w, cx| w.simulate_next_frame(cx));
        assert!(frame(cx) > 0, "the fade asked the display for its next frame");
        let mid = cx.update(|_, cx| cx.theme().bg);
        assert!(
            mid.l < light.l && mid.l > dark.l,
            "on the way: {mid:?} between {light:?} and {dark:?}"
        );
        crate::motion::set_virtual_now(Some(t0 + Duration::from_millis(1000)));
        let mut delivered = 0;
        while frame(cx) > 0 {
            delivered += 1;
            assert!(delivered < 5, "the fade lands on the first frame past its end");
        }
        assert_eq!(cx.update(|_, cx| cx.theme().bg), dark, "it rests on the new theme");
        assert!(
            !cx.update(|_, cx| cx.has_global::<Crossfade>()),
            "and stops asking for frames"
        );
        cx.update(|_, cx| {
            cx.set_reduce_motion(true);
            set_mode(Mode::Light, cx);
        });
        assert_eq!(
            cx.update(|_, cx| cx.theme().bg),
            light,
            "reduced motion: at once"
        );
        assert_eq!(frame(cx), 0, "reduced motion asks for no frame");
        crate::motion::set_virtual_now(None);
    }

    /// Reduced motion turned on mid-fade lands the switch at once, but the fade's next frame was already asked for; a
    /// switch after that started a second loop beside it, and both stepped the fade on every frame. A landed fade leaves
    /// no loop behind, so the new fade steps on one: one frame asked for per frame.
    #[gpui::test]
    fn a_fade_landed_by_reduced_motion_leaves_one_loop_for_the_next(cx: &mut TestAppContext) {
        cx.update(init);
        let (_probe, cx) = cx.add_window_view(|_, _| Probe);
        let t0 = std::time::Instant::now();
        crate::motion::set_virtual_now(Some(t0));
        let frame = |cx: &mut VisualTestContext| cx.update(|w, cx| w.simulate_next_frame(cx));
        cx.update(|_, cx| set_mode(Mode::Dark, cx));
        cx.run_until_parked();
        cx.update(|_, cx| {
            cx.set_reduce_motion(true);
            set_mode(Mode::Light, cx);
            cx.set_reduce_motion(false);
            set_mode(Mode::Dark, cx);
        });
        cx.run_until_parked();
        assert!(fading_in(cx), "control: the new switch fades");
        frame(cx);
        let third = crate::motion::ease::THEME.dur.as_millis() as u64 / 3;
        crate::motion::set_virtual_now(Some(t0 + Duration::from_millis(third)));
        assert_eq!(frame(cx), 1, "one loop steps the fade");
        crate::motion::set_virtual_now(Some(t0 + Duration::from_millis(1000)));
        let mut delivered = 0;
        while frame(cx) > 0 {
            delivered += 1;
            assert!(delivered < 5, "the fade lands on the first frame past its end");
        }
        assert_eq!(cx.update(|_, cx| cx.theme().bg), Theme::dark().bg, "it rests on dark");
        crate::motion::set_virtual_now(None);
    }

    /// The fade steps only on frames the display delivers, and a window the system does not draw (minimized, fully
    /// covered, a script's unfocused window) gets none: a switch there held the old colours with no end. A fade that
    /// gets no frame lands once it has waited twice its own length. The control: it still fades for its own length.
    #[gpui::test]
    fn a_fade_that_gets_no_frame_lands_within_its_bound(cx: &mut TestAppContext) {
        cx.update(init);
        let (_probe, cx) = cx.add_window_view(|_, _| Probe);
        crate::motion::set_virtual_now(Some(std::time::Instant::now()));
        cx.update(|_, cx| set_mode(Mode::Dark, cx));
        cx.run_until_parked();
        cx.executor().advance_clock(crate::motion::ease::THEME.dur);
        cx.run_until_parked();
        assert!(fading_in(cx), "control: no frame yet, and it is still inside its own length");
        cx.executor().advance_clock(crate::motion::ease::THEME.dur * 2);
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| cx.theme().bg), Theme::dark().bg, "it lands on dark with no frame delivered");
        assert!(!fading_in(cx), "nothing left fading");
        crate::motion::set_virtual_now(None);
    }

    /// A switch on a window the system is not drawing lands at once: no frame will come to step it.
    #[gpui::test]
    fn a_switch_on_a_window_not_drawn_lands_at_once(cx: &mut TestAppContext) {
        cx.update(init);
        let (_probe, cx) = cx.add_window_view(|_, _| Probe);
        crate::motion::set_virtual_now(Some(std::time::Instant::now()));
        cx.simulate_visibility_change(gpui::WindowVisibility::Hidden);
        cx.update(|_, cx| set_mode(Mode::Dark, cx));
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| cx.theme().bg), Theme::dark().bg, "dark at once");
        assert!(!fading_in(cx), "nothing left fading");
        assert_eq!(cx.update(|w, cx| w.simulate_next_frame(cx)), 0, "and no frame asked for");
        crate::motion::set_virtual_now(None);
    }

    fn fading_in(cx: &mut VisualTestContext) -> bool {
        cx.update(|_, cx| fading(cx))
    }

    /// With no window open there is no display to step on: the switch lands at once instead of holding a fade forever.
    #[gpui::test]
    fn a_switch_with_no_window_lands_at_once(cx: &mut TestAppContext) {
        cx.update(init);
        crate::motion::set_virtual_now(Some(std::time::Instant::now()));
        cx.update(|cx| set_mode(Mode::Dark, cx));
        cx.run_until_parked();
        assert_eq!(cx.update(|cx| cx.theme().bg), Theme::dark().bg, "dark at once");
        assert!(!cx.update(|cx| fading(cx)), "nothing left fading");
        crate::motion::set_virtual_now(None);
    }

    /// A window opens in the saved mode from its first frame: no fade from the default light, motion on or off.
    #[gpui::test]
    fn a_window_opens_in_its_saved_mode_without_a_fade(cx: &mut TestAppContext) {
        cx.update(init);
        crate::motion::set_virtual_now(Some(std::time::Instant::now()));
        cx.update(|cx| open_in(Mode::Dark, cx));
        assert_eq!(
            cx.update(|cx| (cx.theme().mode, cx.theme().bg)),
            (Mode::Dark, Theme::dark().bg),
            "dark from the first frame"
        );
        assert!(!cx.update(|cx| cx.has_global::<Crossfade>()), "no fade asks for frames");
        crate::motion::set_virtual_now(None);
    }
}
