//! Onboarding's right half (UI-RULES 8: the left side is where you choose, the right side a demo of the app): a
//! live skeleton of the app shell (the sidebar with Direct and the device list, the usage corner at its foot, a DM
//! header and the composer) drawn with the kit's pieces. Text nobody has chosen yet is a 1 px hairline block, never
//! made-up data. Each choice enters at the place it will live: a provider's mark in the usage corner, the first
//! Pilot under Direct and in its DM header, a connected device in the device list. Enter is a fade and a 6 px
//! rise on the soft ease-out in 150 ms; under reduce motion only the opacity changes. Nothing moves at rest.
//!
//! The final Continue morphs the panel into the first screen (scene 105f: the first Pilot's DM on the first-run
//! sidebar): the left half folds away as the panel grows to the window and its sidebar to the app's width.

use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{div, img, App, IntoElement, ImageSource, InteractiveElement, ObjectFit, ParentElement, RenderImage, SharedString, Styled, StyledImage, Window};
use nova_kit::icons::{mark, Mark};
use nova_kit::motion::{ease, Ease, Transition};
use nova_kit::icons::icon;
use nova_kit::overlays::{glyph, menu::lead};
use nova_kit::typeface::{label, Role};
use nova_kit::units::{hair, radius, sp_2, sp_3, sp_4, sp_6, sp_8, sp_12, zoom, HEADER_H, SIDEBAR_W};
use nova_kit::{u, ActiveTheme};

use crate::pages::foundations::data::{Device, Provider};

/// A new piece fades in and rises into its place (UI-RULES 7) on the soft ease-out its test asks for: the page token,
/// whose content also fades and rises (INSERT's ease-out is too even for it).
pub const ENTER: Ease = ease::PAGE;
/// How far (CSS px) a new piece rises into its place.
pub const RISE: f32 = 6.0;
/// The panel growing into the first screen (UI-RULES 7, panels: at most 200 ms): the drawer curve that UI-RULES 10
/// batch 2 landed for panels.
pub const MORPH: Ease = ease::DRAWER;

// Sizes by role (#1029): the preview is the app's shell, so its rows and header are the app's.
/// Around the app frame inside the right half.
const INSET: f32 = PAINT_INSET;
/// Around the painted panel inside the right half (the reference's panel nearly fills its half).
pub const PAINT_INSET: f32 = sp_6;
/// The paint showing around the app frame that floats on it: a share of the half's width, never under 24 px
/// (the window minimum) and never over 56 px (a wide window keeps the frame the subject).
pub fn frame_pad(half_w: f32) -> f32 {
    (half_w * 0.08).clamp(sp_12, 56.0)
}

/// The plate the app frame floats on (Good Company BRAND: `backgrounds/sky-day.jpg` in light, `sky-night.jpg` in
/// dark, a soft blend of sky and a peach haze in one slow swirl). Embedded, each decoded once.
pub(crate) static SKY_DAY_JPG: &[u8] = include_bytes!("../../../assets/sky-day.jpg");
static SKY_NIGHT_JPG: &[u8] = include_bytes!("../../../assets/sky-night.jpg");

/// Good Company BRAND 4: the logo files themselves, never the word retyped. The app icon (day, or night in dark) is the
/// Dock's own 32 px at 2x frame, a PNG: its sky wash is an image, which the SVG renderer does not draw.
static ICON_DAY_PNG: &[u8] = include_bytes!("../../../assets/brand-icon-day.png");
static ICON_NIGHT_PNG: &[u8] = include_bytes!("../../../assets/brand-icon-night.png");
static MARK_SVG: &[u8] = include_bytes!("../../../assets/brand-mark.svg");
// Brand rule 4: paper letters on night, as in nova-wordmark-on-night.svg.
static MARK_NIGHT_SVG: &[u8] = include_bytes!("../../../assets/brand-mark-night.svg");

fn mark_svg(dark: bool) -> &'static [u8] {
    if dark { MARK_NIGHT_SVG } else { MARK_SVG }
}

/// Device-pixel raster target for [`logo`]: supersampled at 2x display pixels (matching GPUI's smooth SVG factor)
/// instead of scaling the SVG's full 512x512 viewBox up to 2048x2048 for an 18 px icon.
fn logo_raster_px(size: f32, scale: f32) -> i32 {
    (size * scale * gpui::SMOOTH_SVG_SCALE_FACTOR).ceil().clamp(1.0, 512.0) as i32
}

