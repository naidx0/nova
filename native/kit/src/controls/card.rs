//! The card language (owner, Nov 6 02:03Z: "keep that card language consistent across every card that pops up:
//! approvals, questions, Settings sheets, the New Pilot flow"), measured on his favourite reference
//! (grokbot/04-owner-picks/channel-question-card-benchmark-against-open-menu.png, a 2x shot of a 1440 window): a thin
//! card at 12 px corners on a 0.5 px hairline, a 15/500 title after a leading 16 px glyph, option rows 36 tall with a
//! radio or check, the label and a quiet right-hand hint, then a footer with one primary pill and one quiet pill of the
//! same height and shape (Send, Reply in thread).
//!
//! The pieces ([`frame`], [`title`], [`option_row`], [`footer`], [`primary`], [`quiet`]) are what every popped-up card
//! is built from; [`Question`] puts them together for a question with choices.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, px, AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    Stateful, StatefulInteractiveElement, Styled, Window,
};

use super::button::{Button, ButtonKind};
use super::hover::{hover_mix, hover_state, mix, row_fade_listener};
use super::OnClick;
use crate::icons::icon;
use crate::theme::ActiveTheme;
use crate::typeface::{label, Role};
use crate::units::{hair, u};

/// The card's corners.
pub const RADIUS: f32 = crate::units::radius::CARD;
/// Inset from the card's edge to its title, rows and footer.
pub const PAD: f32 = 16.0;
/// The title row (its top padding included): the reference title centre sits 24 below the card's top.
pub const TITLE_H: f32 = 48.0;
/// The leading glyph and the radio or check box.
pub const GLYPH: f32 = 16.0;
/// Option rows: 36 tall, their fill inset to the card at 8 px corners.
pub const ROW_H: f32 = 36.0;
pub const ROW_RADIUS: f32 = 8.0;
/// The footer's buttons, 8 apart. Review 14 (Max, Nov 24 2026: "like iMessage's box", thinner and longer): a card
/// footer's pill is 32 (it was BRAND 16's 40).
pub const PILL_H: f32 = 32.0;
pub const PILL_GAP: f32 = 8.0;
/// Max's Nov 26 2026 decision-row split: the one primary takes 60 parts, each quiet action 40.
pub const DECISION_PRIMARY_WEIGHT: f32 = 60.0;
pub const DECISION_QUIET_WEIGHT: f32 = 40.0;
/// Space above the footer and under it.
pub const FOOT_TOP: f32 = 12.0;
pub const FOOT_BOTTOM: f32 = 16.0;

/// Two-line cards (owner, Nov 9: in Add provider the name and its link sat too close, "not enough
/// spacing between those two things", and "cards can be a little bigger"): a card that stacks a
/// title line over a detail line puts [`DETAIL_GAP`] between them — 8, one 4 px grid step over the
/// old 4 — and a two-line row stands one grid step taller than its one-line sibling ([`TWO_LINE_ROW_H`]
/// over the 44 row). The row height carries the inset; there is no separate padding constant.
/// [`title_detail`] is the block every two-line card draws through. Nov 23 2026: the lines now sit on BRAND 5's line
/// boxes (14 on 18, 12 on 16), which add 2 under the title and 2 over the detail, so the gap is 4 and the words stand
/// exactly as far apart as the owner's 8 put them.
pub const DETAIL_GAP: f32 = 4.0;
pub const TWO_LINE_ROW_H: f32 = 48.0;

/// A card's two-line block: the title line, then the detail line [`DETAIL_GAP`] under it.
pub fn title_detail(title: impl IntoElement, detail: Option<impl IntoElement>) -> Div {
    div().flex().flex_col().gap(u(DETAIL_GAP)).child(title).children(detail)
}

/// One choice per question (radio) or any number (check).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Radio,
    Check,
}

