//! Buttons (docs/UI-RULES.md section 4): the ink primary (a `text1` fill, a `bg` label), the outline button (a
//! `border_card` hairline, no fill), ghost; 28 tall in rows, 32 for an area's primary, radius 10, padding 12, leading
//! icon box 12 then 6 to the label, label 13/500.

use std::{cell::Cell, future::Future, pin::Pin, rc::Rc};

use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, hsla, px, Hsla, relative, size, App, Bounds, ClickEvent, ElementId, Entity, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Pixels, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Transformation, Window,
};

use super::hover::{fade_listener, hover_mix, hover_state, mix};
use super::spinner::spinner;
use super::OnClick;
use crate::icons::{icon, open_arrow, OPEN_ARROW, OPEN_GAP};
use crate::motion::{self, ButtonMotion, ButtonPose, ButtonStage};
use crate::theme::{ActiveTheme, Theme};
use crate::typeface::{label, Role};
use crate::units::{hair, radius, u};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    /// The ink primary: a `text1` fill, a `bg` label (never `t.primary` blue). At most one per area.
    Primary,
    /// The outline button: no fill, a 0.5 px `border_card` hairline, text-1 label.
    Secondary,
    /// Secondary with the destructive label colour (624 "Sign out").
    Destructive,
    /// No border: icon and label (113 "Retry").
    Text,
    /// A 28 x 28 hit area with a 16 icon (header search, more).
    Icon,
    /// The 30 px composer send circle with the arrow-up glyph.
    Send,
    /// The card language's quiet action (Reply in thread, Skip, Back, Always allow): the grey pill (BRAND 16, tokens
    /// `button.families.grey`): grey fill, no border, the selected fill on hover.
    Quiet,
    /// The one affirmative decision on a card (an approval's Send, an accept on a sheet): the popover's blue primary
    /// (`t.primary` fill, `on_primary` ink, no border). A row keeps the outline (`in_list`), never this.
    Accent,
}

/// #1029: a labelled button's role sets its shape, height and padding (docs/redesign/BUTTONS.md has the table). It
/// replaces the old rule that made a pill only of an icon-led secondary or a button 36 tall or more. The send circle
/// and the icon button are round whatever the role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonRole {
    /// A frequent action (New ticket, New automation, Join, a row's decision or setting): the small pill. A button
    /// built with no role is this one.
    Frequent,
    /// A pop-up action (a sheet, a dialog, a card footer: Accept, Cancel): 32 tall.
    Popup,
    /// The page's one big action: retired to the pop-up's 32 (UI-RULES section 4).
    Hero,
    /// A big standalone view's own action: 28 tall with a wider padding.
    Standalone,
}

impl ButtonRole {
    pub const fn is_pill(self) -> bool {
        !matches!(self, ButtonRole::Standalone)
    }
    const fn pill_size(self) -> PillSize {
        match self {
            ButtonRole::Popup => PillSize::Medium,
            ButtonRole::Hero => PillSize::Large,
            ButtonRole::Frequent | ButtonRole::Standalone => PillSize::Small,
        }
    }
    pub const fn height(self) -> f32 {
        self.pill_size().height()
    }
    /// The side padding, a step of [`crate::units::sp`].
    pub const fn padding(self) -> f32 {
        match self {
            ButtonRole::Standalone => crate::units::sp_7,
            r => r.pill_size().padding(),
        }
    }
    pub const fn text(self) -> f32 {
        self.pill_size().text()
    }
    /// The corner radius: a full pill at every height (Good Company BRAND 6: buttons are full pills).
    pub fn radius(self, height: f32) -> f32 {
        height / 2.0
    }
}

/// #889 (owner, Nov 12): a button's job picks its fill (docs/redesign/BUTTONS.md has the table).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hierarchy {
    /// A decision on a request (Approve, Decline, Review, Allow, Deny): the small pill in a list row and in a card
    /// footer (#1079); the medium one is for page and dialog actions.
    Decision,
    /// A settings or form action (Save, Connect, Remove, Manage): the small pill.
    Setting,
    /// The one large page-level action: the large pill, primary fill.
    PrimaryLarge,
}

/// Pills sized by place, not by importance (owner, Nov 12: "less is more"; grok-ref.md section 4). Importance is the
/// fill, never the size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PillSize {
    /// Inside a list or settings row (a decision, Create a code, Copy, Remove, Connect): 28 tall, padding 12, 13/500.
    Small,
    /// A page or dialog action, and the kit card footers (`kcard::primary` / `kcard::quiet`): 32 tall
    /// ([`super::card::PILL_H`]), padding 16, 14/500; a main one at least [`LONG_MIN`] wide.
    Medium,
    /// The page's one big action: retired to [`PillSize::Medium`] (UI-RULES section 4: Hero 40 is now 32).
    Large,
}

impl PillSize {
    pub const fn height(self) -> f32 {
        match self {
            // Review 14 (Max, Nov 24 2026, beats BRAND 16's 40 and 32): a button is 32, small 28.
            PillSize::Small => 28.0,
            PillSize::Medium | PillSize::Large => super::card::PILL_H,
        }
    }
    pub const fn padding(self) -> f32 {
        match self {
            PillSize::Small => crate::units::sp_6,
            // Review 14: side padding 20.
            PillSize::Medium | PillSize::Large => crate::units::sp_10,
        }
    }
    pub const fn text(self) -> f32 {
        match self {
            // The small pill sits in dense rows beside a 14 px title: 14, one step under the button's 15.
            PillSize::Small => 14.0,
            PillSize::Medium | PillSize::Large => 15.0,
        }
    }
}

