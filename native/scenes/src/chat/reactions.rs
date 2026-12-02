//! Reactions on messages (owner, Nov 5 2026: Slack-like). Hovering a message slots out a quiet "add reaction" button at
//! its top right (the kit's hover fade, sliding in from the edge); it opens a small picker with the person's recent
//! emoji, then the three statuses Pilots set. Reactions draw under the message as their emoji and count alone, the
//! person's own count in the mention ink; a click toggles. On real data each toggle is a `reaction` event on the thread (core
//! `toggle_reaction`). A DM with one Pilot takes none (686).

use gpui::{
    div, prelude::FluentBuilder, px, AnyElement, App, Context, Entity, InteractiveElement,
    IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
};
use nova_kit::controls::{fade_listener, hover_mix, hover_state, mix, popover};
use nova_kit::icons::{icon, mark};
use nova_kit::overlays::Tooltip;
use nova_kit::typeface::{label, Role};
use nova_kit::units::sp_3;
use nova_kit::{u, ActiveTheme};

use nova_data::sequence_core::groupchat::STATUS_REACTIONS;

use super::data::{Reaction, REACTIONS};
use super::view::{fade_out, ThreadView};

/// A thread the reaction affordances write to (the DM's `ThreadView`, a peer chat's `PeerView`): `react`
/// toggles `emoji` on item `ix`, `reacting` is the open picker's item, `start_reply` answers the reply
/// affordance where one is drawn.
pub trait Reacts: Sized + 'static {
    fn react(&mut self, ix: usize, emoji: &str, cx: &mut Context<Self>);
    fn reacting(&self) -> Option<usize>;
    fn set_reacting(&mut self, ix: Option<usize>, cx: &mut Context<Self>);
    /// The reply affordance's answer; a view that draws none takes the no-op.
    fn start_reply(&mut self, _ix: usize, _window: &mut Window, _cx: &mut Context<Self>) {}
    /// S1: the Reply in thread affordance's answer (a thread beside the message); none by default.
    fn reply_in_thread(&mut self, _ix: usize, _window: &mut Window, _cx: &mut Context<Self>) {}
    fn threads(&self) -> bool {
        false
    }
    /// Send to: what message `ix` sends (its words and where they came from); `None` draws no button.
    fn send_words(&self, _ix: usize, _cx: &App) -> Option<super::send_to::Payload> {
        None
    }
    /// Copy message (T3 Code's MessageCopyButton): the words message `ix` copies; `None` draws no button.
    fn copy_words(&self, ix: usize, cx: &App) -> Option<String> {
        match self.send_words(ix, cx)? {
            super::send_to::Payload::Text { text, .. } => Some(text).filter(|t| !t.trim().is_empty()),
            _ => None,
        }
    }
}

/// The reply buttons a hovered line offers: none, all the view has (Reply, Reply in thread, Send to, Copy, read from the
/// view), or Reply in thread alone (a people chat's group line).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Replies {
    Off,
    All,
    Thread,
}

impl From<bool> for Replies {
    fn from(all: bool) -> Self {
        if all { Replies::All } else { Replies::Off }
    }
}

/// The message whose words were copied last, and when: its button shows a check for [`COPIED_MS`] (T3 Code).
pub const COPIED_MS: u64 = nova_kit::motion::feedback::COPIED_HOLD.as_millis() as u64;
thread_local! {
    static COPIED: std::cell::Cell<Option<(usize, std::time::Instant)>> = const { std::cell::Cell::new(None) };
}

/// Whether message `ix`'s words were just copied (its button shows the check).
pub fn just_copied(ix: usize) -> bool {
    COPIED.with(|c| c.get()).is_some_and(|(at, when)| at == ix && when.elapsed().as_millis() < u128::from(COPIED_MS))
}