/// The card surface (UI-RULES 10, batch 2): no fill, a 0.5 px `border_card` hairline, 12 px corners, no shadow (the reference card is flat; a card floating
/// over content adds the popover shadow itself).
pub fn frame(cx: &App) -> Div {
    let t = cx.theme();
    div().flex().flex_col().rounded(u(RADIUS)).border(hair(0.5)).border_color(t.border_card).overflow_hidden()
}

/// The title row: the glyph (text-2) then the title 15/500, at the card's inset.
pub fn title(glyph: Option<&'static str>, text: impl Into<SharedString>, cx: &App) -> Div {
    let t = cx.theme();
    div()
        .flex_none()
        .h(u(TITLE_H))
        .pt(u(4.))
        .px(u(PAD))
        .flex()
        .items_center()
        .gap(u(10.))
        .children(glyph.map(|g| crate::center::centered(GLYPH, GLYPH).child(icon(g, GLYPH, t.text2))))
        .child(div().flex_1().min_w(px(0.)).overflow_hidden().child(label(text, Role::SECTION, t.text1)))
}

/// The radio or check box, filled with a check when chosen.
pub fn pick_mark(kind: Pick, on: bool, cx: &App) -> Div {
    let t = cx.theme();
    let r = match kind {
        Pick::Radio => GLYPH / 2.0,
        Pick::Check => 4.0,
    };
    let b = crate::center::centered(GLYPH, GLYPH).rounded(u(r));
    if on {
        b.bg(t.text1).child(icon("check", 12., t.bg))
    } else {
        b.border(u(1.)).border_color(t.text3)
    }
}

/// One option row: the mark, the label (14) and the quiet hint at the right; the chosen row and the hovered one take
/// the hover fill. The caller adds its click.
pub fn option_row(
    id: impl Into<ElementId>,
    kind: Pick,
    on: bool,
    text: impl Into<SharedString>,
    hint: Option<SharedString>,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    option_row_lead(id, kind, on, None, text, hint, window, cx)
}

/// An option row with a brand mark between the pick mark and the label (an agent's logo).
#[allow(clippy::too_many_arguments)]
pub fn option_row_lead(
    id: impl Into<ElementId>,
    kind: Pick,
    on: bool,
    lead: Option<gpui::AnyElement>,
    text: impl Into<SharedString>,
    hint: Option<SharedString>,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let t = cx.theme().clone();
    let id = id.into();
    let hs = hover_state(id.clone(), window, cx);
    let k = hover_mix(&hs, window, cx).max(if on { 1.0 } else { 0.0 });
    let ps = super::hover::press_state(id.clone(), window, cx);
    let p = hover_mix(&ps, window, cx);
    div()
        .id(id)
        .flex_none()
        .h(u(ROW_H))
        .px(u(10.))
        .rounded(u(ROW_RADIUS))
        .bg(super::hover::pressed(mix(gpui::transparent_black(), t.hover, k), t.hover, p))
        .flex()
        .items_center()
        .gap(u(12.))
        .cursor_pointer()
        .map(|d| super::hover::on_press(d, &ps))
        .on_hover(row_fade_listener(hs))
        .child(pick_mark(kind, on, cx))
        .children(lead)
        .child(div().flex_1().min_w(px(0.)).overflow_hidden().child(label(text, Role::BODY, t.text1)))
        .children(hint.map(|h| label(h, Role::SECONDARY, t.text3)))
}

