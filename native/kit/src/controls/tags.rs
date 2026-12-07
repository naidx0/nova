//! Chips, pill tags, avatars, dots, key caps and the shimmer label.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, ClickEvent, Div, ElementId, FontWeight, HighlightStyle, Hsla, InteractiveElement, IntoElement,
    ParentElement, RenderOnce, SharedString, StatefulInteractiveElement, Styled, StyledImage, StyledText, Window,
};

use super::focus::KeyRing;
use super::hover::{fade_listener, hover_mix, hover_state, mix, on_press, press_state, pressed};
use super::OnClick;
use crate::icons::icon;
use crate::motion::{self, shimmer_at};
use crate::theme::{ActiveTheme, Theme};
use crate::typeface::{label, mono, styled, Role};
use crate::units::{radius, sp_2, sp_3, sp_4, u};

/// COMPONENTS E "Chip": 30 tall (001 draws 28), radius 6.5, 0.5 px outline, label 13/500 text-1,
/// optional leading icon 14 text-2 and count 12 text-3. Selected = 1 px text-1 outline.
#[derive(IntoElement)]
pub struct Chip {
    id: ElementId,
    text: SharedString,
    icon: Option<&'static str>,
    count: Option<SharedString>,
    selected: bool,
    height: f32,
    on_click: Option<OnClick>,
}

pub fn chip(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Chip {
    Chip { id: id.into(), text: text.into(), icon: None, count: None, selected: false, height: 30.0, on_click: None }
}

impl Chip {
    pub fn icon(mut self, name: &'static str) -> Self {
        self.icon = Some(name);
        self
    }
    pub fn count(mut self, c: impl Into<SharedString>) -> Self {
        self.count = Some(c.into());
        self
    }
    pub fn selected(mut self, on: bool) -> Self {
        self.selected = on;
        self
    }
    pub fn height(mut self, h: f32) -> Self {
        self.height = h;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Chip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.theme().clone();
        let live = self.on_click.is_some();
        let hs = hover_state(self.id.clone(), window, cx);
        let h = if live { hover_mix(&hs, window, cx) } else { 0.0 };
        // The press lands the frame the button goes down and eases out (round 2); the click still lands on release.
        let ps = press_state(self.id.clone(), window, cx);
        let p = if live { hover_mix(&ps, window, cx) } else { 0.0 };
        let press_sel = format!("{}-pressed", self.id);
        let (bw, bc) = if self.selected { (1.0, t.border_strong) } else { (0.5, t.border_control) };
        let ring = live.then(|| KeyRing::new(&self.id, None, window, cx));
        let pill = self.height / 2.0;
        div()
            .id(self.id)
            .flex_none()
            .h(u(self.height))
            .px(u(12.))
            .gap(u(6.))
            .flex()
            .items_center()
            // Chips are pills, like the buttons.
            .rounded_full()
            .bg(pressed(mix(t.bg, t.hover, h), t.hover, p))
            .border(u(bw))
            .border_color(bc)
            .when(live, |d| on_press(d.cursor_pointer().on_hover(fade_listener(hs)), &ps))
            .when(p > 0.0, move |d| d.debug_selector(move || press_sel))
            .when_some(ring, |d, r| r.on(d, pill, u(bw), &t))
            .when_some(self.on_click, |d, f| d.on_click(move |e, w, cx| f(e, w, cx)))
            .children(self.icon.map(|n| icon(n, 14., t.text2)))
            .child(label(self.text, Role::CONTROL, t.text1))
            .children(self.count.map(|c| label(c, Role::META, t.text3)))
    }
}

/// COMPONENTS E "Pill tag": 22 tall (001 draws 19.5), radius 5, grey fill, label 12 text-2,
/// optional leading icon 10.
pub fn pill_tag(text: impl Into<SharedString>, leading: Option<&'static str>, cx: &App) -> Div {
    let t = cx.theme();
    div()
        .flex_none()
        .h(u(22.))
        .px(u(sp_4))
        .gap(u(sp_3))
        .flex()
        .items_center()
        .rounded(u(radius::PILL_TAG))
        .bg(t.pill)
        .children(leading.map(|n| icon(n, 12., t.text2)))
        .child(label(text, Role::META, t.text2))
}

/// The most faces a [`face_stack`] shows.
pub const STACK_MAX: usize = 3;

const STACK_RING: f32 = 1.5;
/// A stacked face's share of the stack's side, its ring included.
const STACK_SHARE: f32 = 0.62;

/// The side of one face in a stack `side` across, its ring included.
pub fn stack_face(side: f32) -> f32 {
    (side * STACK_SHARE).round()
}

/// A group's face (stacked, capped at three): up to
/// [`STACK_MAX`] member faces read as one inside the `side` square a single face would take (a Pilot's list face), one
/// behind at the top and two in front overlapping below it (two: one behind at the top left, one in front at the
/// bottom right). Each face sits in a `ring` of the ground under it, so the one in front cuts cleanly over the one
/// behind; build each face at `stack_face(side) - 3` across. Faces past three are not drawn.
pub fn face_stack(faces: impl IntoIterator<Item = AnyElement>, side: f32, ring: Hsla) -> Div {
    let faces: Vec<AnyElement> = faces.into_iter().take(STACK_MAX).collect();
    let (w, h) = (side, side);
    let d = stack_face(side);
    let spots: &[(f32, f32)] = match faces.len() {
        0 => &[],
        1 => &[(0.5, 0.5)],
        2 => &[(0.0, 0.0), (1.0, 1.0)],
        _ => &[(0.5, 0.0), (0.0, 1.0), (1.0, 1.0)],
    };
    let mut stack = div().relative().flex_none().w(u(w)).h(u(h));
    for (i, (f, (x, y))) in faces.into_iter().zip(spots.iter().copied()).enumerate() {
        stack = stack.child(
            div()
                .debug_selector(move || format!("face-stack-{i}"))
                .absolute()
                .left(u(x * (w - d)))
                .top(u(y * (h - d)))
                .p(u(STACK_RING))
                .rounded_full()
                .bg(ring)
                .child(f),
        );
    }
    stack
}

/// A person or workspace avatar: a circle with initials at the shared avatar share of the disc (`marks::avatar`: two
/// letters 38 %, one 46 %), optically centred like `marks::person`, in the Pilots' dark eye ink on a person's bright
/// colour and white on any other fill (`marks::initials_ink`); a person's real photo ([`Avatar::photo`]) wins over the
/// disc. A near-black fill carries the theme's `avatar_ring` as a 1 px inset hairline, so it does not sink into the
/// dark ground.
pub fn avatar(initials: impl Into<SharedString>, size: f32, fill: u32) -> Avatar {
    Avatar { initials: initials.into(), size, fill, photo: None }
}

#[derive(IntoElement)]
pub struct Avatar {
    initials: SharedString,
    size: f32,
    fill: u32,
    photo: Option<gpui::ImageSource>,
}

/// What an [`Avatar`] draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AvatarFace {
    /// The person's own photo, cropped to the disc.
    Photo,
    /// The initials in `ink` on the `fill` disc.
    Initials { fill: u32, ink: u32 },
}