impl Reacts for ThreadView {
    fn react(&mut self, ix: usize, emoji: &str, cx: &mut Context<Self>) {
        ThreadView::react(self, ix, emoji, cx)
    }
    fn reacting(&self) -> Option<usize> {
        self.reacting
    }
    fn set_reacting(&mut self, ix: Option<usize>, cx: &mut Context<Self>) {
        self.reacting = ix;
        cx.notify();
    }
    fn start_reply(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        ThreadView::start_reply(self, ix, window, cx)
    }
    fn reply_in_thread(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.open_thread_panel(ix, None, window, cx)
    }
    fn send_words(&self, ix: usize, _cx: &App) -> Option<super::send_to::Payload> {
        let from = self.model.real.as_ref()?.thread_id;
        let text = self
            .model
            .items
            .get(ix)
            .and_then(super::data::Quote::words)?;
        Some(super::send_to::Payload::Text { from, text })
    }
    /// Any message with words copies them, store-backed or not (copying needs no thread to send to).
    fn copy_words(&self, ix: usize, _cx: &App) -> Option<String> {
        self.model.items.get(ix).and_then(super::data::Quote::words).filter(|t| !t.trim().is_empty())
    }
    /// A reply thread is itself never threaded again (Slack: one level), and a personal DM has no side threads: it is
    /// already one conversation with one Pilot or person (walk 1430, 04).
    fn threads(&self) -> bool {
        self.model.kind != super::data::Kind::Dm
            && self.model
            .real
            .as_ref()
            .map_or(true, |r| r.parent.is_none())
            && !self.model.key.starts_with(super::thread_panel::KEY)
    }
}

/// How many recent emoji lead the picker.
pub const RECENT: usize = 3;

/// The picker's emoji, in order: the person's recent ones, then the statuses not among them.
pub fn picker_emoji(recent: &[SharedString]) -> (Vec<SharedString>, Vec<SharedString>) {
    let recent: Vec<SharedString> = recent.iter().take(RECENT).cloned().collect();
    let common = REACTIONS
        .iter()
        .map(|e| SharedString::from(*e))
        .filter(|e| !recent.contains(e))
        .collect();
    (recent, common)
}

/// The kit's glyph for a status reaction, by core's status name (686: no colour emoji for the statuses, so the scenes
/// never draw U+2705 as text); any other emoji draws as itself.
fn glyph(e: &str) -> Option<&'static str> {
    match STATUS_REACTIONS.iter().find(|(_, s)| *s == e)?.0 {
        "seen" => Some("eye"),
        // The crossed tools, not the lone wrench: at 16 px the wrench reads as a magnifier (686 review).
        "working" => Some("tools"),
        "done" => Some("check"),
        _ => None,
    }
}

/// What a status reaction means, said on hover (826: the tools glyph also means Tools elsewhere); other emoji say nothing.
fn status_tip(e: &str) -> Option<&'static str> {
    match STATUS_REACTIONS.iter().find(|(_, s)| *s == e)?.0 {
        "seen" => Some("Seen"),
        "working" => Some("Working"),
        "done" => Some("Done"),
        _ => None,
    }
}

fn emoji(text: SharedString, size: f32) -> gpui::Div {
    div()
        .flex_none()
        .text_size(u(size))
        .line_height(u(size + 4.))
        .child(text)
}

/// A status as an emoji-like symbol (888: the bare line glyph read thin beside colour emoji): a solid disc the emoji's
/// optical size in the chip's ink, the kit's glyph knocked out of it in `hole`, like a filled system symbol.
fn status(g: &str, disc: f32, glyph: f32, ink: gpui::Hsla, hole: gpui::Hsla) -> gpui::Div {
    nova_kit::centered(disc, disc)
        .rounded_full()
        .bg(ink)
        .child(icon(g, glyph_px(g, glyph), hole))
}

/// A glyph's size in its disc: the tools a pixel larger (899: at 10 px the wrench's ring closed and it read as an X).
fn glyph_px(g: &str, glyph: f32) -> f32 {
    if g == "tools" {
        glyph + 1.
    } else {
        glyph
    }
}

/// The cut-out: white on the accent (the person's own, as filled system symbols draw it in both themes, 899), else the
/// fill behind the disc, so the glyph reads as a hole.
fn hole(_mine: bool, fill: gpui::Hsla) -> gpui::Hsla {
    // BRAND.md 2: the person's own pill is grey now, so its cut-out is the chip's fill like anyone else's.
    fill
}

/// The status disc and its glyph in a pill (beside 13 px emoji) and in a picker cell (beside 17 px emoji).
pub const STATUS_CHIP: (f32, f32) = (14., 10.);
pub const STATUS_PICK: (f32, f32) = (18., 12.);

/// The size of an agent's mark in a reaction pill: the kit's smallest mark, so its box is the box it paints in (888: an
/// 11 px slot under the 14 px floor painted the mark 1.5 px right of and below its slot).
const AGENT_MARK: f32 = nova_kit::marks::paint::MIN_PX;