/// The card's primary action: the blue pill.
pub fn primary(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Button {
    Button::primary(id, text).large().long()
}

/// The card's quiet action: a thin outlined pill of the primary's height and shape (Reply in thread, Skip, Back).
pub fn quiet(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Button {
    Button::new(id, ButtonKind::Quiet).label(text).large()
}

/// The footer: the primary pill first, the quiet one after it, at the card's inset (the reference's order).
pub fn footer(primary: impl IntoElement, quiet: Option<AnyElement>) -> Div {
    div()
        .flex_none()
        .pt(u(FOOT_TOP))
        .pb(u(FOOT_BOTTOM))
        .px(u(PAD))
        .flex()
        .items_center()
        .gap(u(PILL_GAP))
        .child(primary)
        .children(quiet)
}

/// Review 14 (Max, Nov 24 2026): a decision row's buttons stretch to fill it, like iMessage's box, [`PILL_GAP`] apart;
/// never a short pill floating at the right of a wide card. Max's Nov 26 2026 rule: one button takes the whole width;
/// two buttons with one primary split 60/40, three buttons with one primary split 60:40:40 primary-to-quiet; anything
/// else splits equally. Each button sits in a cell named `{id}-{i}`, the row is `{id}`.
pub fn decision_row(id: &str, buttons: impl IntoIterator<Item = Button>) -> Div {
    decision_row_named(id, buttons.into_iter().enumerate().map(|(i, b)| (format!("{id}-{i}"), b)))
}

/// [`decision_row`] with each cell named by its caller (a test reads "first-continue:on"). Max's Nov 26 2026 rule:
/// one button takes the whole width; two buttons with one primary split 60/40, three buttons with one primary split
/// 60:40:40 primary-to-quiet; anything else splits equally.
pub fn decision_row_named(id: &str, cells: impl IntoIterator<Item = (String, Button)>) -> Div {
    let row: SharedString = id.to_string().into();
    let cells: Vec<(String, Button)> = cells.into_iter().collect();
    let primaries = cells.iter().filter(|(_, b)| b.is_filled()).count();
    let weighted = cells.len() >= 2 && primaries == 1;
    let cells = cells.into_iter().map(|(sel, b)| {
        let weight = if weighted {
            if b.is_filled() { DECISION_PRIMARY_WEIGHT } else { DECISION_QUIET_WEIGHT }
        } else {
            1.0
        };
        div()
            .flex_1()
            .flex_grow(weight)
            .min_w(px(0.))
            .flex()
            .debug_selector(move || sel.clone())
            .child(b.fill())
    });
    div().w_full().flex().items_center().gap(u(PILL_GAP)).debug_selector(move || row.to_string()).children(cells)
}

/// A sheet's or card's foot as a decision row (DECISIONS, Buttons: sheet feet stretch and split 60:40 like every
/// decision row): the footer's insets around [`decision_row_named`]. The row is `{id}`, each cell its own name.
pub fn decision_footer(id: &str, cells: impl IntoIterator<Item = (String, Button)>) -> Div {
    div().flex_none().pt(u(FOOT_TOP)).pb(u(FOOT_BOTTOM)).px(u(PAD)).child(decision_row_named(id, cells))
}

/// A page-level error (T86, owner: "the error is super ugly"): the card's frame, the alert glyph and a title, one plain
/// line under it, and one pill (Retry or Open logs). Callers pass sentences, never a raw error or a debug string; the
/// selectors are `{id}-card`, `{id}-line` and `{id}-action`.
pub fn error(
    id: &str,
    title_text: impl Into<SharedString>,
    line: impl Into<SharedString>,
    action: impl Into<SharedString>,
    f: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    let t = cx.theme();
    let (card, at, act): (SharedString, SharedString, SharedString) = (format!("{id}-card").into(), format!("{id}-line").into(), format!("{id}-action").into());
    frame(cx)
        .id(ElementId::Name(card.clone()))
        .debug_selector(move || card.to_string())
        .w(u(440.))
        .child(title(Some("alert-triangle"), title_text, cx))
        .child(div().px(u(PAD)).pl(u(PAD + GLYPH + 10.)).debug_selector(move || at.to_string()).child(label(line, Role::SECONDARY, t.text2)))
        .child(footer(div().debug_selector(move || act.to_string()).child(primary(ElementId::Name(format!("{id}-action").into()), action).on_click(f)), None))
}

type OnPick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// A question with choices, as the reference draws "Benchmark against?": debug selectors `{id}-card`, `{id}-title`,
/// `{id}-row-{i}`, `{id}-primary` and `{id}-quiet` for tests.
#[derive(IntoElement)]
pub struct Question {
    id: SharedString,
    glyph: Option<&'static str>,
    title: SharedString,
    kind: Pick,
    options: Vec<(SharedString, Option<SharedString>)>,
    chosen: Vec<usize>,
    width: Option<f32>,
    primary: SharedString,
    on_primary: Option<OnClick>,
    quiet: Option<(SharedString, Option<OnClick>)>,
    on_pick: Option<OnPick>,
}

impl Question {
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            glyph: Some("corner-down-right"),
            title: title.into(),
            kind: Pick::Radio,
            options: Vec::new(),
            chosen: Vec::new(),
            width: None,
            primary: "Send".into(),
            on_primary: None,
            quiet: None,
            on_pick: None,
        }
    }
    pub fn glyph(mut self, g: Option<&'static str>) -> Self {
        self.glyph = g;
        self
    }
    pub fn checks(mut self) -> Self {
        self.kind = Pick::Check;
        self
    }
    pub fn option(mut self, text: impl Into<SharedString>, hint: Option<&str>) -> Self {
        self.options.push((text.into(), hint.map(|h| SharedString::from(h.to_string()))));
        self
    }
    pub fn chosen(mut self, i: impl IntoIterator<Item = usize>) -> Self {
        self.chosen = i.into_iter().collect();
        self
    }
    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }
    pub fn primary(mut self, text: impl Into<SharedString>, f: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.primary = text.into();
        self.on_primary = Some(Rc::new(f));
        self
    }
    pub fn quiet(mut self, text: impl Into<SharedString>, f: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.quiet = Some((text.into(), Some(Rc::new(f))));
        self
    }
    pub fn on_pick(mut self, f: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Question {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let sel = |s: &str| -> String { format!("{id}-{s}") };
        let mut rows = div().px(u(PAD - 10.0 + 4.0)).flex().flex_col();
        for (i, (text, hint)) in self.options.into_iter().enumerate() {
            let on = self.chosen.contains(&i);
            let pick = self.on_pick.clone();
            let name = sel(&format!("row-{i}"));
            rows = rows.child(
                option_row(ElementId::Name(name.clone().into()), self.kind, on, text, hint, window, cx)
                    .debug_selector(move || name)
                    .when_some(pick, |d, f| d.on_click(move |_, w, cx| f(i, w, cx))),
            );
        }
        let mut go = primary(ElementId::Name(sel("primary").into()), self.primary).fill();
        match self.on_primary {
            Some(f) if !self.chosen.is_empty() => go = go.on_click(move |e, w, cx| f(e, w, cx)),
            // Nothing chosen yet: drawn inert until a choice is made.
            _ => go = go.disabled(),
        }
        let (ps, qs) = (sel("primary"), sel("quiet"));
        let quiet = self.quiet.map(|(text, f)| {
            let mut b = quiet(ElementId::Name(qs.clone().into()), text);
            if let Some(f) = f {
                b = b.on_click(move |e, w, cx| f(e, w, cx));
            }
            div().debug_selector(move || qs).child(b).into_any_element()
        });
        let (cs, ts) = (sel("card"), sel("title"));
        frame(cx)
            .when_some(self.width, |d, w| d.w(u(w)))
            .debug_selector(move || cs)
            .child(title(self.glyph, self.title, cx).debug_selector(move || ts))
            .child(rows)
            .child(footer(div().flex_1().flex().debug_selector(move || ps).child(go), quiet))
    }
}