impl Avatar {
    /// The person's real photo: it wins over the initials disc, cropped to the same circle.
    pub fn photo(mut self, photo: impl Into<Option<gpui::ImageSource>>) -> Self {
        self.photo = photo.into();
        self
    }
    /// What this avatar draws: the photo when the person has one (yours, on a fill marked yours: `marks::own`), else the
    /// initials on the fill (on yours, the colour you picked).
    pub fn face(&self) -> AvatarFace {
        match self.shown_photo() {
            Some(_) => AvatarFace::Photo,
            None => {
                let fill = crate::marks::own::drawn(self.fill);
                AvatarFace::Initials { fill, ink: crate::marks::initials_ink(fill) }
            }
        }
    }
    fn shown_photo(&self) -> Option<gpui::ImageSource> {
        self.photo.clone().or_else(|| crate::marks::own::photo_for(self.fill))
    }
    /// A fill dark enough to vanish on the dark ground: every channel under 0x40.
    pub fn near_black(&self) -> bool {
        let fill = crate::marks::own::drawn(self.fill);
        [16, 8, 0].iter().all(|s| (fill >> s) & 0xff < 0x40)
    }
    pub fn build(self, t: &Theme) -> Div {
        if let Some(photo) = self.shown_photo() {
            // The image's own radii clip it: a rounded parent does not.
            return div().flex_none().size(u(self.size)).rounded_full().overflow_hidden().child(gpui::img(photo).size_full().rounded_full().object_fit(gpui::ObjectFit::Cover));
        }
        let fill = crate::marks::own::drawn(self.fill);
        let ink = crate::marks::initials_ink(fill);
        let font = crate::marks::Avatar { initials: self.initials.to_string(), swatch: 0 }.font_px(self.size);
        let ring = (self.near_black() && t.avatar_ring.a > 0.0).then_some(t.avatar_ring);
        div()
            .flex_none()
            .size(u(self.size))
            .rounded_full()
            .bg(gpui::rgb(fill))
            .when_some(ring, |d, c| d.border(crate::units::hair(1.0)).border_color(c))
            .flex()
            .items_center()
            .justify_center()
            .text_color(gpui::rgb(ink))
            .text_size(u(font))
            .line_height(u(font.ceil()))
            .font_weight(FontWeight(crate::marks::avatar::INITIALS_WEIGHT as f32))
            .child(self.initials)
    }
}