/// A logo file drawn in its own colours at `size` CSS px. Rasterised here, once per file and pixel size, so it is on
/// the first frame (an `img` of SVG bytes loads in the background and draws nothing until it lands).
fn logo(bytes: &'static [u8], size: f32, sel: &'static str, window: &Window, cx: &App) -> gpui::Div {
    thread_local! {
        static DRAWN: std::cell::RefCell<Vec<(usize, i32, Arc<RenderImage>)>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    let scale = window.scale_factor() * zoom();
    let px = logo_raster_px(size, scale);
    let key = (bytes.as_ptr() as usize, px);
    let found = DRAWN.with(|d| d.borrow().iter().find(|e| (e.0, e.1) == key).map(|e| e.2.clone()));
    let image = found.or_else(|| {
        let svg = cx.svg_renderer().parse_svg(bytes).ok()?;
        let dim = gpui::DevicePixels(px);
        let r = cx.svg_renderer().render_parsed(&svg, gpui::SvgSize::ExactSize(gpui::size(dim, dim))).ok()?;
        DRAWN.with(|d| d.borrow_mut().push((key.0, key.1, r.clone())));
        Some(r)
    });
    let d = div().flex_none().size(u(size));
    match image {
        Some(r) => d.child(img(ImageSource::Render(r)).size_full().object_fit(ObjectFit::Contain).debug_selector(move || sel.into())),
        None => d,
    }
}

/// The app icon at `size` CSS px, decoded once per mode.
fn app_icon(dark: bool, size: f32, sel: &'static str) -> gpui::Div {
    thread_local! {
        static ICONS: std::cell::RefCell<[Option<Arc<RenderImage>>; 2]> = const { std::cell::RefCell::new([None, None]) };
    }
    let i = usize::from(dark);
    let image = ICONS.with(|c| {
        let mut c = c.borrow_mut();
        if c[i].is_none() {
            c[i] = decode(if dark { ICON_NIGHT_PNG } else { ICON_DAY_PNG });
        }
        c[i].clone()
    });
    let d = div().flex_none().size(u(size));
    match image {
        Some(r) => d.child(img(ImageSource::Render(r)).size_full().object_fit(ObjectFit::Contain).debug_selector(move || sel.into())),
        None => d,
    }
}

fn decode(jpg: &[u8]) -> Option<Arc<RenderImage>> {
    image::load_from_memory(jpg).ok().map(|i| {
        let mut rgba = i.to_rgba8();
        // GPUI's RenderImage is BGRA.
        for p in rgba.pixels_mut() {
            p.0.swap(0, 2);
        }
        Arc::new(RenderImage::new(vec![image::Frame::new(rgba)]))
    })
}

thread_local! {
    /// The decoded plates, day then night: held while onboarding draws and freed when it ends ([`free`]); a 1600 x 900
    /// plate is 6 to 14 MB with its GPU texture (Speed lane audit).
    static PLATES: std::cell::RefCell<[Option<Arc<RenderImage>>; 2]> = const { std::cell::RefCell::new([None, None]) };
}

/// The decoded plate for the theme (`night` in dark), or None if it cannot be decoded (the panel is then the plain
/// hairline frame). Decoded on first use, then held until [`free`].
pub fn paint(night: bool) -> Option<Arc<RenderImage>> {
    let i = usize::from(night);
    PLATES.with(|p| {
        let mut p = p.borrow_mut();
        if p[i].is_none() {
            p[i] = decode(if night { SKY_NIGHT_JPG } else { SKY_DAY_JPG });
        }
        p[i].clone()
    })
}

/// Whether a decoded plate is held.
pub fn held() -> bool {
    PLATES.with(|p| p.borrow().iter().any(Option::is_some))
}

/// Onboarding ended: the plates are let go, and their textures dropped from the window's atlas.
pub fn free(window: &mut Window) {
    for plate in PLATES.with(|p| std::mem::take(&mut *p.borrow_mut())).into_iter().flatten() {
        let _ = window.drop_image(plate);
    }
}
/// The frame's corner (UI-RULES 3: cards 12).
const FRAME_R: f32 = radius::CARD;
/// The share of the frame the sidebar takes at rest; it grows to the app's [`SIDEBAR_W`] in the morph.
const SIDEBAR_SHARE: f32 = 0.36;
/// Sidebar and nav rows (UI-RULES 3).
const ROW_H: f32 = 40.0;
/// A section label's line ("Direct", "Devices").
const SECTION_H: f32 = 24.0;
/// A mark or avatar in a row.
const AVATAR: f32 = 20.0;
/// A provider mark in the usage corner.
const BRAND: f32 = 18.0;
/// A skeleton text line's height and its corner.
const LINE_H: f32 = 8.0;
const LINE_R: f32 = 4.0;
/// The usage corner's meter (the popover's thin bar).
const METER_H: f32 = 4.0;
/// The composer's skeleton pill.
const COMPOSER_H: f32 = 48.0;
const COMPOSER_W: f32 = 420.0;
/// The open DM's row fill: text-1 at 10% (UI-RULES 1, selected nav rows).
const SELECTED: f32 = 0.10;

/// How an entering piece draws at eased progress `p` (0..1): its opacity and how far (px) it still sits below its
/// place. Under reduce motion it only fades.
pub fn enter(p: f32, reduce: bool) -> (f32, f32) {
    (p, if reduce { 0.0 } else { (1.0 - p) * RISE })
}

/// What the person has chosen so far, and when each choice arrived.
#[derive(Default)]
pub struct Preview {
    /// The picked provider tile.
    provider: Option<(usize, Transition)>,
    /// The first Pilot Continue made: its name and the provider it runs on.
    pilot: Option<(SharedString, SharedString, Transition)>,
    /// The devices step was reached: the devices that can run work are listed.
    devices: Option<Transition>,
    /// The fold into the first screen.
    morph: Option<Transition>,
    /// What the first question picked: the glyph and the line saying what opens in the main pane.
    first: Option<(&'static str, &'static str, Transition)>,
}

impl Preview {
    /// The picked tile changed: a new pick pops in, none takes the mark away.
    pub fn provider(&mut self, i: Option<usize>) {
        match i {
            Some(i) if self.provider.as_ref().map(|p| p.0) != Some(i) => self.provider = Some((i, Transition::start(ENTER))),
            Some(_) => {}
            None => self.provider = None,
        }
    }
    /// The first question was answered: the main pane says what will open there.
    pub fn first(&mut self, glyph: &'static str, line: &'static str) {
        if self.first.as_ref().map(|f| f.1) != Some(line) {
            self.first = Some((glyph, line, Transition::start(ENTER)));
        }
    }
    /// The line the main pane shows for the first question's answer, once there is one.
    pub fn landing(&self) -> Option<&'static str> {
        self.first.as_ref().map(|f| f.1)
    }
    /// The devices step is on screen: this computer and any paired device join the list (`settled` for a flow that
    /// opens on it).
    pub fn devices(&mut self, settled: bool) {
        if self.devices.is_none() {
            self.devices = Some(if settled { Transition::done(ENTER) } else { Transition::start(ENTER) });
        }
    }
    /// Continue made the first Pilot: it grows in while the panel folds into the first screen.
    pub fn pilot(&mut self, name: SharedString, runs_on: SharedString) {
        self.pilot = Some((name, runs_on, Transition::start(ENTER)));
        self.morph = Some(Transition::start(MORPH));
    }
    /// Whether the fold into the first screen has started (Continue is spent).
    pub fn finishing(&self) -> bool {
        self.morph.is_some()
    }
    /// Whether anything on the preview is still moving (nothing is at rest).
    pub fn moving(&self) -> bool {
        let tr = |t: &Transition| t.active();
        self.provider.as_ref().is_some_and(|p| tr(&p.1)) || self.first.as_ref().is_some_and(|f| tr(&f.2)) || self.pilot.as_ref().is_some_and(|c| tr(&c.2)) || self.devices.as_ref().is_some_and(tr) || self.morph.as_ref().is_some_and(tr)
    }
    /// The fold's progress: (how far the geometry has moved, how far the left half has faded). Reduce motion keeps
    /// the geometry still and only fades.
    pub fn fold(&self, window: &mut Window, cx: &App) -> (f32, f32) {
        let Some(tr) = self.morph else { return (0.0, 0.0) };
        let p = tr.tick(window, cx);
        (if cx.reduce_motion() { 0.0 } else { p }, p)
    }

    /// The right half: `providers` are the step's tiles, `devices` the places work can run.
    pub fn element(&self, providers: &[Provider], devices: &[Device], window: &mut Window, cx: &mut App) -> gpui::Div {
        let t = cx.theme().clone();
        let reduce = cx.reduce_motion();
        let (m, _) = self.fold(window, cx);
        let vw = f32::from(window.viewport_size().width) / zoom();
        let width = vw - vw / 2.0 * (1.0 - m);
        let pad = frame_pad(vw / 2.0) * (1.0 - m);
        let inset = INSET * (1.0 - m) + pad;
        let frame_w = width - 2.0 * inset;
        let side_w = frame_w * SIDEBAR_SHARE + (SIDEBAR_W - frame_w * SIDEBAR_SHARE) * m;
        let arrive = |tr: &Transition, window: &mut Window| enter(tr.tick(window, cx), reduce);

        // The sidebar: workspace, nav, Direct, devices, and the usage corner at its foot.
        let mut side = div()
            .debug_selector(|| "onb-preview-sidebar".into())
            .flex_none()
            .w(u(side_w))
            .h_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(t.sidebar)
            .rounded_l(u(FRAME_R * (1.0 - m)))
            .border_r(hair(0.5))
            .border_color(t.border_card)
            .px(u(sp_4))
            .pt(u(sp_8))
            .child({
                // The app's own icon heads the sidebar, not an empty circle.
                let dark = t.mode == nova_kit::theme::Mode::Dark;
                div().flex_none().h(u(ROW_H)).px(u(sp_4)).flex().items_center().gap(u(sp_4))
                    .child(div().debug_selector(|| "onb-preview-app-icon".into()).child(app_icon(dark, AVATAR, "onb-preview-app-icon-img")))
                    .child(block(SKETCH_WORKSPACE, LINE_H, &t).debug_selector(|| "onb-preview-skel-workspace".into()))
            });
        // The nav rows are the app's own words (as the section labels are), so they are drawn, not sketched.
        for (i, (glyph, name)) in NAV.into_iter().enumerate() {
            let sel = format!("onb-preview-skel-nav-{i}");
            side = side.child(
                div().flex_none().h(u(ROW_H)).px(u(sp_4)).flex().items_center().gap(u(sp_4)).overflow_hidden()
                    .child(div().flex_none().size(u(AVATAR)).flex().items_center().justify_center().child(icon(glyph, NAV_ICON, t.text2)))
                    .child(div().flex_1().min_w_0().overflow_hidden().debug_selector(move || sel).child(label(name, Role::BODY, t.text2).whitespace_nowrap().text_ellipsis())),
            );
        }
        side = side.child(section("People", &t));
        side = match &self.pilot {
            Some((name, _, tr)) => {
                let (o, rise) = arrive(tr, window);
                // The row grows into the list: its height opens as it fades and rises (all at once under reduce motion).
                let h = if reduce { ROW_H } else { ROW_H * o };
                let id = format!("onb-preview-direct-{name}");
                side.child(
                    div().h(u(h)).overflow_hidden().child(
                        div()
                            .debug_selector(move || id)
                            .relative()
                            .top(u(rise))
                            .opacity(o)
                            .h(u(ROW_H))
                            .px(u(sp_4))
                            .flex()
                            .items_center()
                            .gap(u(sp_4))
                            .rounded(u(FRAME_R))
                            .bg(t.text1.opacity(SELECTED))
                            .child(mark(Mark::Lead, AVATAR, &t))
                            .child(label(name.clone(), Role::BODY, t.text1)),
                    ),
                )
            }
            // The first Pilot's shape waits in its place, quiet, not an empty circle.
            None => side.child(
                div().flex_none().h(u(ROW_H)).px(u(sp_4)).flex().items_center().gap(u(sp_4)).debug_selector(|| "onb-preview-direct-empty".into())
                    .child(div().opacity(WAITING).debug_selector(|| "onb-preview-pilot-shape".into()).child(mark(Mark::Lead, AVATAR, &t)))
                    .child(block(SKETCH_DIRECT, LINE_H, &t).debug_selector(|| "onb-preview-skel-direct".into())),
            ),
        };
        side = side.child(section("Computers", &t));
        side = match &self.devices {
            Some(tr) => {
                let (o, rise) = arrive(tr, window);
                devices.iter().fold(side, |s, d| {
                    let id = format!("onb-preview-device-{}", d.name);
                    s.child(
                        div()
                            .debug_selector(move || id)
                            .relative()
                            .top(u(rise))
                            .opacity(o)
                            .h(u(ROW_H))
                            .px(u(sp_4))
                            .flex()
                            .items_center()
                            .gap(u(sp_4))
                            .child(glyph(d.glyph, BRAND, t.text2))
                            .child(label(d.name.clone(), Role::BODY, t.text1)),
                    )
                })
            }
            None => side.child(skeleton_row("onb-preview-skel-devices".into(), SKETCH_DEVICE, false, &t).debug_selector(|| "onb-preview-devices-empty".into())),
        };
        // The usage corner (the profile row's accounts): the picked provider's mark, its plan and limit left as blocks.
        let picked = self.provider.as_ref().and_then(|(i, tr)| providers.get(*i).map(|p| (p, tr)));
        let corner = match picked {
            Some((p, tr)) => {
                let (o, rise) = arrive(tr, window);
                let id = format!("onb-preview-usage-{}", p.name);
                div().child(
                    div()
                        .debug_selector(move || id)
                        .relative()
                        .top(u(rise))
                        .opacity(o)
                        .flex()
                        .flex_col()
                        .gap(u(sp_3))
                        .child(div().flex().items_center().gap(u(sp_4)).child(lead(&p.lead, BRAND, t.text1, &t)).child(label(p.name.clone(), Role::CONTROL, t.text1)).child(div().flex_1()).child(block(SKETCH_PLAN, LINE_H, &t)))
                        .child(div().w_full().h(u(METER_H)).rounded(u(LINE_R)).border(hair(0.5)).border_color(t.border_card)),
                )
            }
            None => div().debug_selector(|| "onb-preview-usage-empty".into()).flex().items_center().gap(u(sp_4)).child(dot(BRAND, &t)).child(block(SKETCH_ACCOUNT, LINE_H, &t).debug_selector(|| "onb-preview-skel-account".into())),
        };
        side = side.child(div().flex_1()).child(div().debug_selector(|| "onb-preview-usage".into()).border_t(hair(0.5)).border_color(t.border_card).py(u(sp_6)).px(u(sp_2)).child(corner));

        // The DM header and the thread under it, with the composer at the foot.
        let head = match &self.pilot {
            Some((name, runs_on, tr)) => {
                let (o, rise) = arrive(tr, window);
                let id = format!("onb-preview-dm-{name}");
                div()
                    .debug_selector(move || id)
                    .relative()
                    .top(u(rise))
                    .opacity(o)
                    .flex()
                    .items_center()
                    .gap(u(sp_4))
                    .child(mark(Mark::Lead, AVATAR, &t))
                    .child(label(name.clone(), Role::BODY, t.text1))
                    .child(label(format!("Runs on {runs_on}"), Role::META, t.text2))
            }
            None => div().debug_selector(|| "onb-preview-dm-empty".into()).flex().items_center().gap(u(sp_4)).child(dot(AVATAR, &t)).child(block(SKETCH_HEAD, LINE_H, &t)),
        };
        // Where the first screen will open: a quiet tile and one line, until the first Pilot's DM takes the pane.
        let landing = match (&self.pilot, &self.first) {
            (Some(_), _) => div(),
            (None, first) => {
                let (glyph, line, (o, rise)) = match first {
                    Some((g, l, tr)) => (*g, *l, arrive(tr, window)),
                    None => (LANDING.0, LANDING.1, (1.0, 0.0)),
                };
                div()
                    .debug_selector(|| "onb-preview-landing".into())
                    .relative()
                    .top(u(rise))
                    .opacity(o)
                    .px(u(sp_8))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(u(sp_6))
                    // Before a pick the pane holds the n with eyes; a pick shows what it opens.
                    .child(match first {
                        None => div().debug_selector(|| "onb-preview-mark".into()).child(logo(mark_svg(t.mode == nova_kit::theme::Mode::Dark), LANDING_MARK, "onb-preview-mark-img", window, cx)),
                        Some(_) => div().flex_none().size(u(LANDING_TILE)).rounded(u(radius::ROW)).bg(t.hover).flex().items_center().justify_center().child(icon(glyph, NAV_ICON, t.text1)),
                    })
                    .child(label(line, Role::META, t.text3).debug_selector(|| "onb-preview-landing-line".into()))
            }
        };
        let main = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(div().flex_none().h(u(HEADER_H)).px(u(sp_8)).flex().items_center().border_b(hair(0.5)).border_color(t.border_card).child(head))
            .child(div().flex_1().min_h_0().flex().items_center().justify_center().overflow_hidden().child(landing))
            .child(div().flex_none().px(u(sp_8)).pb(u(sp_8)).flex().justify_center().child(
                div().w_full().max_w(u(COMPOSER_W)).h(u(COMPOSER_H)).rounded_full().border(hair(0.5)).border_color(t.border_card).px(u(sp_8)).flex().items_center().overflow_hidden()
                    .child(label("Message", Role::BODY, t.text3).whitespace_nowrap()),
            ));

        // The painted panel fills the half inside a small margin; the app frame floats on it. In the morph the paint
        // fades and both insets close, so the frame ends as the window.
        let paint_inset = PAINT_INSET * (1.0 - m);
        let mut panel = div().debug_selector(|| "onb-paint".into()).relative().size_full().overflow_hidden().rounded(u(FRAME_R * (1.0 - m)));
        if let Some(p) = paint(t.mode == nova_kit::theme::Mode::Dark) {
            panel = panel.child(img(ImageSource::Render(p)).absolute().left_0().top_0().size_full().object_fit(ObjectFit::Cover).rounded(u(FRAME_R * (1.0 - m))).opacity(1.0 - m));
        }
        div().debug_selector(|| "onb-preview".into()).flex_none().w(u(width)).h_full().p(u(paint_inset)).child(
            panel.child(
                div().absolute().left_0().top_0().size_full().p(u(pad)).child(
                    div()
                        .debug_selector(|| "onb-preview-frame".into())
                        .size_full()
                        .flex()
                        .overflow_hidden()
                        .rounded(u(FRAME_R * (1.0 - m)))
                        .border(hair(0.5))
                        .border_color(t.border_card.opacity(1.0 - m))
                        .bg(t.bg)
                        .child(side)
                        .child(main),
                ),
            ),
        )
    }
}

