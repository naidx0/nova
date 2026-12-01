//! The goal and queue tray (COMPONENTS C "Goal tray", 102 to 104), owner overrides of Nov 5: neutral
//! (the tray fill and text tokens, no tint, no shadow, no outline), low and tight above the composer, as
//! wide as the composer and attached to it, no goal arrow (19:57Z). Collapsed it shows the goal, progress dashes, the step count, the running step, the queued
//! count and pause, edit, stop, expand. Expanded (103) it lists the goal steps and the queue for the
//! next turn; queued items edit in place, drag to reorder and delete.

use gpui::prelude::FluentBuilder;
use gpui::{
    div, px, AnyElement, App, AppContext, Context, Div, Entity, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use nova_kit::controls::{fade_listener, hover_mix, hover_state, mix, row_fade_listener, shimmer_text};
use nova_kit::icons::icon;
use nova_kit::typeface::{label, Role};
use nova_kit::units::radius;
use nova_kit::{u, ActiveTheme, Theme};

use super::data::{Goal, StepState};
use super::items::{face, spinner};
use super::view::{EditTarget, ThreadView};

const HEADER_H: f32 = 30.0;
const ROW_H: f32 = 32.0;
/// A queued message's row (Max, Nov 22 later: "it isn't discreet ... big and prominent and wastes space"): a hint on
/// the chat box, one meta line 24 high (round 2: 28 in the main ink still read as a second box).
pub const QUEUE_ROW_H: f32 = 24.0;
/// The queued words: the meta size in the secondary ink.
pub const QUEUE_ROLE: Role = Role::META;
/// The queued words' ink.
pub fn queued_text_ink(t: &Theme) -> gpui::Hsla {
    t.text2
}
/// The queued mark: small and muted.
pub const QUEUED_ICON: f32 = 10.0;
// A step's text starts under the row's title (glyph column + its gap).
const STEP_X: f32 = 36.0;
/// The composer covers the tray's bottom this far: its corner radius (20), so the tray's soft fill runs into the
/// composer's rounded top corners and the two read as one piece (owner, Nov 5 2026: attached, not popping out).
pub const OVERLAP: f32 = 20.0;

/// The room over the first queued row when the tray is the queue alone, and under the last row of any tray.
const QUEUE_PAD: f32 = 6.0;

/// The tray's height above the composer's top edge. A queued message always shows, shut or open (owner, Nov 19: "the
/// queue looks like the goal bar and can be sent right away"); `bare` is a tray with no goal bar over its queue.
pub fn visible_height(g: &Goal, open: bool, bare: bool, queue_open: bool) -> f32 {
    let queue = queue_height(g, queue_open);
    if bare {
        return queue;
    }
    let steps = if open { ROW_H * g.steps.len() as f32 } else { 0.0 };
    // Under a goal the chip sits in the tray's footer, a step's breath under its last row (orchestrator, Nov 22: in
    // 103 it sat on the tray's edge).
    let footer = if queue > 0.0 { FOOTER_GAP } else { 0.0 };
    HEADER_H + steps + footer + queue + if open && queue == 0.0 { QUEUE_PAD } else { 0.0 }
}

/// The queue's room: at rest the chip's row; opened, its list over the chip as well, sized to its items. It opens and
/// shuts the way the goal tray does (the same toggle and the same drawer tween on this height).
pub fn queue_height(g: &Goal, queue_open: bool) -> f32 {
    if g.queue.is_empty() {
        return 0.0;
    }
    CHIP_ROW_H + if queue_open { 2.0 + QUEUE_LIST_PAD * 2.0 + QUEUE_ROW_H * g.queue.len() as f32 + QUEUE_LIST_GAP } else { 0.0 }
}

/// Max, Nov 22 (Grok's and Cursor's chat boxes; "the queue at rest must never be bigger than the chat box"): the
/// queue's row at rest is the chip and the room under it, 28 against the box's 36.
pub const CHIP_ROW_H: f32 = 28.0;
/// Under a goal: the room between the tray's last row and the chip, and the chip's inset under the goal's mark.
pub const FOOTER_GAP: f32 = nova_kit::units::sp_3;
pub const FOOTER_X: f32 = nova_kit::units::sp_6;
/// The chip: an icon and "Queued 2" in a quiet rounded label with a hairline, 22 high (the box is 36).
pub const CHIP_H: f32 = 22.0;
/// The opened list: its room over and under its rows (inside its hairline), and the room between it and the chip.
pub const QUEUE_LIST_PAD: f32 = 4.0;
pub const QUEUE_LIST_GAP: f32 = 6.0;

/// Max, Nov 22 (Grok's chat box, then "minimise exactly like the Goals tray"): at rest the queue is one chip at the
/// chat box's left, the queued mark and "Queued 2"; a press opens the list over it, each message with its Steer now,
/// edit and remove, and a second press folds it back.
fn queue_chip(g: &Goal, bare: bool, vs: &ThreadView, view: Entity<ThreadView>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let key = vs.model.key.clone();
    let id = gpui::ElementId::Name(format!("{key}-queue-chip").into());
    let hs = hover_state(id.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    let open = vs.queue_shown();
    let v = view.clone();
    let chip = div()
        .id(id)
        .debug_selector(|| "queue-chip".into())
        .flex_none()
        .h(u(CHIP_H))
        .pl(u(nova_kit::units::sp_4))
        .pr(u(nova_kit::units::sp_5))
        .flex()
        .items_center()
        .gap(u(6.))
        .rounded_full()
        .border(nova_kit::units::hair(1.))
        .border_color(t.border_composer)
        .bg(mix(t.composer.opacity(nova_kit::controls::composer::FILL_ALPHA), t.selected, if open { 1.0 } else { h }))
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .on_click(move |_, _, cx| v.update(cx, |v, cx| v.toggle_queue(cx)))
        .child(icon("queued", QUEUED_ICON, queued_icon_ink(&t)))
        .child(label("Queued", Role::META, t.text1).debug_selector(|| "queue-chip-label".into()))
        .child(label(format!("{}", g.queue.len()), Role::META, t.text3).debug_selector(|| "queue-chip-count".into()));
    let mut col = div().debug_selector(|| "queue-chip-row".into()).flex().flex_col().px(u(if bare { QUEUE_INSET } else { FOOTER_X }));
    if !bare {
        col = col.pt(u(FOOTER_GAP));
    }
    if open {
        let mut list = div()
            .debug_selector(|| "queue-pop".into())
            .mb(u(QUEUE_LIST_GAP))
            .py(u(QUEUE_LIST_PAD))
            .flex()
            .flex_col()
            .rounded(u(nova_kit::units::radius::POPOVER))
            .bg(t.raised)
            .border(nova_kit::units::hair(1.))
            .border_color(t.border_popover);
        for (i, q) in g.queue.iter().enumerate() {
            list = list.child(queue_row(i, q, vs, view.clone(), window, cx));
        }
        col = col.child(list);
    }
    col.child(div().h(u(CHIP_ROW_H)).flex().items_start().child(chip)).into_any_element()
}

/// A dragged queue item: the lifted card follows the pointer.
#[derive(Clone)]
pub struct QueueDrag {
    pub from: usize,
    pub text: SharedString,
}

impl Render for QueueDrag {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        lifted(&self.text, &t)
    }
}

fn lifted(text: &SharedString, t: &Theme) -> Div {
    div()
        .w(u(600.))
        .h(u(QUEUE_ROW_H))
        .px(u(10.))
        .flex()
        .items_center()
        .rounded(u(nova_kit::units::radius::ROW))
        .bg(t.raised)
        .border(nova_kit::units::hair(0.5))
        .border_color(t.border_popover)
        .shadow(vec![gpui::BoxShadow {
            color: gpui::hsla(0., 0., 0., 0.12),
            offset: gpui::point(px(0.), u(6.)),
            blur_radius: u(16.),
            spread_radius: px(0.),
            inset: false,
        }])
        .child(icon("grip", 12., t.text3))
        .child(icon("queued", 12., t.text3).ml(u(8.)))
        .child(label(text.clone(), QUEUE_ROLE, t.text1).ml(u(8.)))
}

pub(crate) fn tool(id: String, glyph: &'static str, f: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let hs = hover_state(gpui::ElementId::Name(format!("{id}-h").into()), window, cx);
    let h = hover_mix(&hs, window, cx);
    let sel = id.clone();
    div()
        .id(gpui::ElementId::Name(id.into()))
        .debug_selector(move || sel)
        .size(u(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(u(nova_kit::units::radius::BUTTON))
        // `selected`, not `hover`: the hover grey is the shelf's own grey and drew nothing.
        .bg(mix(gpui::transparent_black(), t.selected, h))
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        // The row under it opens the goal: a tool's click is its own.
        .on_click(move |_, w, cx| {
            cx.stop_propagation();
            f(w, cx)
        })
        .child(icon(glyph, 13., mix(t.text3, t.text1, h)))
        .into_any_element()
}

fn dashes(g: &Goal, t: &Theme) -> Div {
    let mut d = div().flex().gap(u(4.));
    for s in &g.steps {
        let done = s.state == StepState::Done;
        d = d.child(div().w(u(10.)).h(u(2.5)).rounded(u(nova_kit::units::radius::PILL)).bg(if done { t.text1 } else { t.text3.opacity(0.35) }));
    }
    d
}

/// The goal's title in the tray (it was an off-scale 12.5, smaller than its own
/// steps): a name over its steps at the body size.
pub const TITLE_ROLE: Role = Role::NAME;
/// The least room between the goal bar's dashes (or running step) and its tools.
pub const TOOLS_GAP: f32 = 12.0;
/// A step row in the open tray: body text, so a tool chip in a step is the same 22 px chip as in a message.
pub const STEP_ROLE: Role = Role::BODY;

pub fn render(g: &Goal, open: bool, bare: bool, view_state: &ThreadView, view: Entity<ThreadView>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let key = view_state.model.key.clone();
    let running = !g.paused;
    let current = g.current().map(|s| s.title.clone());
    let editing_title = matches!(view_state.editing, Some((EditTarget::GoalTitle, _)));
    let title: AnyElement = match (&view_state.editing, editing_title) {
        (Some((_, area)), true) => div().w(u(260.)).child(area.clone()).into_any_element(),
        _ => super::refs::inline_label(&g.title, TITLE_ROLE, t.text1, cx),
    };
    let v = view.clone();
    let hs = hover_state(gpui::ElementId::Name(format!("{key}-tray-row-h").into()), window, cx);
    let row_h = hover_mix(&hs, window, cx);
    let opener = v.clone();
    let mut header = div()
        .id(gpui::ElementId::Name(format!("{key}-tray-row").into()))
        .debug_selector(|| "tray-row".into())
        .h(u(HEADER_H))
        .pl(u(18.))
        .pr(u(10.))
        .flex()
        .items_center()
        .rounded_t(u(radius::INPUT))
        .bg(mix(gpui::transparent_black(), t.hover, row_h * 0.6))
        .cursor_pointer()
        .on_hover(row_fade_listener(hs))
        .on_click(move |_, _, cx| opener.update(cx, |v, cx| v.toggle_tray(cx)))
        .overflow_hidden()
        // Owner, Nov 17 walk ("I still don't understand the goal system"): the bar says what it is, a goal icon and
        // the word, before the goal's own title.
        .child(div().flex_none().flex().items_center().gap(u(6.)).mr(u(10.)).debug_selector(|| "tray-eyebrow".into()).child(icon("goal", 14., t.text2)).child(label("Goal", Role::SECONDARY, t.text3)))
        .child(div().min_w(px(0.)).flex_shrink(1.).overflow_hidden().whitespace_nowrap().text_ellipsis().child(title))
        .when(!g.steps.is_empty(), |d| d.child(dashes(g, &t).flex_none().ml(u(12.)).debug_selector(|| "tray-dashes".into())));
    if !open {
        if let Some(step) = current.clone() {
            // In a narrow column the step gives way first, cut with an ellipsis; the count and the tools always show.
            header = header.child(shimmer_text(step, Role::SECONDARY, t.text3, t.text1, running, window, cx).ml(u(8.)).min_w(px(0.)).flex_shrink(1.).whitespace_nowrap().text_ellipsis().debug_selector(|| "tray-step".into()));
        }
    }
    header = header.child(div().flex_1());
    let (a, b, c) = (v.clone(), v.clone(), v.clone());
    // Chats r3 (720): the tools never shrink and keep their gap; the title and the running step give way before them.
    header = header.child(
        div()
            .flex_none()
            .flex()
            .items_center()
            .ml(u(TOOLS_GAP))
            .child(tool(format!("{key}-tray-pause"), if g.paused { "play" } else { "pause" }, move |_, cx| a.update(cx, |v, cx| v.toggle_pause(cx)), window, cx))
            .child(tool(format!("{key}-tray-edit"), "pencil", move |w, cx| b.update(cx, |v, cx| v.edit(EditTarget::GoalTitle, w, cx)), window, cx))
            .child(tool(format!("{key}-tray-stop"), "x", move |_, cx| c.update(cx, |v, cx| v.stop_goal(cx)), window, cx)),
    );

    let mut body = div().flex().flex_col();
    if open {
        for (i, s) in g.steps.iter().enumerate() {
            let glyph: AnyElement = match s.state {
                StepState::Done => icon("check", 12., t.text3).into_any_element(),
                StepState::Running if running => spinner(12., t.text3, window, cx),
                StepState::Running => icon("pause", 12., t.text3).into_any_element(),
                StepState::Waiting => icon("circle", 12., t.text3).into_any_element(),
            };
            let text: AnyElement = match s.state {
                StepState::Done if super::refs::has_refs(&[super::data::Span::Text(s.title.clone())]) => super::refs::inline_label(&s.title, STEP_ROLE, t.text3, cx),
                StepState::Done => label(s.title.clone(), STEP_ROLE, t.text3).line_through().into_any_element(),
                // A shimmer runs over words: a running step's references read as their names.
                StepState::Running => shimmer_text(nova_data::sequence_core::groupchat::plain_refs(&s.title), STEP_ROLE, t.text3, t.text1, running, window, cx).into_any_element(),
                StepState::Waiting => super::refs::inline_label(&s.title, STEP_ROLE, t.text1, cx),
            };
            body = body.child(
                div()
                    .id(gpui::ElementId::Name(format!("{key}-step-{i}").into()))
                    .debug_selector({
                        let k = key.clone();
                        move || format!("{k}-step-{i}")
                    })
                    .h(u(ROW_H))
                    .pl(u(STEP_X))
                    .pr(u(10.))
                    .flex()
                    .items_center()
                    .child(div().w(u(12.)).child(glyph))
                    .child(div().ml(u(8.)).child(text))
                    .child(div().flex_1())
                    .child(face(&s.face, 12., t.fill_tray, &t))
                    .child(label(s.owner.clone(), Role::SECONDARY, t.text3).ml(u(6.))),
            );
        }
    }
    // The queue reads under the goal bar whether the tray is open or shut, and by itself when there is no goal: one
    // chip, the messages in the popover it opens.
    if !g.queue.is_empty() {
        body = body.child(queue_chip(g, bare, view_state, view.clone(), window, cx));
    }
    let height = visible_height(g, open, bare, view_state.queue_shown()) + OVERLAP;
    // The composer's width, a soft fill and no outline: a shelf the composer sits on (owner, Nov 5 2026).
    // Over a docked card the tray is a card of the stack: its own height, round all the way, the stack's gap under it.
    // Under the chat box it tucks its foot (orchestrator, Nov 24 2026).
    let over_card = view_state.docked_question().is_some();
    div()
        .debug_selector(|| "tray-box".into())
        .mb(u(if over_card { super::items::DOCK_GAP } else { -OVERLAP }))
        .h(u(if over_card { height - OVERLAP } else { height }))
        .rounded_t(u(radius::INPUT))
        .when(over_card, |d| d.rounded_b(u(radius::INPUT)))
        .when(!bare, |d| d.bg(t.fill_tray))
        .relative()
        .flex()
        .flex_col()
        .children((!bare).then_some(header))
        .child(body)
        .children((!bare).then(|| super::shelf_edge(16., over_card, &t)))
        .into_any_element()
}

/// T56: how a message sent while the turn runs goes: Steer now (interrupts the turn with it), Queue (after the turn, the
/// default, lit) or Auto (after the turn, then the Pilot goes on by itself, five turns at most).
/// Owner, Nov 19 review 4: three pills on a row were too much, and Queue only named what the row already is. The row
/// offers the one thing a person does to a queued message: send it now. (Auto stays a verb the thread can send.)
pub const SEND_PILLS: [(&str, seq_verb::SendVerb); 1] = [("Steer now", seq_verb::SendVerb::Steer)];
/// Owner, Nov 20 review 6: "Steer now looks iffy, too small". It is a pill in the chat box's own white and hairline
/// now, 26 high in the 32 row, its words in the control's 500 at 13 (review 7, the same day: 600 was "a little bit
/// too bold"; the white pill carries it, not the weight). It was a 22 outline with 12 grey words, which on the
/// tray's grey read as a caption.
/// Round 2 (Nov 22): a quiet text button, its words in the secondary ink with no fill at rest; the fill comes on
/// hover. 20 high in the 24 line.
pub const STEER_H: f32 = 20.0;
const STEER_PAD: f32 = 8.0;
/// R10g (Review 10, "Steer now ... the spacing looks off"): the pill sits as far in from its row's right edge as from
/// its top and bottom, 3 each, so its right edge lines up with the goal rows' trailing words above it. It sat 14 in
/// (the row's 8 and the pills' 6) beside a 3 top and bottom.
pub const STEER_INSET: f32 = (QUEUE_ROW_H - STEER_H) / 2.;
/// R11: the queued row's columns are the chat box's under it: the grip in the shelf's 6 gutter, the queued mark on the
/// chat box's plus (centre 24 in), the words where the chat box's words start (48 in).
pub const QUEUE_INSET: f32 = 6.0;
pub const QUEUE_TEXT_GAP: f32 = 18.0;
/// The queued mark in the muted ink (round 2: "small and muted"); it is a mark beside words, not words.
pub fn queued_icon_ink(t: &Theme) -> gpui::Hsla {
    t.text3
}
use nova_data::seq_shell::chat as seq_verb;

/// Steer now's words: the secondary ink, no pill under them at rest.
pub fn steer_ink(t: &Theme) -> gpui::Hsla {
    t.text2
}

pub(crate) fn send_pills(key: &str, i: usize, view: Entity<ThreadView>, cx: &App) -> AnyElement {
    let t = cx.theme().clone();
    let hover = t.selected;
    let mut row = div().flex().items_center().gap(u(4.));
    for (name, verb) in SEND_PILLS {
        let lit = verb == seq_verb::SendVerb::Queue;
        let v = view.clone();
        row = row.child(
            div()
                .id(gpui::ElementId::Name(format!("{key}-q-{name}-{i}").into()))
                .debug_selector(move || format!("queue-pill-{name}"))
                .flex_none()
                .h(u(STEER_H))
                .px(u(STEER_PAD))
                .flex()
                .items_center()
                .rounded_full()
                // Round 2 (Nov 22): words, not a white pill; the row's fill comes under them on hover only.
                .when(lit, |d| d.bg(t.hover))
                .hover(move |d| d.bg(hover))
                .cursor_pointer()
                .on_click(move |_, _, cx| v.update(cx, |v, cx| v.send_queued(i, verb, cx)))
                .child(label(name, Role::LABEL, if lit { t.text1 } else { steer_ink(&t) })),
        );
    }
    row.into_any_element()
}

fn queue_row(i: usize, q: &SharedString, vs: &ThreadView, view: Entity<ThreadView>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let key = vs.model.key.clone();
    let id = gpui::ElementId::Name(format!("{key}-queue-{i}").into());
    let hs = hover_state(id.clone(), window, cx);
    let forced_hover = vs.forced.queue_hover == Some(i);
    let h = if forced_hover { 1.0 } else { hover_mix(&hs, window, cx) };
    let editing = match &vs.editing {
        Some((EditTarget::Queue(e), area)) if *e == i => Some(area.clone()),
        _ => None,
    };
    let dragged = vs.forced.queue_drag == Some(i);
    if dragged {
        // 103: the lifted card with the drop line above it (the drop target is its own slot).
        return div()
            .relative()
            .h(u(QUEUE_ROW_H))
            .child(div().absolute().left(u(6.)).right(u(6.)).top(u(-1.)).h(u(2.)).bg(t.border_strong))
            .child(div().absolute().left(u(-2.)).right(u(-2.)).top(u(2.)).child(lifted(q, &t).w_full()))
            .into_any_element();
    }
    let text: AnyElement = match editing {
        Some(area) => div().flex_1().child(area).into_any_element(),
        None => super::refs::inline_label(q, QUEUE_ROLE, queued_text_ink(&t), cx),
    };
    let (e, x, drop) = (view.clone(), view.clone(), view.clone());
    let show_tools = h > 0.01;
    div()
        .id(id)
        .debug_selector(move || format!("queue-row-{i}"))
        .h(u(QUEUE_ROW_H))
        .mx(u(QUEUE_INSET))
        .pr(u(STEER_INSET))
        .flex()
        .items_center()
        .rounded(u(nova_kit::controls::menu::ROW_RADIUS))
        // `selected`, not `hover`: the hover grey is the shelf's own grey and drew nothing.
        .bg(mix(gpui::transparent_black(), t.selected, h))
        .on_hover(row_fade_listener(hs))
        .on_drag(QueueDrag { from: i, text: q.clone() }, |d, _, _, cx| cx.new(|_| d.clone()))
        .drag_over::<QueueDrag>(move |s, _, _, cx| s.border_t(u(2.)).border_color(cx.theme().border_strong))
        .on_drop(move |d: &QueueDrag, _, cx| drop.update(cx, |v, cx| v.move_queued(d.from, i, cx)))
        // Plan section 13, M3: the kit's grip, shown while the row is hovered; its room is kept so the row never shifts.
        .child(div().w(u(nova_kit::controls::GRIP)).children(nova_kit::controls::grip(format!("queue-grip-{i}"), h, &t)))
        .child(div().flex_none().w(u(12.)).flex().justify_center().debug_selector(move || format!("queue-icon-{i}")).child(icon("queued", QUEUED_ICON, queued_icon_ink(&t))))
        // A long message ends in dots before the pill; it never draws under it (a narrow column beside a file).
        .child(div().ml(u(QUEUE_TEXT_GAP)).mr(u(8.)).flex_1().min_w(px(0.)).overflow_hidden().whitespace_nowrap().text_ellipsis().debug_selector(move || format!("queue-text-{i}")).child(text))
        // Edit and remove come out under the pointer before the pill, taking their room from the words: the pill is
        // the row's one standing action and never moves under the pointer.
        .when(show_tools, |d| {
            d.child(
                div()
                    .opacity(h)
                    .flex_none()
                    .flex()
                    .gap(u(2.))
                    .mr(u(6.))
                    .child(tool(format!("{key}-q-edit-{i}"), "pencil", move |w, cx| e.update(cx, |v, cx| v.edit(EditTarget::Queue(i), w, cx)), window, cx))
                    .child(tool(format!("{key}-q-del-{i}"), "x", move |_, cx| x.update(cx, |v, cx| v.remove_queued(i, cx)), window, cx)),
            )
        })
        .child(send_pills(&key, i, view.clone(), cx))
        .into_any_element()
}

#[cfg(test)]
mod type_tests {
    use super::*;

    /// The goal's title is on the type scale (whole sizes) and never smaller than its
    /// own steps.
    #[test]
    fn the_goal_title_is_on_the_scale_and_not_under_its_steps() {
        assert_eq!(TITLE_ROLE.size.fract(), 0.0, "a whole size on the scale, not {}", TITLE_ROLE.size);
        assert!(TITLE_ROLE.size >= STEP_ROLE.size, "title {} under its steps {}", TITLE_ROLE.size, STEP_ROLE.size);
    }
}