impl RenderOnce for Avatar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.theme())
    }
}

/// COMPONENTS C "File type badge": a 1 px outline and a caps label 9.5/600 in the type colour,
/// about 26 x 16, radius 3. The reference draws PDF red and PNG blue; the app keeps red for
/// errors and blue for primary actions, so PDF takes the warm Reviewer tone, PNG the Shipper purple and
/// CSV the ok green; anything else is text-2.
pub fn file_badge(kind: impl Into<SharedString>, cx: &App) -> Div {
    let t = cx.theme();
    let kind: SharedString = kind.into();
    let color = match kind.as_ref() {
        "PDF" => t.iris,
        "PNG" | "JPG" | "JPEG" | "GIF" | "WEBP" => t.atlas,
        "CSV" | "XLSX" => t.ok,
        _ => t.text2,
    };
    div()
        .flex_none()
        .h(u(16.))
        .min_w(u(26.))
        .px(u(sp_2))
        .flex()
        .items_center()
        .justify_center()
        .rounded(u(3.))
        .border(u(1.))
        .border_color(color)
        .child(label(kind, Role { size: 12.0, weight: FontWeight::SEMIBOLD, mono: false }, color))
}

/// A pill tag led by a status dot instead of a glyph ("Working" green, "Recording" red): the same 22 tall grey
/// pill as [`pill_tag`], its dot 6.
pub fn pill_dot(text: impl Into<SharedString>, color: Hsla, cx: &App) -> Div {
    let t = cx.theme();
    div()
        .flex_none()
        .h(u(PILL_DOT_H))
        .px(u(sp_4))
        .gap(u(sp_3))
        .flex()
        .items_center()
        .rounded(u(radius::PILL_TAG))
        .bg(t.pill)
        .child(dot(PILL_DOT, color))
        .child(label(text, Role::META, t.text2))
}

/// [`pill_dot`]'s height, as [`pill_tag`]'s.
pub const PILL_DOT_H: f32 = 22.0;
/// [`pill_dot`]'s dot.
pub const PILL_DOT: f32 = 6.0;

/// A status dot (presence 6, unread 6).
pub fn dot(size: f32, color: Hsla) -> Div {
    div().flex_none().size(u(size)).rounded_full().bg(color)
}

/// The signal (Good Company BRAND 2): a small dot in the signal colour, 14 across with its slot. Only for a sidebar
/// row or the digest, always beside the words that say what is needed.
pub fn signal_dot(color: Hsla) -> Div {
    // Bright blue dots were too loud, so the dot is fainter: the halo is gone and the dot is 6, Reason's small unread
    // light; the 14 slot keeps rows' marks aligned.
    div().flex_none().size(u(14.)).flex().items_center().justify_center().child(dot(SIGNAL_DOT, color))
}

/// The signal dot's own size (was 8 in a 14 halo).
pub const SIGNAL_DOT: f32 = 6.0;

/// COMPONENTS E "Kbd keys": a 0.5 px hairline box about 20 tall, radius 4, mono 12 text-3.
pub fn kbd(key: impl Into<SharedString>, cx: &App) -> Div {
    let t = cx.theme();
    div()
        .flex_none()
        .h(u(20.))
        .min_w(u(20.))
        .px(u(sp_3))
        .flex()
        .items_center()
        .justify_center()
        .rounded(u(4.))
        .border(crate::units::hair(0.5))
        .border_color(t.border_card)
        .child(mono(key, 12., t.text3))
}

/// Text with the running shimmer: a lighter band sweeps across `base` text while `running`
/// (`motion::SHIMMER`), and stops the moment it is not. With reduced
/// motion the text stays `base`. Inside a cached view's stage the caller gets the text drawn
/// invisible and the shimmer draws over it on the stage (`motion::stand_in`).
pub fn shimmer_text(text: impl Into<SharedString>, role: Role, base: Hsla, bright: Hsla, running: bool, window: &mut Window, cx: &App) -> Div {
    shimmer_swept(text, role, base, bright, running, None, window, cx)
}