/// What the first run has built so far, for [`company`]: each part is `None` (a skeleton) until its answer lands.
pub struct Company {
    /// The workspace name, once there is a company to name.
    pub name: Option<SharedString>,
    /// Pilots: the hire (its mark, name and line). The setup guide is no Pilot and has no row (DECISIONS).
    pub pilots: Vec<(Mark, SharedString, SharedString)>,
    /// The first job is a Pilot of the person's own, made when the run ends: its place in Pilots.
    pub own: bool,
    /// People, once just me or a team is answered: each name with its initials, and whether a team (an Add a person
    /// row and #general).
    pub people: Option<(Vec<(SharedString, SharedString)>, bool)>,
    /// The usage corner: each plan's name and its line (signed in, or waiting).
    pub plans: Vec<(SharedString, SharedString)>,
    /// The main pane's header: whose chat opens first.
    pub head: Option<(Mark, SharedString, SharedString)>,
    /// The autonomy the person chose for the first Pilot, shown on it in the header.
    pub mode: Option<SharedString>,
    /// The part the step on screen builds: it stays lit while the rest of the shell steps back.
    pub focus: Option<Part>,
}

/// A part of the app's shell a first-run step builds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Usage,
    People,
    Pilots,
}

/// How far a part the step is not about steps back.
const DIM: f32 = 0.38;