/// How far a Pilot's ink centre sits from its box centre, in px at `size`: nothing (bm3: a bot
/// mark is painted centred in its box, so the ink centre is the box centre).
pub fn ink_offset(m: nova_kit::Mark, size: f32) -> (f32, f32) {
    let _ = (m, size);
    (0., 0.)
}

/// A reaction's emoji and its count's words (walk r4, owner Nov 28, 46: the count was 12 / 400 in second ink beside a
/// 13 emoji). No frame around them (walk r5, owner Nov 29, 01.png: "It should be just be the icon"): no inset, and the
/// reactions stand apart by their gap.
pub const PILL_EMOJI: f32 = 15.;
pub const PILL_COUNT: Role = Role::CONTROL;
pub const PILL_PAD: f32 = 0.;
pub const PILL_GAP: f32 = 4.;
const ROW_GAP: f32 = 14.;

/// A reaction's fill, edge and count ink at hover `h`: never a fill or a ring (owner, Nov 29, 01.png). Anyone's count
/// is quiet and comes up to the first ink on hover; the person's own count is the mention ink (BRAND 2), so it reads
/// as theirs without a box.
pub fn pill_tone(mine: bool, h: f32, t: &nova_kit::Theme) -> (gpui::Hsla, gpui::Hsla, gpui::Hsla) {
    let none = gpui::transparent_black();
    let ink = if mine { super::refs::mention_ink(t) } else { mix(t.text2, t.text1, h) };
    (none, none, ink)
}

/// A status disc's ink: Done is the ok tone (status colour that carries state), the rest the first ink, so a disc
/// reads as solid as a colour emoji beside it.
pub fn disc_ink(e: &str, t: &nova_kit::Theme) -> gpui::Hsla {
    if e == STATUS_REACTIONS[2].1 {
        t.ok
    } else {
        t.text1
    }
}

/// The pills under a message: each emoji with its count, the person's own in the accent, and the mark of each
/// agent holding it (ticket 463: a Pilot's reaction is visible as a Pilot's); a click toggles it. `held`: the pill a
/// scene holds with its tooltip open (826).
pub fn pills<V: Reacts>(
    ix: usize,
    list: &[Reaction],
    held: Option<usize>,
    view: &Entity<V>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let mut row = div().mt(u(8.)).flex().flex_wrap().gap_x(u(ROW_GAP)).gap_y(u(6.));
    for (i, r) in list.iter().enumerate() {
        let id = gpui::ElementId::Name(format!("reaction-{ix}-{i}").into());
        let hs = hover_state(id.clone(), window, cx);
        let h = hover_mix(&hs, window, cx);
        let (_, _, ink) = pill_tone(r.mine, h, &t);
        let (v, e) = (view.clone(), r.emoji.clone());
        let mine = r.mine;
        let pill = div()
            .flex_none()
            .h(u(super::refs::chip_height(super::refs::CHIP_TEXT)))
            .px(u(PILL_PAD))
            .flex()
            .items_center()
            .gap(u(PILL_GAP));
        let tip = status_tip(&r.emoji);
        // A scene's held tooltip: the kit's, under the pill, where the pointer's would sit.
        let shown = tip.filter(|_| held == Some(i)).map(|s| {
            div()
                .absolute()
                .top_full()
                .left_0()
                .mt(u(4.))
                .debug_selector(move || format!("reaction-{ix}-{i}-tip"))
                .child(gpui::deferred(nova_kit::controls::tooltip(s, cx)).with_priority(nova_kit::units::layer::TIP))
        });
        row = row.child(
            pill.id(id)
                .relative()
                .when_some(tip, |d, s| d.tooltip(Tooltip::text(s)))
                .children(shown)
                .debug_selector(move || {
                    format!("reaction-{ix}-{i}{}", if mine { "-mine" } else { "" })
                })
                .cursor_pointer()
                .on_hover(fade_listener(hs))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    v.update(cx, |v, cx| v.react(ix, &e, cx));
                })
                .child(match glyph(&r.emoji) {
                    Some(g) => status(g, STATUS_CHIP.0, STATUS_CHIP.1, disc_ink(&r.emoji, &t), hole(r.mine, t.bg))
                        .debug_selector(move || format!("reaction-{ix}-{i}-emoji"))
                        .into_any_element(),
                    None => emoji(r.emoji.clone(), PILL_EMOJI)
                        .debug_selector(move || format!("reaction-{ix}-{i}-emoji"))
                        .into_any_element(),
                })
                .child(
                    label(r.count.to_string(), PILL_COUNT, ink)
                    .debug_selector(move || format!("reaction-{ix}-{i}-count")),
                )
                .children(r.agents.iter().enumerate().map(|(j, m)| {
                    // Its ink's centre on the slot's, not its box's (888).
                    let (dx, dy) = ink_offset(*m, AGENT_MARK);
                    mark(*m, AGENT_MARK, &t)
                        .relative()
                        .left(px(-dx))
                        .top(px(-dy))
                        .debug_selector(move || format!("reaction-{ix}-{i}-agent-{j}"))
                })),
        );
    }
    row.into_any_element()
}