#[cfg(test)]
mod tests {
    use gpui::{div, px, Context, IntoElement, ParentElement, Render, Styled, TestAppContext, Window};

    use super::*;

    struct Probe;

    /// The probe frame's inset.
    const PROBE_PAD: f32 = 40.;

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().p(px(PROBE_PAD)).child(
                Question::new("q", "Benchmark against?")
                    .option("Slack, Linear", Some("Suggested"))
                    .option("Add Notion", Some("+10 min"))
                    .option("All five", Some("+25 min"))
                    .chosen([0])
                    .width(380.)
                    .primary("Send", |_, _, _| {})
                    .quiet("Reply in thread", |_, _, _| {}),
            )
        }
    }

    struct Rows;

    impl Render for Rows {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(480.)).flex().flex_col().gap(px(12.)).children([
                decision_row("two", [Button::decision("approve", "Approve", true), Button::decision("decline", "Decline", false)]),
                decision_row("one", [Button::decision("continue", "Continue", true)]),
                decision_row("quiet-two", [Button::decision("later", "Later", false), Button::decision("skip", "Skip", false)]),
                // The 720 window's Home deck: three decisions in a 360 row still fill it, never overlap.
                div().w(px(360.)).child(decision_row(
                    "three",
                    [Button::decision("d", "Decline", false), Button::decision("a", "Approve", true), Button::decision("l", "Later", false)],
                )),
            ])
        }
    }

    /// Review 14 (Max, Nov 24 2026: "like iMessage's box"): a button is 32 tall, and a decision row's buttons stretch
    /// to fill it. Max's Nov 26 2026 rule weights one primary 60 to each quiet action's 40; rows without one primary
    /// stay equal.
    #[gpui::test]
    fn a_decision_rows_buttons_fill_its_width(cx: &mut TestAppContext) {
        assert_eq!(PILL_H, 32.0, "a card's pill is 32");
        assert_eq!(super::super::PillSize::Small.height(), 28.0, "the small one is 28");
        cx.update(crate::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| Rows);
        cx.run_until_parked();
        let b = |cx: &mut gpui::VisualTestContext, s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn"));
        let (row, a, d) = (b(cx, "two"), b(cx, "two-0"), b(cx, "two-1"));
        assert_eq!(row.size.width, px(480.), "control: the row spans its column");
        assert_eq!(a.size.width + px(PILL_GAP) + d.size.width, row.size.width, "the two fill the row: {a:?} {d:?}");
        // Nov 26 owner call: a decision row with one primary is weighted 60:40 primary-to-quiet.
        let (aw, dw) = (f32::from(a.size.width), f32::from(d.size.width));
        assert!((aw / (aw + dw) - 0.60).abs() <= 0.02, "the primary takes 60% of the buttons: {a:?} {d:?}");
        assert_eq!(a.size.height, px(PILL_H), "32 tall");
        let (one, only) = (b(cx, "one"), b(cx, "one-0"));
        assert_eq!(only.size.width, one.size.width, "one button takes the whole width");
        let (three, cells) = (b(cx, "three"), [b(cx, "three-0"), b(cx, "three-1"), b(cx, "three-2")]);
        let sum = cells.iter().map(|c| c.size.width).fold(px(0.), |a, w| a + w) + px(2. * PILL_GAP);
        assert_eq!(sum, three.size.width, "three in a narrow row fill it: {cells:?}");
        assert!(cells[0].right() <= cells[1].left() && cells[1].right() <= cells[2].left(), "and never overlap: {cells:?}");
        let widths: Vec<f32> = cells.iter().map(|c| f32::from(c.size.width)).collect();
        let button_sum: f32 = widths.iter().sum();
        assert!((widths[1] / button_sum - 60.0 / 140.0).abs() <= 0.02, "the primary takes 60 of 140 parts: {cells:?}");
        assert!((cells[0].size.width - cells[2].size.width).abs() <= px(1.5), "the quiet actions match: {cells:?}");
        let (q0, q1) = (b(cx, "quiet-two-0"), b(cx, "quiet-two-1"));
        let (q0w, q1w) = (f32::from(q0.size.width), f32::from(q1.size.width));
        assert!((q0w / (q0w + q1w) - 0.50).abs() <= 0.02, "control: no primary stays an equal split: {q0:?} {q1:?}");
    }

    /// The reference card's geometry: 12 px corners, a title row then 36 px option rows, and a footer with the primary
    /// pill first and the quiet pill after it, the same height and the same (round) shape.
    #[gpui::test]
    fn the_question_card_draws_the_reference_geometry(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| Probe);
        cx.run_until_parked();
        let b = |cx: &mut gpui::VisualTestContext, s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn"));
        let (card, title, r0, r1, r2) = (b(cx, "q-card"), b(cx, "q-title"), b(cx, "q-row-0"), b(cx, "q-row-1"), b(cx, "q-row-2"));
        let (go, quiet) = (b(cx, "q-primary"), b(cx, "q-quiet"));
        // Contract change (walk-r2 lane R, owner Nov 27 "match it thing for thing"): a card rounds at Reason's 12,
        // the kit's card radius (BRAND 6's 20 before).
        assert_eq!(RADIUS, crate::units::radius::CARD, "the kit's card corners");
        assert_eq!(card.size.width, px(380.));
        assert_eq!(title.size.height, px(TITLE_H));
        assert!(title.top() > card.top() && title.top() <= card.top() + px(1.), "the title opens the card, inside its hairline");
        for r in [r0, r1, r2] {
            assert_eq!(r.size.height, px(ROW_H), "rows are {ROW_H} tall: {r:?}");
            assert!(r.left() - card.left() <= px(PAD) && r.right() <= card.right() - px(4.), "rows inset in the card: {r:?}");
        }
        assert_eq!(r1.top(), r0.bottom(), "rows stack with no gap");
        assert!(r0.top() >= title.bottom(), "rows under the title");
        assert!(go.top() >= r2.bottom() + px(FOOT_TOP - 0.5), "the footer under the rows");
        assert!(go.left() < quiet.left() && go.right() <= quiet.left(), "the primary first, the quiet after it: {go:?} {quiet:?}");
        assert_eq!(go.size.height, px(PILL_H));
        assert_eq!(quiet.size.height, go.size.height, "one height in the footer");
        assert!(card.bottom() - go.bottom() >= px(FOOT_BOTTOM), "room under the footer");
        assert_eq!(primary("g", "Send").corner_radius(), PILL_H / 2.0, "a full pill (Good Company BRAND 6)");
        assert_eq!(super::quiet("q", "Reply").corner_radius(), PILL_H / 2.0, "the quiet action has the same shape");
    }

    /// The two-line card rule (owner, Nov 9: "not enough spacing between those two things"): a card
    /// that stacks a title line over a detail line puts DETAIL_GAP between them, its rows stand
    /// TWO_LINE_ROW_H — each one 4 px grid step over the old numbers.
    #[gpui::test]
    fn a_two_line_card_leaves_its_detail_gap(cx: &mut TestAppContext) {
        cx.update(crate::theme::init);
        struct Two;
        impl Render for Two {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let t = cx.theme();
                div().p(px(PROBE_PAD)).child(title_detail(
                    label("Ollama", Role::BODY, t.text1).debug_selector(|| "two-title".into()),
                    Some(label("http://localhost:11434/v1", Role::META, t.text3).debug_selector(|| "two-detail".into())),
                ))
            }
        }
        let (_v, cx) = cx.add_window_view(|_, _| Two);
        cx.run_until_parked();
        let b = |cx: &mut gpui::VisualTestContext, s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn"));
        assert_eq!(b(cx, "two-detail").top() - b(cx, "two-title").bottom(), px(DETAIL_GAP), "the detail on the fixed gap");
        // Contract change (Nov 23 2026): the lines sit on BRAND 5's line boxes, 2 more under the title and 2 more over
        // the detail, so the gap is 4 and the words keep the owner's 8 apart; the row stays 48.
        assert_eq!((DETAIL_GAP, TWO_LINE_ROW_H), (4., 48.), "the 4 gap over the line boxes and the 48 row");
    }
}