/// How lit each part of the shell stands (0..1): usage, people, pilots, then the nav rows.
type Lit = [f32; 4];

fn lit_for(focus: Option<Part>) -> Lit {
    let part = |p: Part| if focus.is_none_or(|f| f == p) { 1.0 } else { DIM };
    [part(Part::Usage), part(Part::People), part(Part::Pilots), if focus.is_some() { DIM } else { 1.0 }]
}

fn blend(from: Lit, to: Lit, p: f32) -> Lit {
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * p)
}

thread_local! {
    /// The focus the parts are lit for, the levels they left from, and when they set out (a first draw starts at rest).
    static LIT: std::cell::RefCell<Option<(Option<Part>, Lit, Transition)>> = const { std::cell::RefCell::new(None) };
}

/// The parts' brightness now. A new step's focus eases the dim in and out on [`ENTER`], from wherever the last one
/// stood (an interrupted fade never jumps); it used to snap, so the shell flashed at every answer.
fn lit_now(focus: Option<Part>, window: &mut Window, cx: &App) -> Lit {
    LIT.with(|l| {
        let mut l = l.borrow_mut();
        let to = lit_for(focus);
        let (at, from, tr) = l.get_or_insert((focus, to, Transition::done(ENTER)));
        if *at != focus {
            *from = blend(*from, lit_for(*at), tr.progress());
            *at = focus;
            *tr = Transition::start(ENTER);
        }
        blend(*from, to, tr.tick(window, cx))
    })
}