/// [`shimmer_text`] whose first `word` letters are sweeping in on `sweep`
/// ([`crate::motion::present::relabeled`]): each letter's ink comes up on [`crate::motion::present::sweep_alpha`] under
/// the shimmer. `None`: the text whole. Inside a cached view's stage the sweep draws on the stage with the shimmer, so
/// its frames redraw the words alone and not the view around them.
#[allow(clippy::too_many_arguments)]
pub fn shimmer_swept(text: impl Into<SharedString>, role: Role, base: Hsla, bright: Hsla, running: bool, sweep: Option<(motion::Transition, usize)>, window: &mut Window, cx: &App) -> Div {
    let text: SharedString = text.into();
    let d = styled(role, base);
    if let Some((tr, word)) = sweep.filter(|_| !cx.reduce_motion()) {
        if motion::staging() {
            let stand_in = styled(role, gpui::transparent_black()).child(StyledText::new(text.clone()));
            return motion::stand_in(stand_in, move |size, window, _| {
                let d = styled(role, base);
                let d = match size {
                    Some(s) => d.w(s.width).h(s.height),
                    None => d,
                };
                swept(d, text.clone(), base, bright, running, tr, word, window).into_any_element()
            });
        }
        return swept(d, text, base, bright, running, tr, word, window);
    }
    if !running || cx.reduce_motion() {
        return d.child(text);
    }
    // The band moves on every display frame while the text is on screen, and asks for none while scrolled out of view.
    let _ = window;
    if motion::staging() {
        let stand_in = styled(role, gpui::transparent_black()).child(StyledText::new(text.clone()));
        return motion::stand_in(stand_in, move |size, _, _| {
            let d = styled(role, base);
            let d = match size {
                Some(s) => d.w(s.width).h(s.height),
                None => d,
            };
            shimmering(d, text.clone(), base, bright).into_any_element()
        });
    }
    shimmering(d, text, base, bright)
}

/// The words with their first `word` letters `tr`'s way in, under the shimmer while `running`; asks for the next frame
/// of the view drawing them while the sweep moves, none once it rests.
#[allow(clippy::too_many_arguments)]
fn swept(d: Div, text: SharedString, base: Hsla, bright: Hsla, running: bool, tr: motion::Transition, word: usize, window: &mut Window) -> Div {
    if tr.active() {
        window.request_animation_frame();
    }
    let p = tr.progress().clamp(0.0, 1.0);
    let since = motion::now().saturating_duration_since(*SHIMMER_EPOCH);
    let n = text.chars().count();
    let runs: Vec<_> = text
        .char_indices()
        .enumerate()
        .map(|(i, (at, ch))| {
            let w = if running { shimmer_at(i, n, since) } else { 0.0 };
            let mut c = mix(base, bright, w);
            if i < word {
                c.a *= motion::present::sweep_alpha(i, word, p);
            }
            (at..at + ch.len_utf8(), HighlightStyle { color: Some(c), ..Default::default() })
        })
        .collect();
    let d = d.child(StyledText::new(text).with_highlights(runs));
    if running {
        d.child(motion::fluid_probe())
    } else {
        d
    }
}

fn shimmering(d: Div, text: SharedString, base: Hsla, bright: Hsla) -> Div {
    let since = motion::now().saturating_duration_since(*SHIMMER_EPOCH);
    let n = text.chars().count();
    let mut runs = Vec::new();
    for (i, (at, ch)) in text.char_indices().enumerate() {
        let w = shimmer_at(i, n, since);
        if w > 0.02 {
            let c = mix(base, bright, w);
            runs.push((at..at + ch.len_utf8(), HighlightStyle { color: Some(c), ..Default::default() }));
        }
    }
    d.child(StyledText::new(text).with_highlights(runs)).child(motion::fluid_probe())
}

static SHIMMER_EPOCH: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);

#[cfg(test)]
mod avatar_tests {
    use super::{avatar, AvatarFace};
    use crate::marks::palette;

    /// A person's bright fill carries the dark initials; a real photo wins over the disc. The planted control: a
    /// workspace's near-black fill keeps white initials.
    #[test]
    fn a_photo_wins_and_a_persons_colour_carries_dark_initials() {
        let fill = crate::marks::person_fill("u_1", &[]);
        assert_eq!(avatar("PS", 28., fill).face(), AvatarFace::Initials { fill, ink: palette::SHAPE_EYE });
        let photo = gpui::ImageSource::Resource(gpui::Resource::Embedded("people/priya.png".into()));
        assert_eq!(avatar("PS", 28., fill).photo(photo).face(), AvatarFace::Photo, "the photo wins");
        let tile = crate::theme::avatar::MAX;
        assert_eq!(avatar("HB", 28., tile).face(), AvatarFace::Initials { fill: tile, ink: 0xffffff }, "control: white on a workspace fill");
    }
}