/// A message's hover action, this many px tall and wide: the kit's row action (UI-RULES 4), a quiet glyph with no box
/// (Max's walk, Nov 27 17:39, 02, 03 and 18: "five square bordered buttons"; Reason and Grok draw bare icons).
pub const ACTION_H: f32 = 28.0;
const ACTION_W: f32 = 28.0;
/// The glyph inside it, the kit's step glyph (never a smaller one made on the spot).
const ACTION_GLYPH: f32 = 16.0;
/// A lean answer's foot strip for them: the actions and the air between them and the chips over them.
pub const ACTION_STRIP: f32 = ACTION_H + 8.0;
/// The gap between a message's hover actions (owner, Nov 6 2026: the buttons sat too close), on the 8 px grid.
pub const ACTION_GAP: f32 = 8.0;
/// The copy button's tooltip, and what it says once the words are on the clipboard.
pub const COPY_LABEL: &str = "Copy message";
pub const COPIED_LABEL: &str = "Copied";

/// The "add reaction" button that slots out at a hovered message's top right (`h`: the message's hover, 0 to 1), and
/// the picker under it when it is open. `left`: it hangs from its anchor's left edge and slides in from there (a DM
/// Pilot's bubble, the button just right of it); otherwise from the right edge. `reply`: a Reply button sits beside it
/// (a channel's post: owner 23:30Z, reply in the chat box). `react`: the add button and its picker are offered (not in a
/// DM with one Pilot, 686). `picker`: the recent emoji and the picker's opacity (below 1 while it fades out).
#[allow(clippy::too_many_arguments)]
pub fn affordance<V: Reacts>(
    ix: usize,
    h: f32,
    left: bool,
    reply: impl Into<Replies>,
    react: bool,
    picker: Option<(&[SharedString], f32)>,
    view: &Entity<V>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let replies = reply.into();
    let reply = replies == Replies::All;
    let picker = picker.filter(|_| react);
    let open = picker.is_some();
    let h = if open { 1.0 } else { h };
    if h < 0.01 {
        return None;
    }
    let t = cx.theme().clone();
    // Reply's frame with the kit's plus alone (686: no smiling face).
    let button = react.then(|| {
        let id = gpui::ElementId::Name(format!("react-add-{ix}").into());
        let hs = hover_state(id.clone(), window, cx);
        let bh = hover_mix(&hs, window, cx).max(if open { 1. } else { 0. });
        let v = view.clone();
        div()
            .id(id)
            .debug_selector(move || format!("react-add-{ix}"))
            .h(u(ACTION_H))
            .w(u(ACTION_W))
            .flex()
            .items_center()
            .justify_center()
            .rounded(u(7.))
            .bg(mix(gpui::transparent_black(), t.hover, bh))
            .cursor_pointer()
            .on_hover(fade_listener(hs))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                v.update(cx, |v, cx| {
                    let next = (v.reacting() != Some(ix)).then_some(ix);
                    v.set_reacting(next, cx);
                });
            })
            .child(icon("plus", ACTION_GLYPH, mix(t.text3, t.text1, bh)))
    });
    // It slots out from the message's edge as the hover fades in (the kit's hover tween drives both).
    let slot = div().absolute().top(u(-4.)).opacity(h).flex().flex_col();
    let slot = if left {
        slot.left(u(-10. * (1. - h))).items_start()
    } else {
        slot.right(u(-10. * (1. - h))).items_end()
    };
    let reply_button = reply.then(|| {
        let id = gpui::ElementId::Name(format!("reply-{ix}").into());
        let hs = hover_state(id.clone(), window, cx);
        let rh = hover_mix(&hs, window, cx);
        let v = view.clone();
        div()
            .id(id)
            .debug_selector(move || format!("reply-{ix}"))
            .h(u(ACTION_H))
            .w(u(ACTION_W))
            .flex()
            .items_center()
            .justify_center()
            .rounded(u(7.))
            .bg(mix(gpui::transparent_black(), t.hover, rh))
            .cursor_pointer()
            .on_hover(fade_listener(hs))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                v.update(cx, |v, cx| v.start_reply(ix, window, cx));
            })
            .child(icon("corner-down-right", ACTION_GLYPH, mix(t.text3, t.text1, rh)))
    });
    // S1: Reply in thread opens the message's thread beside the conversation (Slack).
    // A view drawing its own lines (it is mid-update) says Thread itself: it cannot be read here.
    let threads = match replies {
        Replies::All => view.read(cx).threads(),
        Replies::Thread => true,
        Replies::Off => false,
    };
    let thread_button = threads.then(|| {
        let id = gpui::ElementId::Name(format!("thread-reply-{ix}").into());
        let hs = hover_state(id.clone(), window, cx);
        let th = hover_mix(&hs, window, cx);
        let v = view.clone();
        div()
            .id(id)
            .debug_selector(move || format!("thread-reply-{ix}"))
            .h(u(ACTION_H))
            .w(u(ACTION_W))
            .flex()
            .items_center()
            .justify_center()
            .rounded(u(7.))
            .bg(mix(gpui::transparent_black(), t.hover, th))
            .cursor_pointer()
            .tooltip(nova_kit::overlays::Tooltip::text("Reply in thread"))
            .on_hover(fade_listener(hs))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                v.update(cx, |v, cx| v.reply_in_thread(ix, window, cx));
            })
            .child(icon("thread-open", ACTION_GLYPH, mix(t.text3, t.text1, th)))
    });
    // Send to: the message's words go quoted into a Pilot's DM or a group chat (pages-share-plan slice 4).
    let send_button = reply
        .then(|| view.read(cx).send_words(ix, cx))
        .flatten()
        .map(|what| {
            let id = gpui::ElementId::Name(format!("send-{ix}").into());
            let hs = hover_state(id.clone(), window, cx);
            let sh = hover_mix(&hs, window, cx);
            let slot = nova_kit::overlays::AnchorSlot::new();
            let at = slot.clone();
            let from = what.from();
            div()
                .id(id)
                .debug_selector(move || format!("send-{ix}"))
                .relative()
                .h(u(ACTION_H))
                .w(u(ACTION_W))
                .flex()
                .items_center()
                .justify_center()
                .rounded(u(7.))
                .bg(mix(gpui::transparent_black(), t.hover, sh))
                .cursor_pointer()
                .tooltip(nova_kit::overlays::Tooltip::text(super::send_to::LABEL))
                .on_hover(fade_listener(hs))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    match &what {
                        // A message's words open the passage sheet: highlight the part to send.
                        super::send_to::Payload::Text { from, text } => {
                            super::send_to::open_passage(text.clone(), *from, window, cx);
                        }
                        _ => {
                            let Some(rect) = at.rect(cx) else { return };
                            super::send_to::open(what.clone(), from, rect, window, cx);
                        }
                    }
                })
                .child(icon("share", ACTION_GLYPH, mix(t.text3, t.text1, sh)))
                .child(slot.probe())
        });
    // Copy message: the words to the clipboard, a check for a moment after (T3 Code's MessageCopyButton, MIT).
    let copy_button = reply.then(|| view.read(cx).copy_words(ix, cx)).flatten().map(|words| {
        let id = gpui::ElementId::Name(format!("copy-{ix}").into());
        let hs = hover_state(id.clone(), window, cx);
        let ch = hover_mix(&hs, window, cx);
        let done = just_copied(ix);
        div()
            .id(id)
            .debug_selector(move || format!("copy-{ix}"))
            .h(u(ACTION_H))
            .w(u(ACTION_W))
            .flex()
            .items_center()
            .justify_center()
            .rounded(u(7.))
            .bg(mix(gpui::transparent_black(), t.hover, ch))
            .cursor_pointer()
            .tooltip(nova_kit::overlays::Tooltip::text(if done { COPIED_LABEL } else { COPY_LABEL }))
            .on_hover(fade_listener(hs))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(words.clone()));
                COPIED.with(|c| c.set(Some((ix, std::time::Instant::now()))));
                window.refresh();
                // The check goes back to the copy glyph once its moment is over.
                let w = window.window_handle();
                cx.spawn(async move |cx| {
                    cx.background_executor().timer(std::time::Duration::from_millis(COPIED_MS + 50)).await;
                    let _ = w.update(cx, |_, window, _| window.refresh());
                })
                .detach();
            })
            .child(icon(if done { "check" } else { "copy" }, ACTION_GLYPH, mix(t.text3, t.text1, ch)))
    });
    let buttons = div()
        .flex()
        .items_center()
        .gap(u(ACTION_GAP))
        .children(copy_button)
        .children(reply_button)
        .children(button)
        .children(thread_button)
        .children(send_button)
        .children(picker.map(|(list, a)| {
            // The picker anchors above the buttons, clear of the message it reacts to (Slack-like).
            div()
                .absolute()
                .bottom_full()
                .when(left, |d| d.left_0())
                .when(!left, |d| d.right_0())
                .child(
                    gpui::deferred(leaving(picker_card(ix, list, view, window, cx, true), a)).with_priority(nova_kit::units::layer::PICKER),
                )
                .into_any_element()
        }));
    let slot = slot.child(buttons);
    Some(slot.into_any_element())
}