thread_local! {
    /// When each piece of the first-run shell first drew, so it fades and rises in once ([`ENTER`]).
    static ARRIVED: std::cell::RefCell<std::collections::HashMap<String, Transition>> = std::cell::RefCell::new(std::collections::HashMap::new());
    /// The skeletons' sweep: one band down the shell each time the step's focus changes, then rest.
    static SWEEP_FROM: std::cell::RefCell<(String, Transition)> = std::cell::RefCell::new((String::new(), Transition::done(SWEEP)));
}

/// The bones' one sweep: linear, as the work-line shimmer is.
const SWEEP: Ease = nova_kit::motion::SWEEP_EASE;


/// Starts a sweep when `key` (the focus) changes.
fn sweep_on(key: String) {
    SWEEP_FROM.with(|s| {
        let mut s = s.borrow_mut();
        if s.0 != key {
            *s = (key, Transition::start(SWEEP));
        }
    });
}

/// `el` fading and rising into its place the first time `key` draws (opacity only under reduce motion).
pub fn arriving(el: gpui::Div, key: &str, window: &mut Window, cx: &App) -> gpui::Div {
    let (o, rise) = arrived(key, window, cx);
    el.relative().top(u(rise)).opacity(o)
}

/// Where `key`'s arrival stands now: its opacity and how far it still sits below its place.
fn arrived(key: &str, window: &mut Window, cx: &App) -> (f32, f32) {
    let tr = ARRIVED.with(|a| {
        *a.borrow_mut().entry(key.to_string()).or_insert_with(|| {
            FRESH.with(|f| {
                if let Some(f) = f.borrow_mut().as_mut() {
                    f.push(key.to_string());
                }
            });
            Transition::start(ENTER)
        })
    });
    enter(tr.tick(window, cx), cx.reduce_motion())
}

thread_local! {
    /// While a step's card builds ([`hold_new`]): the keys that arrived in it for the first time.
    static FRESH: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
}

/// Starts collecting the keys that arrive for the first time, for the card they draw in ([`arriving_card`]).
pub fn hold_new() {
    FRESH.with(|f| *f.borrow_mut() = Some(Vec::new()));
}

/// The keys that arrived for the first time since [`hold_new`], and stops collecting.
pub fn take_new() -> Vec<String> {
    FRESH.with(|f| f.borrow_mut().take()).unwrap_or_default()
}

/// A step's card arriving with the rows in it (`fresh`, from [`take_new`]). The motion reference: one fade for what is
/// new. A card that arrives now carries its first rows in its own fade, so they do not fade a second time inside it;
/// a row that arrives in a card already there fades on its own.
pub fn arriving_card(el: gpui::Div, key: &str, fresh: Vec<String>, window: &mut Window, cx: &App) -> gpui::Div {
    settle_with(key, fresh);
    arriving(el, key, window, cx)
}

/// When `card` has not drawn yet, its `fresh` rows are marked arrived: the card's fade is theirs.
fn settle_with(card: &str, fresh: Vec<String>) {
    ARRIVED.with(|a| {
        let mut a = a.borrow_mut();
        if !a.contains_key(card) {
            for k in fresh {
                a.insert(k, Transition::done(ENTER));
            }
        }
    });
}

#[cfg(test)]
fn arrival(key: &str, window: &mut Window, cx: &App) -> f32 {
    arrived(key, window, cx).0
}

#[cfg(test)]
fn arrival_card(key: &str, fresh: Vec<String>, window: &mut Window, cx: &App) -> f32 {
    settle_with(key, fresh);
    arrived(key, window, cx).0
}

/// A skeleton bone: a soft filled block standing in for something not chosen yet, `w` wide (None: the row's width),
/// lit as the sweep's band passes `at` (0 at the shell's top, 1 at its foot). Still under reduce motion.
pub fn bone(w: Option<f32>, h: f32, at: f32, window: &mut Window, cx: &App) -> gpui::Div {
    let t = cx.theme();
    let base = nova_kit::controls::mix(t.hover, t.text1, 0.05);
    let d = div().flex_shrink(1.).min_w_0().h(u(h)).rounded(u(h.min(LINE_R * 2.) / 2. + 1.));
    let d = match w {
        Some(w) => d.w(u(w)),
        None => d.w_full(),
    };
    let p = SWEEP_FROM.with(|s| s.borrow().1).tick(window, cx);
    if p >= 1.0 {
        return d.bg(base);
    }
    let phase = nova_kit::motion::shimmer_phase(nova_kit::motion::SHIMMER.mul_f32(p));
    d.bg(nova_kit::controls::mix(base, t.text1, 0.08 * nova_kit::motion::shimmer_weight(at, phase)))
}

/// A round bone, for a face or a mark not chosen yet.
fn knuckle(size: f32, at: f32, window: &mut Window, cx: &App) -> gpui::Div {
    bone(Some(size), size, at, window, cx).flex_none().rounded_full()
}