type AsyncFn = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App) -> Pin<Box<dyn Future<Output = bool> + 'static>>>;

/// #1029: the keyboard focus ring of a button, in reference px: a `width` band drawn `offset` outside the button's
/// edge, following its corners (`radius` is the button's own: a full pill, a circle, the quiet box's small radius).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FocusRingShape {
    /// The ring's fill; `None` draws the band alone.
    pub fill: Option<Hsla>,
    pub width: f32,
    pub offset: f32,
    pub radius: f32,
}

#[derive(Clone, Copy)]
pub enum Shot {
    Pressed,
    Hovered,
    Focused,
    Loading,
    Success,
    Error,
}

struct Held {
    m: ButtonMotion,
    focus: gpui::FocusHandle,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

fn poke(h: &Entity<Held>, f: impl FnOnce(&mut ButtonMotion), w: &mut Window, cx: &mut App) {
    h.update(cx, |hd, cx| {
        f(&mut hd.m);
        cx.notify();
    });
    w.refresh();
}

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    kind: ButtonKind,
    label: Option<SharedString>,
    icon: Option<&'static str>,
    icon_size: Option<f32>,
    size: Option<PillSize>,
    long: bool,
    role: Option<ButtonRole>,
    fill: bool,
    shelf: bool,
    disabled: bool,
    on_click: Option<OnClick>,
    async_fn: Option<AsyncFn>,
    shot: Option<Shot>,
    hier: Option<Hierarchy>,
    quiet: bool,
    arrow: bool,
    circle: Option<f32>,
}

/// The long variant's least width: a footer's main pill (T63, then 96 not 160 on Nov 12: "less is more").
/// Review 14 (Max, Nov 24 2026): a button that decides something is 140 wide at least (BRAND 16 had 120).
pub const LONG_MIN: f32 = 140.0;
/// #1029: the quiet text button's clickable box: its 12 px words centred in it, no fill, so the look is the words alone
/// while a near miss still lands (and the focus ring has room).
pub const QUIET_HIT_H: f32 = 24.0;
/// The send circle's default diameter.
pub const SEND_CIRCLE: f32 = 32.0;
/// The debug selector every drawn ink primary carries, so a page sweep can count its filled buttons (one per view).
pub const INK_PRIMARY: &str = "ink-primary";
/// The outline button's line (BRAND 16: no hairline under 1 px on a button).
pub const OUTLINE_W: f32 = 1.0;

