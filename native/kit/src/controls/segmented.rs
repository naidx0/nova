//! The two ways to choose one of a few (one choice once drew three looks).
//!
//! - [`Segmented::view`]: switch a view, or pick one value of a few. Floating pills, uniform everywhere:
//!   no track; the chosen segment a filled pill on the kit's `pill` grey (it stands off a raised card in dark, where
//!   `selected` did not), the rest plain words with a wash of that grey on hover. Labels 13, chosen text-1, the rest
//!   text-2. The pill slides to the pick over `ease::SELECT` on the kit's morph, across unequal widths too, so a pick
//!   is animated. The row keeps the old track's 30 and its 2 in at the ends, so no segment's hit area shrank.
//! - [`Segmented::filter`]: narrow a list. A row of the kit's chips (612), the chosen one on the strong outline.
//!
//! The older calls (`new`, `tint`, `in_card`, `underline_tabs`) are deprecated wrappers that draw the pills.

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use super::focus::{arrow_step, KeyRing};
use super::hover::{fade_listener, hover_mix, hover_state, mix};
use super::tags::chip;
use crate::icons::icon;
use crate::motion::{ease, fade, morph, Tween, HOVER};
use crate::theme::ActiveTheme;
use crate::typeface::{label, Role};
use crate::units::{sp_1, sp_3, u};