/// The first run's right half, where you see your app being built: the app's
/// shell floating `pad` in from the edges of the brand's sky plate (BRAND 12: day in light, night in dark), every part a hairline skeleton until its answer fills it, and `pane` (what the step on
/// screen sets up) in the main area over the composer's skeleton.
pub fn company(c: &Company, pane: Option<(String, gpui::AnyElement, Vec<String>)>, pad: f32, window: &mut Window, cx: &mut App) -> gpui::Div {
    let t = cx.theme().clone();
    sweep_on(format!("{:?}", c.focus));
    let lit = lit_now(c.focus, window, cx);
    let row = || div().flex_none().h(u(ROW_H)).px(u(sp_4)).flex().items_center().gap(u(sp_4)).overflow_hidden();
    let name = |s: SharedString| div().flex_1().min_w_0().overflow_hidden().child(label(s, Role::BODY, t.text1).whitespace_nowrap().text_ellipsis());
    let slot = |el: gpui::AnyElement| div().flex_none().size(u(AVATAR)).flex().items_center().justify_center().child(el);
    let head_row = row().child(app_icon(t.mode == nova_kit::theme::Mode::Dark, AVATAR, "company-app-icon")).child(match &c.name {
        Some(n) => arriving(name(n.clone()), "company-name", window, cx).debug_selector(|| "company-name".into()),
        None => bone(Some(SKETCH_WORKSPACE), LINE_H, 0.02, window, cx),
    });
    let mut nav = div().flex().flex_col().opacity(lit[3]);
    for (glyph, word) in NAV {
        nav = nav.child(row().child(slot(icon(glyph, NAV_ICON, t.text2).into_any_element())).child(label(word, Role::BODY, t.text2)));
    }
    let mut pilots = div().flex().flex_col().opacity(lit[2]).child(section("Pilots", &t));
    for (i, (m, n, _)) in c.pilots.iter().enumerate() {
        let (sel, mark_sel) = (format!("company-pilot:{n}"), format!("company-pilot-mark:{n}"));
        let open = c.head.as_ref().is_some_and(|h| &h.1 == n) && i == c.pilots.len() - 1;
        let r = row().debug_selector(move || sel.clone()).rounded(u(radius::ROW)).when(open, |d| d.bg(t.text1.opacity(SELECTED))).child(div().debug_selector(move || mark_sel.clone()).child(mark(*m, AVATAR, &t))).child(name(n.clone()));
        pilots = pilots.child(arriving(r, &format!("company-pilot-{n}"), window, cx));
    }
    if c.own {
        let r = row().debug_selector(|| "company-pilot-own".into()).child(slot(icon("plus", NAV_ICON, t.text2).into_any_element())).child(label("Your own Pilot", Role::BODY, t.text2));
        pilots = pilots.child(arriving(r, "company-pilot-own", window, cx));
    } else if c.pilots.is_empty() {
        pilots = pilots.child(row().debug_selector(|| "company-pilot-waiting".into()).child(knuckle(AVATAR, 0.3, window, cx)).child(bone(Some(SKETCH_DIRECT), LINE_H, 0.3, window, cx)));
    }
    let mut people = div().flex().flex_col().opacity(lit[1]).child(section("People", &t));
    people = match &c.people {
        Some((names, team)) => {
            for (n, initials) in names {
                let (sel, face) = (format!("company-you:{n}"), format!("company-you-face:{initials}"));
                let you = row()
                    .debug_selector(move || sel.clone())
                    .child(div().debug_selector(move || face.clone()).child(nova_kit::controls::avatar(initials.to_string(), AVATAR, crate::people::fill(crate::people::ME))))
                    .child(name(n.clone()));
                people = people.child(arriving(you, "company-you", window, cx));
            }
            let add_sel = if *team { "company-add-person" } else { "company-add-friend" };
            let add = row().debug_selector(move || add_sel.into()).child(slot(icon("plus", NAV_ICON, t.text3).into_any_element())).child(label(if *team { "Add a person" } else { "Add a friend" }, Role::BODY, t.text3));
            people = people.child(arriving(add, if *team { "company-add-person" } else { "company-add-friend" }, window, cx));
            if *team {
                let general = row().child(slot(icon("hashtag", NAV_ICON, t.text2).into_any_element())).child(label("general", Role::BODY, t.text1));
                people = people.child(section("Channels", &t)).child(arriving(general, "company-general", window, cx));
            }
            people
        }
        None => people.child(row().child(knuckle(AVATAR, 0.45, window, cx)).child(bone(Some(SKETCH_DEVICE), LINE_H, 0.45, window, cx))),
    };
    // The usage corner: each plan as it is added, its limit a bone until the first run reports one.
    let corner = if c.plans.is_empty() {
        div().flex().items_center().gap(u(sp_4)).child(knuckle(BRAND, 0.92, window, cx)).child(bone(Some(SKETCH_ACCOUNT), LINE_H, 0.92, window, cx))
    } else {
        let mut d = div().flex().flex_col().gap(u(sp_4));
        for (n, line) in &c.plans {
            let key: String = n.split_whitespace().next().unwrap_or_default().to_lowercase();
            let signed = line.as_ref() == "Signed in";
            let sel = if signed { format!("first-preview-provider-{key}") } else { format!("first-preview-provider-unsigned-{key}") };
            let meter_sel = format!("first-preview-meter-{key}");
            let mark = nova_kit::logos::logo(n, BRAND, &t).map(|l| l.into_any_element()).unwrap_or_else(|| knuckle(BRAND, 0.9, window, cx).into_any_element());
            let logo = if signed { mark } else { div().opacity(0.38).child(mark).into_any_element() };
            let plan = div()
                .debug_selector(move || sel.clone())
                .flex()
                .flex_col()
                .gap(u(sp_2))
                .child(div().flex().items_center().gap(u(sp_3)).child(logo).child(div().flex_1().min_w_0().child(label(n.clone(), Role::CONTROL, t.text1).whitespace_nowrap().text_ellipsis().into_any_element())).child(label(line.clone(), Role::META, t.text3).whitespace_nowrap()))
                // A plan not signed in has no usage to show: its bar comes with the sign-in.
                .when(signed, |d| d.child(bone(None, METER_H, 0.95, window, cx).debug_selector(move || meter_sel.clone())));
            d = d.child(arriving(plan, &format!("company-plan-{n}"), window, cx));
        }
        d
    };
    let usage = div().debug_selector(|| "company-usage".into()).opacity(lit[0]).border_t(hair(0.5)).border_color(t.border_card).py(u(sp_6)).px(u(sp_2)).child(corner);
    // GPUI does not clip children to a rounded parent: the sidebar carries the frame's left corners itself.
    let side = div()
        .debug_selector(|| "company-sidebar".into())
        .flex_none()
        .w(u(SIDEBAR_W))
        .h_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded_l(u(FRAME_R))
        .bg(t.sidebar)
        .border_r(hair(0.5))
        .border_color(t.border_card)
        .px(u(sp_3))
        .pt(u(sp_6))
        .child(head_row)
        .child(nav)
        .child(pilots)
        .child(people)
        .child(div().flex_1())
        .child(usage);

    let head = match &c.head {
        Some((m, n, line)) => {
            let sel = format!("company-head:{n}");
            // The chosen autonomy stands where the Pilot's line was, in the one vocabulary, and fades in alone.
            let line = match &c.mode {
                Some(mode) => {
                    let (sel, key) = (format!("company-head-mode:{mode}"), format!("company-head-mode-{mode}"));
                    arriving(div().debug_selector(move || sel.clone()).child(label(mode.clone(), Role::META, t.text2)), &key, window, cx)
                }
                None => div().child(label(line.clone(), Role::META, t.text3)),
            };
            let h = div().debug_selector(move || sel.clone()).flex().items_center().gap(u(sp_3)).child(mark(*m, AVATAR, &t)).child(label(n.clone(), Role::BODY, t.text1)).child(line);
            arriving(h, &format!("company-head-{n}"), window, cx)
        }
        None => div().flex().items_center().gap(u(sp_4)).child(knuckle(AVATAR, 0.05, window, cx)).child(bone(Some(SKETCH_HEAD), LINE_H, 0.05, window, cx)),
    };
    // A step's card hangs from the top of the main pane: rows arriving in it never move the ones already there.
    let hung = pane.is_some();
    let body = match pane {
        Some((key, p, fresh)) => arriving_card(div().debug_selector(|| "company-pane".into()).w_full().max_w(u(PANE_MAX)).child(p), &format!("company-pane-{key}"), fresh, window, cx),
        None => div()
            .debug_selector(|| "company-landing".into())
            .w_full()
            .max_w(u(PANE_MAX))
            .flex()
            .flex_col()
            .gap(u(sp_3))
            .child(bone(None, LINE_H, 0.35, window, cx))
            .child(bone(None, LINE_H, 0.45, window, cx))
            .child(bone(Some(SKETCH_ACCOUNT), LINE_H, 0.55, window, cx)),
    };
    let main = div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .child(div().flex_none().h(u(HEADER_H)).px(u(sp_8)).flex().items_center().border_b(hair(0.5)).border_color(t.border_card).child(head))
        .child(div().flex_1().min_h_0().px(u(sp_8)).flex().justify_center().when(hung, |d| d.items_start().pt(u(sp_8))).when(!hung, |d| d.items_center()).overflow_hidden().child(body))
        .child(div().flex_none().px(u(sp_8)).pb(u(sp_8)).flex().justify_center().child(div().w_full().max_w(u(COMPOSER_W)).h(u(COMPOSER_H)).rounded_full().border(hair(0.5)).border_color(t.border_card)));
    let night = t.mode == nova_kit::theme::Mode::Dark;
    let mut panel = div().debug_selector(|| "company".into()).relative().size_full().overflow_hidden();
    // One texture, drawn once per frame: the plate carries the swirl and its streaks, so nothing is shaded live.
    if let Some(plate) = paint(night) {
        let sel = if night { "first-sky-night" } else { "first-sky-day" };
        panel = panel.child(div().debug_selector(move || sel.into()).absolute().left_0().top_0().size_full().child(img(ImageSource::Render(plate)).size_full().object_fit(ObjectFit::Cover)));
    }
    panel.child(
        div().absolute().left_0().top_0().size_full().p(u(pad)).child(
            div().debug_selector(|| "company-frame".into()).size_full().flex().rounded(u(FRAME_R)).border(hair(0.5)).border_color(t.border_card).bg(t.bg).shadow(t.shadow_composer()).child(side).child(main),
        ),
    )
}