/// The picker under a DM bubble: hung from the bubble's foot, its right edge on the bubble's (the bubble's box is the
/// caller's relative parent), at opacity `a` (below 1 while it fades out).
pub fn picker_under<V: Reacts>(
    ix: usize,
    recent: &[SharedString],
    a: f32,
    view: &Entity<V>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    div()
        .absolute()
        .top_full()
        .right_0()
        .child(gpui::deferred(leaving(picker_card(ix, recent, view, window, cx, false), a)).with_priority(nova_kit::units::layer::PICKER))
        .into_any_element()
}

/// The picker as it is drawn at opacity `a`: as it was while open, fading out under a cover once an overlay opened over
/// it.
fn leaving(card: AnyElement, a: f32) -> AnyElement {
    if a >= 1.0 {
        return card;
    }
    fade_out(div().relative().child(card), a).into_any_element()
}

fn picker_card<V: Reacts>(
    ix: usize,
    recent: &[SharedString],
    view: &Entity<V>,
    window: &mut Window,
    cx: &mut App,
    above: bool,
) -> AnyElement {
    let t = cx.theme().clone();
    let (recent, common) = picker_emoji(recent);
    let button = |i: usize, e: SharedString, window: &mut Window, cx: &mut App| {
        let id = gpui::ElementId::Name(format!("react-pick-{ix}-{i}").into());
        let hs = hover_state(id.clone(), window, cx);
        let h = hover_mix(&hs, window, cx);
        let (v, pick) = (view.clone(), e.clone());
        div()
            .id(id)
            .debug_selector(move || format!("react-pick-{ix}-{i}"))
            .when_some(status_tip(&e), |d, s| d.tooltip(Tooltip::text(s)))
            .size(u(30.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(u(7.))
            .bg(mix(gpui::transparent_black(), t.hover, h))
            .cursor_pointer()
            .on_hover(fade_listener(hs))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                v.update(cx, |v, cx| v.react(ix, &pick, cx));
            })
            .child(match glyph(&e) {
                Some(g) => status(
                    g,
                    STATUS_PICK.0,
                    STATUS_PICK.1,
                    t.text2,
                    hole(false, mix(t.raised, t.hover, h)),
                )
                .debug_selector(move || format!("react-pick-{ix}-{i}-emoji"))
                .into_any_element(),
                None => emoji(e, 17.)
                    .debug_selector(move || format!("react-pick-{ix}-{i}-emoji"))
                    .into_any_element(),
            })
            .into_any_element()
    };
    let mut row = div().flex().items_center().gap(u(2.));
    let n = recent.len();
    for (i, e) in recent.into_iter().enumerate() {
        row = row.child(button(i, e, window, cx));
    }
    if n > 0 {
        row = row.child(div().mx(u(4.)).w(px(1.)).h(u(18.)).bg(t.hairline));
    }
    for (i, e) in common.into_iter().enumerate() {
        row = row.child(button(n + i, e, window, cx));
    }
    let close = view.clone();
    popover(cx)
        .id(gpui::ElementId::Name(format!("react-picker-{ix}").into()))
        .debug_selector(move || format!("react-picker-{ix}"))
        .when(above, |d| d.mb(u(6.)))
        .when(!above, |d| d.mt(u(6.)))
        .p(u(sp_3))
        .on_mouse_down_out(move |_, _, cx| close.update(cx, |v, cx| v.set_reacting(None, cx)))
        .child(row)
        .into_any_element()
}