type OnChange = Rc<dyn Fn(usize, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Segmented {
    id: ElementId,
    items: Vec<(SharedString, Option<&'static str>)>,
    selected: usize,
    filter: bool,
    segment_w: Option<f32>,
    counts: Vec<Option<SharedString>>,
    label_size: f32,
    pad: f32,
    on_change: Option<OnChange>,
}

// The underline lands on the row's bottom hairline.
const LINE_PULL: f32 = 1.;

/// The row's height (the old track's: the focus ring and the hit areas keep it) and the chosen pill's.
const TRACK_H: f32 = 30.;
const THUMB_H: f32 = 27.;

/// The one size of a pill a person presses to pick a place (one universal size):
/// New's place picks over the box, and the model menu's bar button, are as tall as a segment's chosen pill; their
/// words, icon, icon gap and padding are the segments' own.
pub const PICK_H: f32 = THUMB_H;
pub const PICK_WORD: Role = Role::SECONDARY;
pub const PICK_ICON: f32 = 14.;
pub const PICK_ICON_GAP: f32 = 6.;
pub const PICK_PAD: f32 = 12.;

/// The (row, pill) corner radii, each half its height: the focus ring rounds the row as a pill, and the chosen pill is one.
pub fn corners() -> (f32, f32) {
    (TRACK_H / 2., THUMB_H / 2.)
}

impl Segmented {
    fn build(id: impl Into<ElementId>, items: impl IntoIterator<Item = impl Into<SharedString>>, selected: usize, filter: bool) -> Self {
        Self {
            id: id.into(),
            items: items.into_iter().map(|s| (s.into(), None)).collect(),
            selected,
            filter,
            segment_w: None,
            counts: Vec::new(),
            label_size: PICK_WORD.size,
            pad: PICK_PAD,
            on_change: None,
        }
    }
    /// Switch a view, or pick one value of a few: floating pills.
    pub fn view(id: impl Into<ElementId>, items: impl IntoIterator<Item = impl Into<SharedString>>, selected: usize) -> Self {
        Self::build(id, items, selected, false)
    }
    /// Narrow a list: a row of chips, the chosen one outlined strong (612's "All 9 | Research 2").
    pub fn filter(id: impl Into<ElementId>, items: impl IntoIterator<Item = impl Into<SharedString>>, selected: usize) -> Self {
        Self::build(id, items, selected, true)
    }
    #[deprecated(note = "say which: `Segmented::view` (switch a view, pick a value) or `Segmented::filter` (narrow a list)")]
    pub fn new(id: impl Into<ElementId>, items: impl IntoIterator<Item = impl Into<SharedString>>, selected: usize) -> Self {
        Self::view(id, items, selected)
    }
    /// Was Reason's pill tabs, now every view switch's look: drop the call.
    #[deprecated(note = "every view switch is the floating pills: drop `.tint()`")]
    pub fn tint(self) -> Self {
        self
    }
    /// Text-3 counts after the labels ("Waiting on you 2", 401); `None` for a segment without one.
    pub fn counts(mut self, counts: impl IntoIterator<Item = Option<SharedString>>) -> Self {
        self.counts = counts.into_iter().collect();
        self
    }
    /// Label size (13 by default).
    pub fn label_size(mut self, px: f32) -> Self {
        self.label_size = px;
        self
    }
    /// Horizontal padding of a fitted segment (12 by default).
    pub fn padding(mut self, px: f32) -> Self {
        self.pad = px;
        self
    }
    pub fn icons(mut self, icons: &[&'static str]) -> Self {
        for (item, ic) in self.items.iter_mut().zip(icons) {
            item.1 = Some(ic);
        }
        self
    }
    /// Was the track on a card's grey: the pills are one look wherever they stand.
    #[deprecated(note = "the pills are one look wherever they stand: drop `.in_card()`")]
    pub fn in_card(self) -> Self {
        self
    }
    /// Equal-width segments (601: 70 each); otherwise each fits its label with 12 padding.
    pub fn segment_width(mut self, w: f32) -> Self {
        self.segment_w = Some(w);
        self
    }
    /// Equal segments `w` wide. The chosen thumb slides between segments for every view switch (drawn as
    /// "<id>-glide"); this only fixes the widths instead of measuring the labels.
    pub fn glide(self, w: f32) -> Self {
        self.segment_width(w)
    }
    pub fn on_change(mut self, f: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }

    /// The filter: the kit's chips 6 apart, each "<id>-seg<i>".
    fn chips(self) -> Div {
        let mut row = div().flex().flex_none().items_center().gap(u(sp_3));
        for (i, (text, ic)) in self.items.into_iter().enumerate() {
            let mut c = chip(ElementId::NamedChild(Arc::new(self.id.clone()), format!("chip{i}").into()), text).selected(i == self.selected);
            if let Some(ic) = ic {
                c = c.icon(ic);
            }
            if let Some(n) = self.counts.get(i).cloned().flatten() {
                c = c.count(n);
            }
            if let Some(f) = self.on_change.clone() {
                c = c.on_click(move |_, w, cx| f(i, w, cx));
            }
            let name = format!("{}-seg{i}", self.id);
            row = row.child(div().flex_none().debug_selector(move || name).child(c));
        }
        row
    }
}

impl RenderOnce for Segmented {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.filter {
            return self.chips().into_any_element();
        }
        let t = cx.theme().clone();
        let (n, selected, keys) = (self.items.len(), self.selected, self.on_change.clone());
        let ring = keys.is_some().then(|| KeyRing::new(&self.id, None, window, cx));
        let (track_r, thumb_r) = corners();
        let mut row = div()
            .id(self.id.clone())
            .flex_none()
            .h(u(TRACK_H))
            .p(u(sp_1))
            .flex()
            .items_center()
            .rounded(u(track_r))
            .when_some(ring, |d, r| r.on(d, track_r, gpui::px(0.), &t))
            .when_some(keys, |d, f| {
                d.on_key_down(move |ev, w, cx| {
                    let by = arrow_step(ev);
                    let next = selected as i32 + by;
                    let digit = if ev.keystroke.modifiers.modified() { None } else { ev.keystroke.key.parse::<usize>().ok().filter(|d| (1..=n).contains(d)).map(|d| d - 1) };
                    let next = digit.or((by != 0 && (0..n as i32).contains(&next)).then_some(next as usize));
                    if let Some(next) = next {
                        f(next, w, cx);
                        cx.stop_propagation();
                    }
                })
            });
        let role = Role { size: self.label_size, ..Role::SECONDARY };
        // Every segment's width: fixed, or its measured content with the padding either side.
        let widths: Vec<f32> = (0..n)
            .map(|i| match self.segment_w {
                Some(w) => w,
                None => {
                    let (text, ic) = &self.items[i];
                    let count = self.counts.get(i).cloned().flatten();
                    let mut w = 2.0 * self.pad + measure(text, role, window);
                    if ic.is_some() {
                        w += PICK_ICON + PICK_ICON_GAP;
                    }
                    if let Some(c) = count {
                        w += 6.0 + measure(&c, role, window);
                    }
                    w.ceil()
                }
            })
            .collect();
        // Size the row to its segments so a flex column never stretches it (and its focus ring) past the last option.
        let total_w = widths.iter().sum::<f32>() + 2.0 * sp_1;
        row = row.w(u(total_w));
        if n > 0 {
            // The sidebar's morph on every selection. One fill travels to the picked segment,
            // keeping the old segment's size for the first part of the move and landing in the new one's
            // (`motion::morph`).
            let pick = selected.min(n - 1);
            let left_of = |k: usize| widths[..k].iter().sum::<f32>();
            // Across, the segments start at the row's padding; down, the pill centres in the row.
            let want = morph::Shape::new(sp_1 + left_of(pick), (TRACK_H - THUMB_H) / 2., widths[pick], THUMB_H, thumb_r);
            let key = format!("segmented-{:?}-{}", window.window_handle().window_id(), self.id);
            let (a, b, tr) = morph::track(&key, pick as u64, want, window, cx);
            let sel_name = format!("{}-glide", self.id);
            let s = morph::at(a, b, tr.tick(window, cx));
            let glide = div().absolute().left(u(s.x)).top(u(s.y)).w(u(s.w)).h(u(s.h)).rounded(u(s.r)).bg(t.pill);
            row = row.relative().child(glide.debug_selector(move || sel_name));
        }
        for (i, (text, ic)) in self.items.into_iter().enumerate() {
            let count = self.counts.get(i).cloned().flatten();
            let seg_id = ElementId::NamedChild(Arc::new(self.id.clone()), format!("seg{i}").into());
            let want = if i == self.selected { 1.0 } else { 0.0 };
            let sel = window.use_keyed_state(seg_id.clone(), cx, move |_, _| Tween::new(want));
            if sel.read(cx).target() != want {
                let d = if window.is_visible() { fade(HOVER, cx.reduce_motion()) } else { std::time::Duration::ZERO };
                sel.update(cx, |tw, _| tw.to(want, d, crate::motion::ease::HOVER.curve));
            }
            let k = sel.read(cx).value();
            if sel.read(cx).active() {
                window.request_animation_frame();
            }
            let hs = hover_state(ElementId::NamedChild(Arc::new(seg_id.clone()), "hover".into()), window, cx);
            let h = hover_mix(&hs, window, cx) * (1.0 - k);
            // The press (round 2): the hover wash at once on the segment pressed, easing out; the click lands on release.
            let ps = super::hover::press_state(ElementId::NamedChild(Arc::new(seg_id.clone()), "seg".into()), window, cx);
            let p = hover_mix(&ps, window, cx);
            let fg = mix(t.text2, t.text1, k.max(h));
            let on_change = self.on_change.clone();
            // A control with nothing to change draws inert: no pointer, no hover.
            let live = on_change.is_some();
            let sel_name = format!("{}-seg{i}", self.id);
            let press_name = format!("{sel_name}-pressed");
            let seg = div()
                .id(seg_id)
                .debug_selector(move || sel_name)
                .h(u(THUMB_H))
                .px(u(self.pad))
                .gap(u(PICK_ICON_GAP))
                .flex()
                .items_center()
                .justify_center()
                .rounded(u(thumb_r))
                // The rest are plain words with a hover wash; a press washes at once.
                .when(live && h.max(p) > 0.0, |d| d.bg(t.pill.opacity(0.5 * h.max(p * super::hover::PRESS_WASH))))
                .when(live, |d| super::hover::on_press(d.cursor_pointer().on_hover(fade_listener(hs)), &ps))
                .when(live && p > 0.0, move |d| d.relative().child(div().absolute().size_full().debug_selector(move || press_name)))
                .w(u(widths[i]))
                .when_some(on_change, |d, f| d.on_click(move |_, w, cx| f(i, w, cx)))
                .children(ic.map(|n| icon(n, PICK_ICON, fg)))
                .child(label(text, role, fg))
                .children(count.map(|c| label(c, role, t.text3)));
            row = row.child(seg);
        }
        row.into_any_element()
    }
}

/// The width a view switch (`Segmented::view`) of `items` takes with `pad` either side of each word, as it lays out.
pub fn view_width(items: &[&str], pad: f32, window: &Window) -> f32 {
    let role = Role { size: PICK_WORD.size, ..Role::SECONDARY };
    items.iter().map(|s| (2.0 * pad + measure(s, role, window)).ceil()).sum::<f32>() + 2.0 * sp_1
}

/// A label's width in CSS px at `role`, as the label is laid out.
fn measure(text: &str, role: Role, window: &Window) -> f32 {
    crate::typeface::text_width(text, role, window)
}

/// The tab padding of an underline tab row (COMPONENTS E: 12 each side).
pub const TAB_PAD: f32 = 12.;
/// The underline's thickness.
pub const TAB_LINE: f32 = 1.5;

/// The widths of a tab row whose tabs are their label at `role` plus [`TAB_PAD`] each side, with no gap between them.
#[deprecated(note = "a view switch is the track: `Segmented::view` measures its own segments")]
pub fn tab_widths(items: &[&str], role: Role, window: &Window) -> Vec<f32> {
    items.iter().map(|s| 2.0 * TAB_PAD + measure(s, role, window)).collect()
}

/// The underline of a hand-built tab row (motion pass, Nov 22 2026: it glided nowhere, it jumped). One line, drawn once,
/// that travels to the picked tab over `ease::TAB` and morphs into its width as it lands. It still draws the line: the
/// row and its words are the caller's, so it cannot stand them in a track. Its selector is `{key}-underline`.
#[deprecated(note = "a view switch is the track: build the row with `Segmented::view`")]
pub fn tab_underline(key: &str, widths: &[f32], selected: usize, window: &mut Window, cx: &App) -> Div {
    let selected = selected.min(widths.len().saturating_sub(1));
    let want_x: f32 = widths[..selected].iter().sum();
    let want_w = widths.get(selected).copied().unwrap_or(0.0);
    let want = morph::Shape::new(want_x, 0.0, want_w, TAB_LINE, 0.0);
    let (a, b, tr) = morph::track_with(&format!("underline-{:?}-{key}", window.window_handle().window_id()), selected as u64, want, ease::TAB, window, cx);
    let s = morph::at(a, b, tr.tick(window, cx));
    let t = cx.theme();
    let sel = format!("{key}-underline");
    div().debug_selector(move || sel).absolute().left(u(s.x)).bottom(u(-LINE_PULL)).w(u(s.w)).h(u(TAB_LINE)).bg(t.text1)
}

/// Was COMPONENTS E "Underline tabs" (608-611). A view switch is the track: this draws `Segmented::view` under `key`.
#[deprecated(note = "a view switch is the track: `Segmented::view`")]
pub fn underline_tabs(key: &str, items: &[&str], selected: usize, _window: &mut Window, _cx: &App) -> Div {
    let id = ElementId::Name(SharedString::from(key.to_string()));
    div().flex().child(Segmented::view(id, items.iter().map(|s| s.to_string()), selected))
}