/// The widest the main pane's step card grows.
const PANE_MAX: f32 = 380.0;

/// The first three rows of the app's own sidebar.
const NAV: [(&str, &str); 3] = [("plus", "New chat"), ("home", "Home"), ("bell", "Activity")];
const NAV_ICON: f32 = 16.0;
/// The main pane before a first screen is picked, and the tile its glyph sits on.
const LANDING: (&str, &str) = ("home", "Your first screen opens here");
const LANDING_TILE: f32 = 36.0;
/// The n with eyes in the main pane before a pick.
const LANDING_MARK: f32 = 64.0;
/// A Pilot's shape waiting for the first Pilot.
const WAITING: f32 = 0.45;

// The skeleton's line lengths (CSS px): text nobody chose yet, drawn as blocks of a plausible width.
const SKETCH_WORKSPACE: f32 = 96.0;
const SKETCH_DIRECT: f32 = 64.0;
const SKETCH_DEVICE: f32 = 80.0;
const SKETCH_ACCOUNT: f32 = 72.0;
const SKETCH_PLAN: f32 = 40.0;
const SKETCH_HEAD: f32 = 96.0;

/// A 1 px hairline block standing in for text not chosen yet; under a narrow sidebar it shrinks to the room it has.
fn block(w: f32, h: f32, t: &nova_kit::Theme) -> gpui::Div {
    div().flex_shrink(1.).min_w_0().w(u(w)).h(u(h)).rounded(u(LINE_R)).border(hair(0.5)).border_color(t.border_card)
}

/// A hairline circle standing in for a mark or avatar.
fn dot(size: f32, t: &nova_kit::Theme) -> gpui::Div {
    div().flex_none().size(u(size)).rounded_full().border(hair(0.5)).border_color(t.border_card)
}

/// A sidebar row with nothing chosen: an icon (round for a person or Pilot) and a line the tests can measure.
fn skeleton_row(sel: SharedString, w: f32, round: bool, t: &nova_kit::Theme) -> gpui::Div {
    let icon = if round { dot(AVATAR, t) } else { block(AVATAR, AVATAR, t).flex_none() };
    div().flex_none().h(u(ROW_H)).px(u(sp_4)).flex().items_center().gap(u(sp_4)).child(icon).child(block(w, LINE_H, t).debug_selector(move || sel.to_string()))
}