/// The quote above the composer while a reply is being written: a thin bar, "Replying to" its speaker, its first line,
/// and an x that drops it.
pub const REPLY_BAR_H: f32 = 32.0;

pub fn reply_bar(
    q: &super::data::Quote,
    view: Entity<ThreadView>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = cx.theme().clone();
    let id = gpui::ElementId::Name("reply-cancel".into());
    let hs = hover_state(id.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    div()
        .debug_selector(|| "reply-quote".into())
        .h(u(REPLY_BAR_H))
        .pl(u(14.))
        .pr(u(10.))
        .pb(u(6.))
        .bg(t.bg)
        .flex()
        .items_center()
        .gap(u(8.))
        .child(
            div()
                .flex_none()
                .w(u(2.))
                .h(u(16.))
                .rounded(u(1.))
                .bg(t.border_control),
        )
        .child(label(format!("Replying to {}", q.name), Role::SECONDARY, t.text2).flex_none())
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(label(q.text.clone(), Role::SECONDARY, t.text3)),
        )
        .child(
            div()
                .id(id)
                .debug_selector(|| "reply-cancel".into())
                .flex_none()
                .size(u(20.))
                .rounded(u(5.))
                .flex()
                .items_center()
                .justify_center()
                .bg(mix(gpui::transparent_black(), t.hover, h))
                .cursor_pointer()
                .on_hover(fade_listener(hs))
                .on_click(move |_, _, cx| {
                    view.update(cx, |v, cx| {
                        v.replying = None;
                        cx.notify();
                    })
                })
                .child(icon("x", 12., mix(t.text3, t.text1, h))),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::data::toggle_reaction;

    /// Changed contract (686, owner Nov 11: the picker's emoji are the three statuses Pilots set): the recent ones led
    /// the common six; now they lead seen, working and done, less any already among them.
    #[test]
    fn the_picker_leads_with_recent_emoji_then_the_three_statuses() {
        let recent: Vec<SharedString> = vec!["\u{1F680}".into(), "\u{1F440}".into()];
        let (r, c) = picker_emoji(&recent);
        assert_eq!(r, recent);
        assert_eq!(
            c,
            [REACTIONS[1], REACTIONS[2]].map(SharedString::from),
            "the eyes are recent, so not repeated"
        );
        let (r, c) = picker_emoji(&[]);
        assert!(r.is_empty());
        assert_eq!(c, REACTIONS.map(SharedString::from));
        assert_eq!(
            REACTIONS[..2],
            ["\u{1F440}", "\u{1F528}"],
            "seen and working lead, done follows"
        );
    }

    /// 686: the three statuses Pilots set draw as the kit's glyphs (seen the eye, working the kit's tools, done the check),
    /// and the picker offers exactly them, in core's order. Control: any other emoji, or a status's name, maps to nothing
    /// and keeps its own character.
    #[test]
    fn a_status_reaction_draws_the_kits_glyph() {
        let want = [("seen", "eye"), ("working", "tools"), ("done", "check")];
        assert_eq!(
            STATUS_REACTIONS.map(|s| s.0),
            want.map(|w| w.0),
            "core's statuses, in order"
        );
        for ((status, e), (_, g)) in STATUS_REACTIONS.into_iter().zip(want) {
            assert_eq!(glyph(e), Some(g), "{status}");
            assert!(nova_kit::icons::path(g).is_some(), "the kit draws {g}");
        }
        assert_eq!(
            REACTIONS,
            STATUS_REACTIONS.map(|s| s.1),
            "the picker's emoji are the statuses, in order"
        );
        assert_eq!(
            glyph("\u{1F440}"),
            Some("eye"),
            "the eyes a Pilot sets as seen"
        );
        for e in ["\u{1F44D}", "\u{1F680}", "eye", "done"] {
            assert_eq!(glyph(e), None, "the control: {e} keeps its character");
        }
    }

    /// 899: the working glyph draws a pixel larger than the others in its disc (11 px in a pill, 13 in the picker), and
    /// the cut-out is white on the person's own accent disc, the chip's fill on anyone else's, in both themes.
    #[test]
    fn the_working_glyph_is_larger_and_the_cut_out_is_the_chips_fill() {
        assert_eq!(
            (
                glyph_px("tools", STATUS_CHIP.1),
                glyph_px("tools", STATUS_PICK.1)
            ),
            (11., 13.)
        );
        assert_eq!(
            (
                glyph_px("eye", STATUS_CHIP.1),
                glyph_px("check", STATUS_CHIP.1)
            ),
            (10., 10.),
            "the control: seen and done keep 10 px"
        );
        for t in [
            nova_kit::theme::Theme::light(),
            nova_kit::theme::Theme::dark(),
        ] {
            // Contract change (Good Company BRAND.md 2, Nov 19 2026; was white on the accent): your own pill is the
            // selected grey, so its cut-out is the chip's fill too.
            assert_eq!(
                hole(true, t.selected),
                t.selected,
                "your own: the chip's fill"
            );
            assert_eq!(
                hole(false, t.fill),
                t.fill,
                "anyone else's: the chip's fill"
            );
        }
    }

    /// Contract change (walk r5, owner Nov 29, 01.png: "what are these circles around like the reactions? It should be
    /// just be the icon."; was walk r4's bordered pill, "reactions need to be more defined and direct"): a reaction is its
    /// emoji and count alone, no fill and no edge, at rest or hovered. The person's own still reads as theirs by its count
    /// in the mention ink (BRAND 2: links and mentions); anyone's count is quiet and deepens on hover. Done stays the ok
    /// tone, and a status disc's cut-out is the page it stands on.
    #[test]
    fn a_reaction_is_its_icon_and_count_alone_and_your_own_count_is_tinted() {
        for t in [nova_kit::theme::Theme::light(), nova_kit::theme::Theme::dark()] {
            let mention = crate::chat::refs::mention_ink(&t);
            for h in [0., 1.] {
                for mine in [true, false] {
                    let (fill, edge, _) = pill_tone(mine, h, &t);
                    assert_eq!((fill.a, edge.a), (0., 0.), "no fill and no ring (mine {mine}, hover {h})");
                }
            }
            let (_, _, own_ink) = pill_tone(true, 0., &t);
            let (_, _, ink) = pill_tone(false, 0., &t);
            let (_, _, hovered) = pill_tone(false, 1., &t);
            assert_eq!(own_ink, mention, "your own: its count in the mention ink");
            assert_eq!((ink, hovered), (t.text2, t.text1), "anyone's: quiet, the first ink on hover");
            assert_eq!(hole(true, t.bg), t.bg, "the cut-out is the page behind the disc");
            assert_eq!(disc_ink(STATUS_REACTIONS[2].1, &t), t.ok, "Done is the ok tone");
            assert_eq!(disc_ink(STATUS_REACTIONS[0].1, &t), t.text1, "control: Seen's disc is the first ink");
        }
        assert_eq!((PILL_COUNT.size, PILL_COUNT.weight), (13., gpui::FontWeight::MEDIUM), "the count is the kit's control words");
        assert!(PILL_EMOJI >= 15., "the emoji keeps its size");
        assert_eq!(PILL_PAD, 0., "the emoji starts on the message's edge, no inset frame");
    }

    #[test]
    fn a_click_toggles_the_persons_own_reaction() {
        let mut list = vec![Reaction {
            emoji: "\u{1F44D}".into(),
            count: 2,
            mine: false,
            agents: vec![],
        }];
        assert!(toggle_reaction(&mut list, "\u{1F44D}"));
        assert_eq!((list[0].count, list[0].mine), (3, true));
        assert!(!toggle_reaction(&mut list, "\u{1F44D}"));
        assert_eq!((list[0].count, list[0].mine), (2, false));
        assert!(toggle_reaction(&mut list, "\u{1F389}"));
        assert!(!toggle_reaction(&mut list, "\u{1F389}"));
        assert_eq!(list.len(), 1, "an emoji nobody holds any more is gone");
    }
}