impl Button {
    pub fn new(id: impl Into<ElementId>, kind: ButtonKind) -> Self {
        Self { id: id.into(), kind, label: None, icon: None, icon_size: None, size: None, long: false, role: None, fill: false, shelf: false, disabled: false, on_click: None, async_fn: None, shot: None, hier: None, quiet: false, arrow: false, circle: None }
    }
    pub fn primary(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self::new(id, ButtonKind::Primary).label(text)
    }
    pub fn secondary(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self::new(id, ButtonKind::Secondary).label(text)
    }
    /// The kit's secondary pill: round ends whether or not it carries an icon (Home's New Pilot and Manage).
    pub fn secondary_pill(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self::secondary(id, text).pill()
    }
    /// #1029: a frequent action (New ticket, New automation, Join): the small pill.
    pub fn frequent(id: impl Into<ElementId>, text: impl Into<SharedString>, kind: ButtonKind) -> Self {
        Self::new(id, kind).label(text).with_role(ButtonRole::Frequent)
    }
    /// #1029: a pop-up action (a sheet, a dialog, a card footer: Accept, Cancel): the medium pill.
    pub fn popup(id: impl Into<ElementId>, text: impl Into<SharedString>, kind: ButtonKind) -> Self {
        Self::new(id, kind).label(text).with_role(ButtonRole::Popup)
    }
    /// #1029: a big standalone view's own action, the one role that may be square.
    pub fn standalone(id: impl Into<ElementId>, text: impl Into<SharedString>, kind: ButtonKind) -> Self {
        Self::new(id, kind).label(text).with_role(ButtonRole::Standalone)
    }
    /// Sets the role, and with it the shape, height and padding.
    pub fn with_role(mut self, role: ButtonRole) -> Self {
        self.role = Some(role);
        self.size = role.is_pill().then(|| role.pill_size());
        self
    }
    /// The role this button draws as; a button built with no role is a frequent action.
    pub fn role(&self) -> ButtonRole {
        self.role.unwrap_or(ButtonRole::Frequent)
    }
    /// A decision on a request (Approve, Allow, Decline): the 28 button. The card's main one is the popover's blue
    /// primary; the rest and every decision inside a list row keep the outline (UI-RULES 3/4: a row holds no fill).
    /// `main` keeps its place (rightmost) and its long width at 32.
    pub fn decision(id: impl Into<ElementId>, text: impl Into<SharedString>, main: bool) -> Self {
        // Owner, Nov 17 (round 0 raters, all three; xai-ref/01-bot-thread-approval.jpg "Send it"): the main decision is
        // the ink pill, as the composer's send is, not the accent blue; dimmed it stays a readable grey.
        let kind = if main { ButtonKind::Primary } else { ButtonKind::Quiet };
        // BRAND 10 and review 14: Approve and Decline are full-length pills, 32 by 140 at least, both of them.
        let b = Self::new(id, kind).label(text).size(PillSize::Medium);
        Self { long: true, hier: Some(Hierarchy::Decision), ..b }
    }
    /// A decision inside a list row (#890): the small pill, hugging its label. A row holds no fill, so a main decision
    /// in one draws the outline like the rest.
    pub fn in_list(mut self) -> Self {
        if self.kind == ButtonKind::Accent || (self.kind == ButtonKind::Primary && self.hier == Some(Hierarchy::Decision)) {
            self.kind = ButtonKind::Quiet;
        }
        // A row's decision is the small pill hugging its label; the 120 minimum is for a card's Approve and Decline.
        self.long = false;
        self.size(PillSize::Small)
    }
    /// A decision that wears the outline pill, as a settings row's action does (the Devices notice's Accept beside the
    /// header's Add): no fill, the outline's line, text-1. It stays a decision; size it with [`Self::in_list`].
    pub fn outlined(mut self) -> Self {
        self.kind = ButtonKind::Secondary;
        self
    }
    /// A settings or form action: the small pill whatever the kind or icon, so a row never mixes square and pill.
    pub fn setting(id: impl Into<ElementId>, text: impl Into<SharedString>, kind: ButtonKind) -> Self {
        Self { hier: Some(Hierarchy::Setting), ..Self::new(id, kind).label(text).size(PillSize::Small) }
    }
    /// #1029: the quiet text link (Mark all read, a row's Open, Open Usage): meta ink at the meta size, no fill and no
    /// side padding, so it sits flush with the text beside it; its clickable box is [`QUIET_HIT_H`] tall. Hover lifts the ink to text-1.
    pub fn quiet_text(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self { quiet: true, ..Self::new(id, ButtonKind::Text).label(text) }
    }
    /// The one open arrow ([`crate::icons::open_arrow`]) after the label, [`OPEN_GAP`] from it.
    pub fn arrow(mut self) -> Self {
        self.arrow = true;
        self
    }
    /// The label's ink at rest: meta (text-3) for a quiet text button, the kind's own otherwise.
    pub fn ink(&self, t: &Theme) -> gpui::Hsla {
        match self.kind {
            _ if self.quiet => t.text3,
            ButtonKind::Primary => t.bg,
            // BRAND 2: never fill a button with sky, so the affirmative is the ink primary.
            ButtonKind::Accent => t.bg,
            ButtonKind::Destructive => t.bad_text,
            ButtonKind::Icon => t.text3,
            ButtonKind::Send => t.send_glyph,
            ButtonKind::Secondary | ButtonKind::Text | ButtonKind::Quiet => t.text1,
        }
    }
    /// The ink the label is painted in at hover `h` (0 at rest): the quiet link lifts from meta to text-1, the others keep
    /// [`Self::ink`]. Render paints the label and the open arrow with exactly this.
    pub fn label_ink(&self, t: &Theme, h: f32) -> gpui::Hsla {
        let ink = self.ink(t);
        if self.quiet {
            mix(ink, t.text1, h)
        } else {
            ink
        }
    }
    /// The fill and the border this button paints at hover `h` (0 at rest); render paints exactly these.
    pub fn chrome(&self, t: &Theme, h: f32) -> (Hsla, Option<Hsla>) {
        let transparent = gpui::transparent_black();
        // A text button on a shelf keeps no chrome; it takes the shelf's weight only.
        if self.shelf && self.kind != ButtonKind::Text {
            return (mix(t.composer, t.hover, h), Some(t.border_composer));
        }
        match self.kind {
            // The ink primary; its hover is the same ink at 85%.
            ButtonKind::Primary | ButtonKind::Accent => (Hsla { a: t.text1.a * (1.0 - 0.15 * h), ..t.text1 }, None),
            // The outline (a row's single small action): no fill, the 1 px line, the grey fill on hover.
            ButtonKind::Secondary | ButtonKind::Destructive => (mix(transparent, t.hover, h), Some(t.border_card)),
            // The grey pill (audit r3 #9, BRAND 16): every quiet action. Its grey is the raised hover, so it still reads
            // on a pop-up's raised surface in dark (the page hover is that surface's own fill there); light is unchanged.
            ButtonKind::Quiet => (mix(t.hover_raised, t.selected, h), None),
            ButtonKind::Text | ButtonKind::Icon => (mix(transparent, t.hover, h), None),
            ButtonKind::Send => (mix(t.send, hsla(0., 0., 0.5, 1.), 0.12 * h), None),
        }
    }
    /// The one filled kind (UI-RULES section 4: at most one per area).
    pub fn is_filled(&self) -> bool {
        matches!(self.kind, ButtonKind::Primary | ButtonKind::Accent) && !self.quiet
    }
    /// The page's one big primary: the 32 ink button.
    pub fn primary_large(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self { hier: Some(Hierarchy::PrimaryLarge), ..Self::primary(id, text).size(PillSize::Large) }
    }
    /// The pill this button draws at, picked by where it sits.
    pub fn size(self, size: PillSize) -> Self {
        self.with_role(match size {
            PillSize::Small => ButtonRole::Frequent,
            PillSize::Medium => ButtonRole::Popup,
            PillSize::Large => ButtonRole::Hero,
        })
    }
    pub fn pill_size(&self) -> Option<PillSize> {
        self.size
    }
    pub fn hierarchy(&self) -> Option<Hierarchy> {
        self.hier
    }
    /// Height in reference px for a labelled button.
    pub fn height(&self) -> f32 {
        self.role().height()
    }
    /// A pill at the toolbar size too, whatever the kind (onboarding's buttons, owner #345): the frequent role unless a
    /// pill role is already set.
    pub fn pill(self) -> Self {
        if self.role().is_pill() {
            self
        } else {
            self.with_role(ButtonRole::Frequent)
        }
    }
    /// The corner radius this button draws at, in reference px.
    pub fn corner_radius(&self) -> f32 {
        self.radius(self.height())
    }
    /// #1029: the keyboard focus ring this button draws (see [`FocusRingShape`]).
    pub fn focus_ring_shape(&self, _t: &Theme) -> FocusRingShape {
        let radius = if self.quiet { radius::BUTTON * QUIET_HIT_H / 28.0 } else { self.edge_radius() };
        super::focus::ring_shape(radius)
    }
    /// The radius of the edge this button paints: the icon and send circles at their own size, the role's otherwise.
    fn edge_radius(&self) -> f32 {
        self.radius(match self.kind {
            ButtonKind::Send => self.circle.unwrap_or(SEND_CIRCLE),
            ButtonKind::Icon => 28.,
            _ => self.height(),
        })
    }
    /// `height`'s radius for this button: the send circle and the icon button are round, the rest follow the role.
    fn radius(&self, height: f32) -> f32 {
        match self.kind {
            ButtonKind::Send => height / 2.0,
            // The icon button is a 28 circle whatever the label buttons around it measure.
            ButtonKind::Icon => 14.0,
            _ => self.role().radius(height),
        }
    }
    /// The kind this button draws as, so a page's test can lock which one it chose.
    pub fn kind(&self) -> ButtonKind {
        self.kind
    }
    pub fn icon_only(id: impl Into<ElementId>, name: &'static str) -> Self {
        Self::new(id, ButtonKind::Icon).icon(name)
    }
    pub fn label(mut self, text: impl Into<SharedString>) -> Self {
        self.label = Some(text.into());
        self
    }
    /// An icon-only button's glyph size (default 16); the button stays 28 round.
    /// The send circle's diameter where its bar is thinner than the default (the chat box, Nov 22: "visibly thinner").
    pub fn circle(mut self, d: f32) -> Self {
        self.circle = Some(d);
        self
    }
    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = Some(size);
        self
    }
    pub fn icon(mut self, name: &'static str) -> Self {
        self.icon = Some(name);
        self
    }
    /// Drawn dimmed and inert (no hover, pointer, focus or click) until its condition holds.
    pub fn disabled(mut self) -> Self {
        self.disabled = true;
        self.on_click = None;
        self
    }
    /// The dialog size, [`PillSize::Medium`] (page and dialog actions, the rate-limit card, the New Pilot steps); a decision
    /// in a card footer stays small.
    pub fn large(self) -> Self {
        self.size(PillSize::Medium)
    }
    /// At least [`LONG_MIN`] wide: a card's main action reads longer than its quiet ones (T63).
    pub fn long(mut self) -> Self {
        self.long = true;
        self
    }
    /// A button on a shelf over the chat box (a notice's action): the chat box's own white and hairline, and its
    /// words in 500, not 600 (owner, Nov 20 review 7: the type must not be loud; the white pill on the shelf's grey
    /// carries the action). An outline button on that grey read as part of the shelf.
    pub fn on_shelf(mut self) -> Self {
        self.shelf = true;
        self
    }
    /// Takes the row's free width (the reference question card's Send).
    pub fn fill(mut self) -> Self {
        self.fill = true;
        self
    }
    /// Ignored once `.disabled()` (#1079): a dimmed button is never re-armed by a later handler.
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        if !self.disabled {
            self.on_click = Some(Rc::new(f));
        }
        self
    }
    pub fn on_async<F, Fut, T, E>(mut self, f: F) -> Self
    where
        F: Fn(&ClickEvent, &mut Window, &mut App) -> Fut + 'static,
        Fut: Future<Output = Result<T, E>> + 'static,
    {
        self.async_fn = Some(Rc::new(move |e: &ClickEvent, w: &mut Window, cx: &mut App| -> Pin<Box<dyn Future<Output = bool> + 'static>> {
            let fut = f(e, w, cx);
            Box::pin(async move { fut.await.is_ok() })
        }));
        self
    }
    pub fn pose(mut self, shot: Shot) -> Self {
        self.shot = Some(shot);
        self
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.theme().clone();
        let (reduce, now) = (cx.reduce_motion(), motion::now());
        let async_fn = if self.disabled { None } else { self.async_fn.clone() };
        let click = if self.disabled { None } else { self.on_click.clone() };
        // A button with nothing to do draws inert: no hover, no pointer (orchestrator, Nov 5).
        let live = click.is_some() || async_fn.is_some();
        let hs = hover_state(self.id.clone(), window, cx);
        let held = window.use_keyed_state(self.id.clone(), cx, |_, cx| Held {
            m: ButtonMotion::new(),
            focus: cx.focus_handle().tab_stop(true).tab_index(0),
            bounds: Rc::new(Cell::new(None)),
        });
        let mut focused_shot = false;
        if let Some(shot) = self.shot {
            match shot {
                Shot::Hovered => hs.update(cx, |tw, _| tw.set(1.0)),
                Shot::Focused => focused_shot = true,
                Shot::Pressed => held.update(cx, |hd, _| {
                    hd.m.set_press(1.0);
                    hd.m.pin_wave(0.4);
                }),
                Shot::Loading => held.update(cx, |hd, _| hd.m.stage(ButtonStage::Loading, now)),
                Shot::Success => held.update(cx, |hd, _| hd.m.stage(ButtonStage::Success, now)),
                Shot::Error => held.update(cx, |hd, _| hd.m.stage(ButtonStage::Error, now)),
            }
        }
        let h = if live { hover_mix(&hs, window, cx) } else { 0.0 };
        let attentive = focused_shot || hs.read(cx).target() > 0.5 || held.read(cx).focus.is_focused(window);
        let (press_k, pressed, wave, pose, wake, animating) = held.update(cx, |hd, _| {
            let pose = hd.m.pose(now, attentive, reduce);
            (hd.m.press_amount(), hd.m.pressed(), hd.m.wave(), pose, hd.m.next_wake(now), hd.m.animating(now))
        });
        if animating {
            window.request_animation_frame();
        }
        if let (Some(at), Some(b)) = (wake, held.read(cx).bounds.get()) {
            motion::decorative_wake_in(b, at.saturating_duration_since(now), window, cx);
        }
        let transparent = gpui::transparent_black();
        let (mut bg, border) = self.chrome(&t, h);
        if press_k > 0.0 {
            bg = mix(bg, hsla(0., 0., 0., 1.), ButtonMotion::PRESS_DARKEN * press_k);
        }
        // The quiet link draws no fill at all (it hugs its words); its hover is the ink.
        if self.quiet {
            bg = transparent;
        }
        let fg = self.label_ink(&t, h);
        let icon_color = fg;
        let height = self.height();
        let (role, pad) = if self.quiet { (Role::META, 0.0) } else { (Role { size: self.role().text(), weight: if self.shelf { Role::CONTROL.weight } else { Role::BUTTON.weight }, ..Role::BUTTON }, self.role().padding()) };
        // The press scale is uniform insets on this chrome (no bounds probe); the bleed keeps a painted border on the old edge.
        let move_k = if reduce { 0.0 } else { press_k };
        let base_scale = if self.kind == ButtonKind::Icon { ButtonMotion::PRESS_SCALE_ICON } else { ButtonMotion::PRESS_SCALE };
        let f = (1.0 - base_scale) * move_k / 2.0;
        let bleed = if border.is_some() { f32::from(hair(OUTLINE_W)) } else { 0.0 };
        let corner_r = self.edge_radius();
        let pressed_sel = format!("{}-pressed", self.id);
        let chrome = div()
            .absolute()
            .when(pressed, |d| d.debug_selector(move || pressed_sel))
            .top(relative(f))
            .bottom(relative(f))
            .left(relative(f))
            .right(relative(f))
            .child(
                div()
                    .absolute()
                    .top(px(-bleed))
                    .bottom(px(-bleed))
                    .left(px(-bleed))
                    .right(px(-bleed))
                    .bg(bg)
                    .when_some(border, |d, c| d.border(hair(OUTLINE_W)).border_color(c))
                    .rounded(u(corner_r * (1.0 - 2.0 * f))),
            );
        // The shockwave (Max, Nov 29 2026): a ring of the button's own ink goes out from its edge and fades. Only the
        // filled buttons that act at once carry it: the ink and blue primaries and the send circle. An icon button has no
        // edge at rest, so its ring read as "a big chalk wave" (walk r6, 17): its press is a wash inside its own shape.
        let rings = !self.quiet && matches!(self.kind, ButtonKind::Primary | ButtonKind::Accent | ButtonKind::Send);
        let wash = (self.kind == ButtonKind::Icon && press_k > 0.0).then(|| {
            let wash_sel = format!("{}-wash", self.id);
            div()
                .absolute()
                .top(relative(f))
                .bottom(relative(f))
                .left(relative(f))
                .right(relative(f))
                .rounded(u(corner_r * (1.0 - 2.0 * f)))
                .bg(t.text1.opacity(ButtonMotion::PRESS_WASH * press_k.clamp(0.0, 1.0)))
                .debug_selector(move || wash_sel)
        });
        let wave_ring = wave.filter(|_| rings && !reduce).map(|(out, left)| {
            let ink = if self.kind == ButtonKind::Icon { t.text1 } else { self.chrome(&t, 0.0).0 };
            let spread = ButtonMotion::WAVE_SPREAD * out;
            let at = px(-(f32::from(u(spread)) + bleed));
            let wave_sel = format!("{}-wave", self.id);
            div()
                .absolute()
                .top(at)
                .bottom(at)
                .left(at)
                .right(at)
                .rounded(u(corner_r + spread))
                .border(u(ButtonMotion::WAVE_WIDTH * (1.0 - 0.5 * out)))
                .border_color(ink.opacity(ButtonMotion::WAVE_ALPHA * left))
                .debug_selector(move || wave_sel)
        });
        // The icon and send glyphs scale with their chrome (a label cannot: GPUI draws text unscaled).
        let glyph_k = 1.0 - (1.0 - base_scale) * move_k;
        let glyph = move |svg: gpui::Svg| svg.with_transformation(Transformation::scale(size(glyph_k, glyph_k)));
        let probe_bounds = held.read(cx).bounds.clone();
        let probe = canvas(|_, _, _| (), move |b, _, _, _| probe_bounds.set(Some(b))).absolute().size_full();
        let mark = match pose {
            ButtonPose::Pending { spinner: true } => Some(spinner(14., icon_color, window, cx)),
            ButtonPose::Success { draw } => Some(div().opacity(draw).child(icon("check", 14., icon_color).with_transformation(Transformation::scale(size(0.85 + 0.15 * draw, 0.85 + 0.15 * draw)))).into_any_element()),
            ButtonPose::Error { .. } => Some(icon("x", 14., icon_color).into_any_element()),
            _ => None,
        };
        let sel = format!("{}-glyph", self.id);
        let (label_sel, arrow_sel) = (format!("{}-label", self.id), format!("{}-arrow", self.id));
        let (down, up, up_out, click_held) = (held.clone(), held.clone(), held.clone(), held.clone());
        let on_click: Option<OnClick> = if let Some(f) = async_fn {
            let handler: OnClick = Rc::new(move |e: &ClickEvent, w: &mut Window, cx: &mut App| {
                let started = click_held.update(cx, |hd, cx| {
                    let started = hd.m.begin();
                    cx.notify();
                    started
                });
                if started {
                    let fut = f(e, w, cx);
                    let done = click_held.clone();
                    cx.spawn(async move |cx| {
                        let ok = fut.await;
                        cx.update(|cx| done.update(cx, |hd, cx| {
                            hd.m.resolve(ok, motion::now());
                            cx.notify();
                        }));
                    })
                    .detach();
                }
                w.refresh();
            });
            Some(handler)
        } else {
            click
        };
        let focus = held.read(cx).focus.clone();
        let ink_primary = self.kind == ButtonKind::Primary && !self.quiet;
        // #1029: the focus ring is its own band outside the edge, never a shadow on the square hit box (that paints
        // a filled block): drawn on keyboard focus (focus-visible) and in the frozen focus pose.
        let ring_shown = live && (focused_shot || (focus.is_focused(window) && super::focus::keyboard_ring(window)));
        let ring_k = super::focus::ring_alpha(&self.id, ring_shown, live && focused_shot, window, cx);
        let focus_ring = ring_shown.then(|| {
            let border_w = if border.is_some() { hair(OUTLINE_W) } else { px(0.) };
            super::focus::ring_band(format!("{}-focus-ring", self.id), self.focus_ring_shape(&t), border_w, &t).opacity(ring_k)
        });
        let base = div()
            .id(self.id)
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .when(ink_primary, |d| d.debug_selector(|| INK_PRIMARY.into()))
            .when(live, |d| {
                d.cursor_pointer()
                    .on_hover(fade_listener(hs))
                    .tab_index(0)
                    .track_focus(&focus)
                    .on_mouse_down(MouseButton::Left, move |_, w, cx| {
                        let reduce = cx.reduce_motion();
                        poke(&down, move |m| m.press(reduce), w, cx)
                    })
                    .on_mouse_up(MouseButton::Left, move |_, w, cx| {
                        let reduce = cx.reduce_motion();
                        poke(&up, move |m| m.release(reduce), w, cx)
                    })
                    .on_mouse_up_out(MouseButton::Left, move |_, w, cx| {
                        let reduce = cx.reduce_motion();
                        poke(&up_out, move |m| m.release(reduce), w, cx)
                    })
            })
            .when(self.disabled, |d| d.opacity(0.4))
            // A filled button shrinks to its share of the row: without the 140 floor its least width would be its label's,
            // which pushes a Large-text sheet foot past the card at the 720 window.
            .when(self.fill, |d| d.flex_1().min_w_0())
            // A transparent border keeps the footprint; the chrome paints the real one.
            .when_some(border, |d, _| d.border(hair(OUTLINE_W)).border_color(transparent))
            // A press never moves the box (BRAND 19: the press lands at once, so a 1 px drop took the box from under
            // a pointer near its top edge, and the click missed). The chrome's inset and darken show it.
            .child(chrome)
            .children(wash)
            .children(wave_ring)
            .children(focus_ring)
            .child(probe)
            .when_some(on_click, |d, f| d.on_click(move |e, w, cx| f(e, w, cx)));
        match self.kind {
            ButtonKind::Icon => base.size(u(28.)).children(mark.or_else(|| {
                self.icon.map(|n| {
                    let s = self.icon_size.unwrap_or(16.);
                    div().flex_none().size(u(s)).debug_selector(move || sel).child(glyph(icon(n, s, icon_color))).into_any_element()
                })
            })),
            ButtonKind::Send => {
                let d = self.circle.unwrap_or(SEND_CIRCLE);
                base.size(u(d)).children(mark.or_else(|| Some(glyph(icon("arrow-up", 16. * d / SEND_CIRCLE, icon_color)).into_any_element())))
            }
            _ => {
                let leading = (self.icon.is_some() || self.async_fn.is_some()).then(|| {
                    let inner = mark.or_else(|| self.icon.map(|n| icon(n, 16., icon_color).into_any_element())).unwrap_or_else(|| div().into_any_element());
                    crate::center::centered(16., 16.).child(inner).into_any_element()
                });
                let trailing = self.arrow.then(|| div().flex_none().size(u(OPEN_ARROW)).debug_selector(move || arrow_sel).child(open_arrow(icon_color)));
                base.h(u(if self.quiet { QUIET_HIT_H } else { height }))
                    // A filled button takes its share of the row instead (review 14's decision row): its stretch makes it long
                    // wherever the row has room, and at the 720 window three 140 floors would overlap.
                    .when(self.long && !self.fill && height >= super::card::PILL_H, |d| d.min_w(u(LONG_MIN)))
                    .px(u(pad))
                    .gap(u(if self.quiet { OPEN_GAP } else { 8. }))
                    .children(leading)
                    // Only the quiet link names its parts: page sweeps read every named element (menu_anchor).
                    .children(self.label.map(|s| label(s, role, fg).when(self.quiet, |d| d.debug_selector(move || label_sel))))
                    .children(trailing)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Button, ButtonKind, ButtonRole, Hierarchy, PillSize};

    /// The grey pill is a visible pill on every surface it sits on: the page, a card and a pop-up's raised surface, in
    /// both themes (a dark dialog's Cancel had the raised fill itself and showed as bare words).
    #[test]
    fn the_quiet_pill_shows_on_the_page_and_on_a_raised_surface() {
        for t in [crate::theme::Theme::light(), crate::theme::Theme::dark()] {
            let (fill, _) = Button::new("q", ButtonKind::Quiet).chrome(&t, 0.0);
            for (what, under) in [("page", t.bg), ("raised", t.raised)] {
                let d = (fill.l - under.l).abs();
                assert!(d >= 0.02, "{:?}: the quiet pill on the {what} differs by {d:.3} in lightness", t.mode);
            }
        }
    }
    use gpui::{div, px, Context, InteractiveElement, IntoElement, ParentElement, Render, Styled, TestAppContext, Window};

    /// The rate-limit card's pair (114: "Auto resume in 5m" with its clock, "Switch to GPT-6.1 Sol" with its logo), as the
    /// chat draws it with the large buttons.
    struct LimitRow;

    impl Render for LimitRow {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .p(px(20.))
                .flex()
                .items_start()
                .gap(px(10.))
                .child(div().debug_selector(|| "resume".into()).child(Button::primary("rate-resume", "Auto resume in 5m").icon("clock").large().on_click(|_, _, _| {})))
                .child(div().debug_selector(|| "switch".into()).child(Button::secondary("rate-switch", "Switch to GPT-6.1 Sol").icon("openai").large().on_click(|_, _, _| {})))
                .child(div().debug_selector(|| "send".into()).child(Button::new("send", ButtonKind::Send).on_click(|_, _, _| {})))
        }
    }

    /// Owner, Nov 6 02:03Z: the "hit the limit" control is too big, and a pill beside a square is inconsistent. The pair is
    /// one height (the card's pill, not 44) and one shape: round ends like the send circle's (radius half the height).
    struct CardFoot;

    impl Render for CardFoot {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .p(px(20.))
                .flex()
                .items_start()
                .gap(px(8.))
                .child(div().debug_selector(|| "go".into()).child(crate::controls::card::primary("go", "Allow").on_click(|_, _, _| {})))
                .child(div().debug_selector(|| "skip".into()).child(crate::controls::card::quiet("skip", "Deny").on_click(|_, _, _| {})))
        }
    }

    /// T63 (owner, Nov 6: "the buttons are longer, the ones you should be clicking are longer"): a card's primary pill
    /// (approval, question, New Pilot) is the long variant, at least 160 wide; the quiet pill stays compact.
    #[gpui::test]
    fn a_cards_primary_is_long_and_its_quiet_stays_compact(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| CardFoot);
        cx.run_until_parked();
        let (go, skip) = (cx.debug_bounds("go").unwrap(), cx.debug_bounds("skip").unwrap());
        assert!(go.size.width >= px(super::LONG_MIN), "the primary is long: {:?}", go.size);
        assert!(skip.size.width < px(120.), "the quiet one hugs its label: {:?}", skip.size);
        // Read without whitespace: rustfmt may break the call over lines (ae2cb4683 did), which is the same call.
        let chat: String = include_str!("../../../scenes/src/chat/items.rs").split_whitespace().collect();
        assert!(chat.contains("\"Send\",true"), "the question and approval card's Send is the main decision (long)");
        // Contract change (ui-r4 finding 17): New Pilot is the one flow in describe.rs, whose footer is review 14's row.
        // Contract change: New Pilot is one form card with no steps, so its main decision is Create Pilot, not Continue.
        let hire = include_str!("../../../scenes/src/pages/settings/describe.rs");
        assert!(hire.contains("Button::decision(\"describe-create\""), "the New Pilot card's Create is its main decision");
        let waiting = include_str!("../../../scenes/src/pages/home/waiting.rs");
        assert!(waiting.contains("kcard::primary(id"), "an approval waiting on the person uses the card primary");
    }

    #[gpui::test]
    fn the_limit_row_is_one_height_and_one_shape_like_send(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| LimitRow);
        cx.run_until_parked();
        let (resume, switch, send) = (cx.debug_bounds("resume").unwrap(), cx.debug_bounds("switch").unwrap(), cx.debug_bounds("send").unwrap());
        let h = crate::controls::card::PILL_H;
        assert_eq!(resume.size.height, px(h), "not the old 44");
        assert_eq!(switch.size.height, resume.size.height, "one height in the row");
        // Contract change (Good Company BRAND 16, Nov 19 2026): a card's action is the 40 button, a full pill.
        // Contract change (review 14, Max Nov 24 2026): a card's action is 32, not BRAND 16's 40.
        assert_eq!(h, 32.0, "review 14: a card's action is 32");
        let (pr, sr) = (Button::primary("p", "P").icon("clock").large().corner_radius(), Button::secondary("s", "S").icon("openai").large().corner_radius());
        assert_eq!((pr, sr), (h / 2., h / 2.), "one shape in the row: the full pill");
        assert_eq!(f32::from(send.size.height), 32.0, "the send circle");
        assert!(resume.size.height - send.size.height <= px(8.), "close to the send circle's size, not a big slab");
    }

    /// UI-RULES section 4 (batch 2) replaces the pills: `.pill()` keeps the toolbar height (28) and every kind draws the
    /// one 10 px button corner, at 28 and at 32 alike.
    #[test]
    fn every_labelled_button_has_the_ten_px_corner() {
        for kind in [ButtonKind::Primary, ButtonKind::Secondary, ButtonKind::Destructive, ButtonKind::Text, ButtonKind::Quiet] {
            let b = Button::new("b", kind).pill();
            // Contract change (BRAND 16): the small button is 32 and every button is a full pill.
            assert_eq!((b.height(), b.corner_radius()), (28.0, 14.0), "{kind:?} with .pill()");
        }
        assert_eq!(Button::secondary_pill("s", "S").corner_radius(), 14.0);
        assert_eq!(Button::standalone("p", "P", ButtonKind::Primary).pill().height(), 28.0);
        let large = Button::new("b", ButtonKind::Quiet).pill().large();
        assert_eq!((large.height(), large.corner_radius()), (32.0, 16.0), "a large button is the 32 pill");
    }

    /// A decision that wears the outline pill (Devices review: Choose folder and Accept wear the header Add's pill): still a
    /// decision, at Add's height and radius, with Add's fill, line and label in both themes, never the ink.
    #[test]
    fn an_outlined_decision_wears_the_add_pill() {
        let add = Button::setting("add", "Add", ButtonKind::Secondary);
        let d = Button::decision("d", "Accept", true).in_list().outlined();
        assert_eq!(d.hierarchy(), Some(Hierarchy::Decision), "still a decision");
        assert_eq!((d.height(), d.corner_radius()), (add.height(), add.corner_radius()), "Add's height and radius");
        assert!(!d.is_filled(), "never the ink");
        for t in [crate::theme::Theme::light(), crate::theme::Theme::dark()] {
            for h in [0., 1.] {
                assert_eq!((d.chrome(&t, h), d.label_ink(&t, h)), (add.chrome(&t, h), add.label_ink(&t, h)), "Add's fill, line and label at hover {h}");
            }
            assert!(d.chrome(&t, 0.).1.is_some(), "a line at rest");
        }
    }

    /// UI-RULES section 4 with the popover's blue: a card's main decision is the 28 blue primary; the quiet one and every
    /// decision in a list row stay the 28 outline; a page or dialog action is 32; the page's one big action is the 32 ink
    /// primary (Hero 40 retired).
    #[test]
    fn the_three_kinds_have_their_shapes() {
        let d = Button::decision("d", "Allow", true);
        // Contract change (BRAND 10 and 16): Approve and Decline are full-length 40 pills, 120 wide at least.
        assert_eq!((d.hierarchy(), d.height(), d.corner_radius()), (Some(Hierarchy::Decision), 32.0, 16.0), "a decision is the 32 pill");
        assert!(d.long && Button::decision("d", "Decline", false).long, "both decisions are full length");
        // Contract change (owner, Nov 17; xai-ref/01-bot-thread-approval.jpg "Send it"): the main decision is the ink pill.
        assert!(d.is_filled() && d.kind == ButtonKind::Primary, "the card's main decision is the ink primary");
        let t = crate::theme::Theme::light();
        assert_eq!((d.chrome(&t, 0.).0, d.ink(&t)), (t.text1, t.bg), "ink fill, page-coloured label, as the composer's send");
        let q = Button::decision("d", "Allow", false);
        assert!(!q.is_filled() && q.kind == ButtonKind::Quiet, "a card's quiet decision is the grey pill");
        let r = Button::decision("d", "Allow", true).in_list();
        assert!(!r.is_filled() && r.kind == ButtonKind::Quiet, "a row holds no ink, so its main decision is the grey pill too");
        for main in [true, false] {
            let f = Button::decision("d", "Allow", main).size(PillSize::Medium);
            assert_eq!((f.height(), f.corner_radius()), (32.0, 16.0), "a decision sized Medium is the 32 pill");
        }
        let s = Button::setting("s", "Add", ButtonKind::Secondary).icon("plus");
        assert_eq!((s.height(), s.corner_radius(), s.pill_size()), (28.0, 14.0, Some(PillSize::Small)), "a setting is the small 28 pill");
        let p = Button::primary_large("p", "Continue");
        assert_eq!((p.kind, p.height(), p.corner_radius(), p.is_filled()), (ButtonKind::Primary, 32.0, 16.0, true), "the big primary is the 32 ink pill");
        let sizes = [PillSize::Small, PillSize::Medium, PillSize::Large].map(|z| (z.height(), z.padding(), z.text()));
        assert_eq!(sizes, [(28.0, 12.0, 14.0), (32.0, 20.0, 15.0), (32.0, 20.0, 15.0)]);
    }

    /// UI-RULES section 4: one 10 px corner whatever the kind, the icon or the role. Send and the icon button stay round.
    #[test]
    #[allow(clippy::assertions_on_constants)] // the radius tokens are consts; the test pins their order
    fn the_shape_follows_the_role_not_the_kind_or_icon() {
        for kind in [ButtonKind::Primary, ButtonKind::Secondary, ButtonKind::Destructive, ButtonKind::Text, ButtonKind::Quiet] {
            for icon in [false, true] {
                let b = |r| {
                    let b = Button::new("b", kind).label("L").with_role(r);
                    if icon { b.icon("plus") } else { b }
                };
                for r in [ButtonRole::Frequent, ButtonRole::Popup, ButtonRole::Hero, ButtonRole::Standalone] {
                    // Contract change (BRAND 6): every labelled button is a full pill, half its height.
                    assert_eq!(b(r).corner_radius(), b(r).height() / 2.0, "{kind:?} (icon {icon}) {r:?}");
                }
            }
        }
        assert_eq!(Button::icon_only("i", "x").corner_radius(), 14.0, "an icon button is 28 round (Nov 12)");
        assert_eq!(Button::icon_only("i", "x").with_role(ButtonRole::Standalone).corner_radius(), 14.0, "whatever the role");
        // Contract change (walk-r2 lane R): a card rounds at Reason's 12 (was BRAND 6's 20); a ticket keeps 16.
        assert_eq!((crate::units::radius::TICKET, crate::units::radius::CARD), (16.0, 12.0), "a ticket rounds 16, a card 12");
    }

    /// #1079: a disabled button stays inert whatever order the builder calls come in.
    #[test]
    fn rev1074_on_click_after_disabled_stays_inert() {
        let b = Button::decision("d", "Send", true).disabled().on_click(|_, _, _| {});
        assert!(b.on_click.is_none(), "a disabled button must not take a click handler set after .disabled()");
    }
}