/// A section label: the app's own words, not the person's data.
fn section(name: &'static str, t: &nova_kit::Theme) -> gpui::Div {
    div().flex_none().h(u(SECTION_H)).mt(u(sp_6)).px(u(sp_4)).flex().items_center().child(label(name, Role::META, t.text3))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn enter_fades_and_rises_and_reduce_motion_only_fades() {
        let (o0, r0) = enter(0.0, false);
        assert_eq!(o0, 0.0);
        assert!((4.0..=8.0).contains(&r0), "it starts 4 to 8 px below its place: {r0}");
        assert_eq!(enter(1.0, false), (1.0, 0.0), "and ends at its place");
        for p in [0.0, 0.1, 0.5, 0.9, 1.0] {
            let (o, r) = enter(p, true);
            assert_eq!(r, 0.0, "reduce motion at {p}: no translation");
            assert_eq!(o, enter(p, false).0, "the same fade");
        }
        assert!(ENTER.curve.apply(0.2) > 0.5, "ease-out: most of the way early");
        assert!(ENTER.dur >= Duration::from_millis(150) && ENTER.dur <= Duration::from_millis(200));
        assert!(MORPH.dur <= Duration::from_millis(200), "a panel move: at most 200 ms");
    }

    #[test]
    fn a_settled_preview_does_not_move() {
        use nova_kit::motion::set_virtual_now;
        let t0 = std::time::Instant::now();
        set_virtual_now(Some(t0));
        let mut p = Preview::default();
        assert!(!p.moving(), "nothing chosen, nothing moves");
        p.provider(Some(1));
        p.devices(false);
        p.pilot("Pilot".into(), "Anthropic".into());
        assert!(p.moving(), "control: a fresh choice is moving");
        set_virtual_now(Some(t0 + Duration::from_millis(400)));
        assert!(!p.moving(), "settled: nothing moves");
        p.provider(Some(1));
        assert!(!p.moving(), "the same pick again starts nothing");
        set_virtual_now(None);
    }

    struct Probe(Option<Part>, std::rc::Rc<std::cell::Cell<Lit>>);
    impl gpui::Render for Probe {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            self.1.set(lit_now(self.0, window, cx));
            div()
        }
    }

    /// The side-by-side's motion was not fluid: the parts a step is not about dimmed
    /// the instant its answer landed. They ease on the enter token, from where they stood, and a first draw starts at rest.
    #[gpui::test]
    fn the_shell_eases_its_dim_instead_of_snapping_it(cx: &mut gpui::TestAppContext) {
        use nova_kit::motion::set_virtual_now;
        LIT.with(|l| *l.borrow_mut() = None);
        cx.update(nova_kit::theme::init);
        let t0 = std::time::Instant::now();
        set_virtual_now(Some(t0));
        let seen = std::rc::Rc::new(std::cell::Cell::new([0.0; 4]));
        let (probe, vcx) = cx.add_window_view(|_, _| Probe(Some(Part::Usage), seen.clone()));
        let frame = |vcx: &mut gpui::VisualTestContext, ms: u64| {
            set_virtual_now(Some(t0 + Duration::from_millis(ms)));
            vcx.update(|w, cx| w.draw(cx).clear(cx));
        };
        frame(vcx, 0);
        assert_eq!(seen.get(), lit_for(Some(Part::Usage)), "the first draw is at rest, nothing fades in");
        probe.update(vcx, |p, cx| {
            p.0 = Some(Part::People);
            cx.notify();
        });
        frame(vcx, 10);
        let (start, mid) = (seen.get(), {
            frame(vcx, 10 + ENTER.dur.as_millis() as u64 / 3);
            seen.get()
        });
        assert!(start[0] > mid[0] && mid[0] > DIM, "usage dims gradually, not at once: {start:?} then {mid:?}");
        assert!(mid[1] > DIM && mid[1] < 1.0, "people lights gradually: {mid:?}");
        probe.update(vcx, |p, cx| {
            p.0 = Some(Part::Pilots);
            cx.notify();
        });
        frame(vcx, 10 + ENTER.dur.as_millis() as u64 / 3 + 1);
        assert!((seen.get()[0] - mid[0]).abs() < 0.05, "a fade cut short carries on from where it was, no jump: {:?} from {mid:?}", seen.get());
        frame(vcx, 2000);
        assert_eq!(seen.get(), lit_for(Some(Part::Pilots)), "and rests lit for the new focus");
        set_virtual_now(None);
    }

    struct Arrivals(Vec<&'static str>, Option<&'static str>, std::rc::Rc<std::cell::RefCell<Vec<f32>>>);
    impl gpui::Render for Arrivals {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            hold_new();
            let mut seen: Vec<f32> = self.0.iter().map(|k| arrival(k, window, cx)).collect();
            let fresh = take_new();
            if let Some(card) = self.1 {
                seen.push(arrival_card(card, fresh, window, cx));
            }
            *self.2.borrow_mut() = seen;
            div()
        }
    }

    /// The motion reference: one fade for what is new. A step's card faded in, and the rows already in it faded again
    /// inside it, so the two fades multiplied and the card came in late and dim. The card fades once and its first
    /// rows ride with it; a row added later to a card already there fades on its own.
    #[gpui::test]
    fn a_new_card_fades_once_and_its_rows_ride_with_it(cx: &mut gpui::TestAppContext) {
        use nova_kit::motion::set_virtual_now;
        ARRIVED.with(|a| a.borrow_mut().clear());
        cx.update(nova_kit::theme::init);
        let t0 = std::time::Instant::now();
        set_virtual_now(Some(t0));
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let (probe, vcx) = cx.add_window_view(|_, _| Arrivals(vec!["row-a"], Some("card-1"), seen.clone()));
        let frame = |vcx: &mut gpui::VisualTestContext, ms: u64| {
            set_virtual_now(Some(t0 + Duration::from_millis(ms)));
            vcx.update(|w, cx| w.draw(cx).clear(cx));
        };
        frame(vcx, 0);
        frame(vcx, ENTER.dur.as_millis() as u64 / 3);
        let mid = seen.borrow().clone();
        assert!(mid[1] < 1.0, "control: the new card is fading in: {mid:?}");
        assert_eq!(mid[0], 1.0, "its first row rides with it, no second fade: {mid:?}");
        frame(vcx, 2000);
        probe.update(vcx, |p, cx| {
            p.0 = vec!["row-a", "row-b"];
            cx.notify();
        });
        frame(vcx, 2001);
        frame(vcx, 2001 + ENTER.dur.as_millis() as u64 / 3);
        let late = seen.borrow().clone();
        assert!(late[1] < 1.0, "a row added to a card already there fades on its own: {late:?}");
        assert_eq!((late[0], late[2]), (1.0, 1.0), "nothing else moves: {late:?}");
        set_virtual_now(None);
    }

    #[test]
    fn the_mark_letters_read_on_their_ground() {
        let fills = |b: &[u8]| String::from_utf8_lossy(b).to_lowercase();
        let day = fills(mark_svg(false));
        let night = fills(mark_svg(true));
        assert!(day.contains("#141414"), "control: ink letters on paper");
        assert!(!night.contains("#141414"), "no ink letters on night: they vanish");
        assert!(night.contains("#f5f5f5"), "paper letters on night, as the night wordmark");
        assert_eq!(day.matches("#7cc4ff").count(), night.matches("#7cc4ff").count(), "the same sky eyes");
    }

    #[test]
    fn the_app_icon_is_the_dock_icon() {
        // One picture everywhere: the preview's icon is the bytes the Dock's 32 px at 2x frame is made of
        // (site/scripts/make-icon.mjs writes both), and it decodes.
        let book = |m: &str| std::fs::read(format!("{}/../../docs/brand/nova/app-icon/nova-icon-{m}-macos-64.png", env!("CARGO_MANIFEST_DIR"))).unwrap();
        assert_eq!(ICON_DAY_PNG, book("day").as_slice(), "day");
        assert_eq!(ICON_NIGHT_PNG, book("night").as_slice(), "night");
        assert_ne!(ICON_DAY_PNG, ICON_NIGHT_PNG, "control: the two modes are different pictures");
        for png in [ICON_DAY_PNG, ICON_NIGHT_PNG] {
            assert!(decode(png).is_some(), "the icon decodes");
        }
    }

    #[test]
    fn logo_rasterizes_at_display_size_not_full_viewbox() {
        assert_eq!(logo_raster_px(18.0, 2.0), 72);
        assert_eq!(logo_raster_px(64.0, 2.0), 256);
        assert_eq!(logo_raster_px(400.0, 2.0), 512);
    }
}
