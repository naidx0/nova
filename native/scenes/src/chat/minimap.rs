//! The timeline minimap (T3 Code's `TimelineMinimap`, MIT, T3 Tools Inc.): a thin rail in the thread's left gutter,
//! one short strip per prompt a person sent. The strips of the turns on screen are darker; a strip under the pointer
//! widens with its neighbours and shows the prompt and the opening of its answer; a click scrolls to that prompt.
//! Previous and next chevrons over and under the rail step a turn at a time.

use gpui::{div, prelude::*, px, AnyElement, Context, SharedString};
use nova_kit::controls::Button;
use nova_kit::{label, u, ActiveTheme, Role};

use super::data::{Item, Quote, Who};
use super::view::ThreadView;

/// Fewer prompts than this draw no rail (T3's `TIMELINE_MINIMAP_MIN_ITEMS`).
pub const MIN_ITEMS: usize = 2;
/// The space between two strips, when the rail has room (T3: 8 px).
pub const SPACING: f32 = 8.0;
/// The rail never runs taller than the body less this (T3: `calc(100% - 14.75rem)`), and never shorter than `MIN_H`.
pub const BODY_MARGIN: f32 = 236.0;
pub const MIN_H: f32 = 64.0;
/// The gutter a rail needs beside the chat column to draw at all (T3's persistent gutter: 48 px).
pub const GUTTER: f32 = 48.0;
/// The rail's left edge, its hit strip's width, and a strip's full length and thickness.
pub const LEFT: f32 = 12.0;
pub const HIT_W: f32 = 40.0;
pub const STRIP_W: f32 = 24.0;
pub const STRIP_H: f32 = 2.0;
/// The preview card: its width, its gap from the rail, its padding and radius.
pub const CARD_W: f32 = 320.0;
pub const CARD_GAP: f32 = 8.0;
pub const CARD_PAD: f32 = 12.0;
pub const CARD_RADIUS: f32 = 12.0;
/// The chevrons sit this far over and under the rail.
pub const NAV_GAP: f32 = 6.0;
pub const PREVIOUS: &str = "Previous turn";
pub const NEXT: &str = "Next turn";
/// The answer's opening in the preview, in characters.
pub const REPLY_CHARS: usize = 180;
/// The answer's line pitch in the preview.
pub const LINE: f32 = 20.0;

/// One prompt on the rail: its row in the thread, and the row of the last answer before the next prompt. Their words
/// are read only for the preview (every prompt's words, built on every frame, cost a long thread's keystrokes).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub ix: usize,
    pub reply: Option<usize>,
}

impl Entry {
    /// The prompt's words and its answer's, for the preview.
    pub fn words(&self, items: &[Item]) -> (SharedString, Option<SharedString>) {
        let prompt = items.get(self.ix).and_then(Quote::words).unwrap_or_default();
        (prompt.into(), self.reply.and_then(|r| items.get(r)).and_then(Quote::words).map(Into::into))
    }
}

/// Is item `i` a prompt a person sent (a post by a person, or the person's own bubble in a DM)?
fn is_prompt(i: &Item) -> bool {
    matches!(i, Item::Message { who: Who::Person { .. }, .. } | Item::Bubble { .. })
}

/// Is item `i` a Pilot's answer?
fn is_reply(i: &Item) -> bool {
    matches!(i, Item::Message { who: Who::Pilot(_), .. } | Item::PilotLine { .. })
}

/// The rail's prompts, in order, each with the last answer of its turn (T3's `deriveTimelineMinimapItems`).
pub fn entries(items: &[Item]) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for (ix, item) in items.iter().enumerate() {
        if is_prompt(item) {
            out.push(Entry { ix, reply: None });
        } else if is_reply(item) {
            if let Some(last) = out.last_mut() {
                last.reply = Some(ix);
            }
        }
    }
    out
}

/// The rail's height for `n` strips in a body `body_h` tall (T3's `resolveTimelineMinimapHeightStyle`).
pub fn rail_height(n: usize, body_h: f32) -> f32 {
    let natural = (n.saturating_sub(1) as f32 * SPACING).max(1.0);
    natural.min((body_h - BODY_MARGIN).max(MIN_H))
}

/// Strip `k` of `n`: its top as a share of the rail (0 at the top, 1 at the bottom).
pub fn top_share(k: usize, n: usize) -> f32 {
    if n <= 1 {
        return 0.0;
    }
    k.min(n - 1) as f32 / (n - 1) as f32
}

/// How much of a strip's length shows at `distance` strips from the one under the pointer (T3's fisheye).
pub fn fisheye(distance: Option<usize>) -> f32 {
    match distance {
        Some(0) => 1.0,
        Some(1) => 0.667,
        Some(2) => 0.417,
        _ => 0.333,
    }
}

/// How many strips a rail `rail_h` tall draws for `n` prompts: one per prompt while they sit a strip's thickness
/// apart or more; past that the strips would overlap into one bar, so it draws one per `STRIP_H` of rail instead (a
/// long thread's thousands of strips cost every frame, a keystroke included, 20 ms).
pub fn strip_count(n: usize, rail_h: f32) -> usize {
    n.min(((rail_h / STRIP_H) as usize).max(MIN_ITEMS))
}

/// The prompts strip `k` of `strips` stands for, out of `n`: an even share, in order, every prompt in exactly one.
pub fn strip_prompts(k: usize, strips: usize, n: usize) -> std::ops::Range<usize> {
    k * n / strips..(k + 1) * n / strips
}

/// The turn being read: the first prompt on screen, else the turn whose prompt is above the screen
/// (T3's `resolveTimelineMinimapCurrentIndex`). `shown[k]`: turn `k` has a row on screen; `above[k]`: its prompt is
/// above the screen.
pub fn current(shown: &[bool], above: &[bool]) -> Option<usize> {
    shown.iter().position(|s| *s).or_else(|| above.iter().rposition(|a| *a))
}

/// The answer's opening, cut at a word with "…".
fn opening(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= REPLY_CHARS {
        return flat;
    }
    let cut: String = flat.chars().take(REPLY_CHARS).collect();
    let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(head, _)| head).to_string();
    format!("{cut}…")
}

impl ThreadView {
    /// Scrolls the thread to prompt row `ix`, its top at the body's top.
    pub fn jump_to_prompt(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.list.scroll_to(gpui::ListOffset { item_ix: ix, offset_in_item: px(0.) });
        self.minimap_hover = None;
        cx.notify();
    }

    /// Which turns have a row on screen and which prompts are above it, from the list's last layout.
    fn minimap_seen(&self, es: &[Entry]) -> (Vec<bool>, Vec<bool>) {
        let len = self.model.items.len();
        let mut shown = Vec::with_capacity(es.len());
        let mut above = Vec::with_capacity(es.len());
        for (k, e) in es.iter().enumerate() {
            let end = es.get(k + 1).map_or(len, |n| n.ix).max(e.ix + 1);
            let last_above = self.list.item_is_above_viewport(end - 1).unwrap_or(false);
            let first_below = self.list.item_is_below_viewport(e.ix).unwrap_or(true);
            shown.push(!last_above && !first_below);
            above.push(self.list.item_is_above_viewport(e.ix).unwrap_or(false));
        }
        (shown, above)
    }

    /// The rail, when the thread has two prompts or more and the gutter has room for it; `body` is the thread's
    /// bounds from the last frame and `inset` the bottom stack's height.
    pub(crate) fn minimap(&self, body: gpui::Bounds<gpui::Pixels>, inset: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        // A DM or a group chat is a conversation (BRAND.md 10, Instagram and X DMs): no rail of prompts.
        if self.model.kind.direct() {
            return None;
        }
        let es = entries(&self.model.items);
        let n = es.len();
        let zoom = f32::from(u(1.0));
        let (w, h) = (f32::from(body.size.width) / zoom, f32::from(body.size.height) / zoom - inset);
        // A coding thread's column is wider (800), so its gutter is narrower.
        let column = if self.coding { nova_kit::units::CODING_COLUMN } else { nova_kit::units::CHAT_COLUMN };
        let gutter = (w - column) / 2.0;
        if n < MIN_ITEMS || gutter < GUTTER || h <= 0.0 {
            return None;
        }
        let t = cx.theme().clone();
        let rail_h = rail_height(n, h);
        let strips_n = strip_count(n, rail_h);
        let slot = rail_h / (strips_n - 1) as f32;
        let (shown, above) = self.minimap_seen(&es);
        let now = current(&shown, &above);
        let at_end = self.follows_tail();
        let hover = self.minimap_hover.filter(|k| *k < strips_n);
        // A handle shows only on hover (DECISIONS, Motion): at rest the rail is its hit strip alone.
        let over = self.minimap_over || hover.is_some();
        let me = cx.entity().downgrade();
        let strips = (0..strips_n).map(|k| {
            let share = strip_prompts(k, strips_n, n);
            let e = &es[share.start];
            let distance = hover.map(|a| a.abs_diff(k));
            let fill = if distance == Some(0) { t.text2.opacity(0.6) } else { t.text2.opacity(0.25) };
            let lit = shown[share].iter().any(|s| *s);
            let ix = e.ix;
            let (enter, press) = (me.clone(), me.clone());
            div()
                .id(("minimap-strip", k))
                .debug_selector(move || format!("minimap-strip-{k}"))
                .absolute()
                .left_0()
                .top(u(top_share(k, strips_n) * rail_h - slot.min(SPACING) / 2.0))
                .w(u(HIT_W))
                .h(u(slot.min(SPACING)))
                .flex()
                .items_center()
                .cursor_pointer()
                .on_hover(move |on, _, cx| {
                    enter
                        .update(cx, |v, cx| {
                            let next = if *on { Some(k) } else { v.minimap_hover.filter(|h| *h != k) };
                            if v.minimap_hover != next {
                                v.minimap_hover = next;
                                cx.notify();
                            }
                        })
                        .ok();
                })
                .on_click(move |_, _, cx| {
                    press.update(cx, |v, cx| v.jump_to_prompt(ix, cx)).ok();
                })
                .when(over, |d| {
                    d.child(
                        div()
                            .debug_selector(move || format!("minimap-mark-{k}"))
                            .w(u(STRIP_W * fisheye(distance)))
                            .h(u(STRIP_H))
                            .rounded_full()
                            .bg(if lit { t.text1.opacity(0.55) } else { fill }),
                    )
                })
        });
        // The card open as an overlay opened fades out where it stood.
        let leaving = self.closing.and_then(|c| c.minimap.map(|k| (k, c.pose.alpha()))).filter(|(k, _)| hover.is_none() && *k < strips_n);
        let card = hover.map(|k| (k, 1.0)).or(leaving).and_then(|(k, a)| es.get(strip_prompts(k, strips_n, n).start).map(|e| (k, a, e))).map(|(k, a, e)| {
            let (prompt, reply) = e.words(&self.model.items);
            let card = div()
                .debug_selector(|| "minimap-preview".into())
                .absolute()
                .left(u(HIT_W + CARD_GAP))
                .top(u(top_share(k, strips_n) * rail_h - CARD_PAD - 10.0))
                .w(u(CARD_W))
                .p(u(CARD_PAD))
                .rounded(u(CARD_RADIUS))
                .bg(t.raised)
                .border(nova_kit::units::hair(0.5))
                .border_color(t.border_popover)
                .shadow(t.shadow_popover())
                .flex()
                .flex_col()
                .gap(u(4.))
                .child(nova_kit::typeface::clip_fill(label(
                    if prompt.is_empty() { SharedString::from("Message") } else { prompt },
                    Role::BODY,
                    t.text1,
                )))
                .children(reply.map(|r| {
                    label(SharedString::from(opening(&r)), Role::SECONDARY, t.text2)
                        .whitespace_normal()
                        .line_height(u(LINE))
                }));
            super::view::fade_out(card, a)
        });
        let previous = now.and_then(|c| c.checked_sub(1)).map(|k| es[k].ix);
        let next = now.filter(|_| !at_end).and_then(|c| es.get(c + 1)).map(|e| e.ix);
        let nav = |id: &'static str, glyph: &'static str, tip: &'static str, to: Option<usize>| {
            let go = me.clone();
            let mut b = Button::icon_only(id, glyph).icon_size(12.).on_click(move |_, _, cx| {
                if let Some(ix) = to {
                    go.update(cx, |v, cx| v.jump_to_prompt(ix, cx)).ok();
                }
            });
            if to.is_none() {
                b = b.disabled();
            }
            div()
                .id(SharedString::from(format!("{id}-tip")))
                .debug_selector(move || id.into())
                .tooltip(nova_kit::overlays::Tooltip::text(tip))
                .child(b)
        };
        let up = nav("minimap-previous", "chevron-up", PREVIOUS, previous);
        let down = nav("minimap-next", "chevron-down", NEXT, next);
        let hovered = cx.entity().downgrade();
        Some(
            div()
                .id("minimap")
                .debug_selector(|| "minimap".into())
                .absolute()
                .left(u(LEFT))
                .top(u(((h - rail_h) / 2.0).max(0.0)))
                .w(u(HIT_W))
                .h(u(rail_h))
                .on_hover(move |on, _, cx| {
                    hovered
                        .update(cx, |v, cx| {
                            if v.minimap_over != *on {
                                v.minimap_over = *on;
                                cx.notify();
                            }
                        })
                        .ok();
                })
                .children(strips)
                .when(over, |d| {
                    d.child(div().absolute().left_0().bottom(u(rail_h + NAV_GAP)).child(up))
                        .child(div().absolute().left_0().top(u(rail_h + NAV_GAP)).child(down))
                })
                // Over the rows' own layered marks (a Pilot's avatar paints late): the card is display only.
                .children(card.map(|c| gpui::deferred(c).with_priority(nova_kit::units::layer::PICKER)))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(words: &str) -> Item {
        Item::Bubble { text: words.into(), attachment: None, screenshot: false, id: None, reactions: vec![], quote: None, spans: vec![] }
    }

    fn pilot(words: &str) -> Item {
        Item::PilotLine {
            mark: nova_kit::icons::Mark::Lead,
            text: words.into(),
            citations: vec![],
            question: None,
            id: None,
            reactions: vec![],
        }
    }

    #[test]
    fn each_prompt_is_a_strip_with_its_turns_last_answer() {
        let items = vec![
            pilot("hello before anyone asked"),
            person("first ask"),
            pilot("thinking"),
            pilot("first answer"),
            person("second ask"),
        ];
        let es = entries(&items);
        assert_eq!(es.len(), 2, "an answer with no prompt before it makes no strip");
        // The words are read for the preview only (the entry keeps rows); what it shows is unchanged.
        let words = |k: usize| es[k].words(&items);
        assert_eq!((es[0].ix, words(0).0.as_ref(), words(0).1.as_deref()), (1, "first ask", Some("first answer")));
        assert_eq!((es[1].ix, words(1).1.as_deref()), (4, None));
    }

    #[test]
    fn the_rail_spaces_strips_eight_apart_until_the_body_runs_out() {
        assert_eq!(rail_height(2, 900.0), 8.0);
        assert_eq!(rail_height(11, 900.0), 80.0);
        assert_eq!(rail_height(500, 900.0), 900.0 - BODY_MARGIN, "a long thread fills the body less its margin");
        assert_eq!(rail_height(500, 100.0), MIN_H, "never shorter than the floor");
        assert_eq!((top_share(0, 5), top_share(4, 5), top_share(2, 5)), (0.0, 1.0, 0.5));
        assert_eq!(fisheye(Some(0)), 1.0);
        assert!(fisheye(Some(1)) > fisheye(Some(2)) && fisheye(Some(2)) > fisheye(None));
    }

    #[test]
    fn a_long_thread_draws_a_strip_per_strip_of_rail_and_each_prompt_has_one() {
        assert_eq!(strip_count(40, 312.0), 40, "prompts a strip apart or more: one strip each");
        assert_eq!(strip_count(2000, 664.0), 332, "thousands: one per STRIP_H of rail");
        for (n, strips) in [(40, 40), (2000, 332), (333, 332), (7, 2)] {
            let mut next = 0;
            for k in 0..strips {
                let share = strip_prompts(k, strips, n);
                assert!(!share.is_empty() && share.start == next, "strip {k} of {strips} for {n}: {share:?} after {next}");
                next = share.end;
            }
            assert_eq!(next, n, "every one of {n} prompts on a strip");
        }
    }

    #[test]
    fn the_current_turn_is_the_first_on_screen_else_the_one_being_read() {
        assert_eq!(current(&[false, true, true], &[true, false, false]), Some(1));
        assert_eq!(current(&[false, false, false], &[true, true, false]), Some(1), "a long answer: its prompt is above");
        assert_eq!(current(&[false, false], &[false, false]), None);
    }

    #[test]
    fn the_preview_cuts_a_long_answer_at_a_word() {
        let long = "word ".repeat(100);
        let cut = opening(&long);
        assert!(cut.ends_with('…') && cut.chars().count() <= REPLY_CHARS + 1, "{cut}");
        assert_eq!(opening("short\n  answer"), "short answer");
    }
}

#[cfg(test)]
mod view_tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};

    fn frame(cx: &mut VisualTestContext) {
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    /// Review of the Nov 28 shots (after-102-light: a stray "=" right of the sidebar, mid page): the rail's strips draw
    /// nothing at rest, as a handle shows only on hover (DECISIONS, Motion); the pointer on the rail shows them.
    #[gpui::test]
    fn the_rails_strips_show_only_while_the_pointer_is_on_it(cx: &mut TestAppContext) {
        cx.update(nova_kit::init);
        let model = super::super::data::ChatSource::thread(&super::super::data::Fixtures, "site-launch");
        let (_view, cx) = cx.add_window_view(|_, cx| ThreadView::new(model, cx));
        cx.simulate_resize(gpui::size(px(1440.), px(900.)));
        cx.run_until_parked();
        frame(cx);
        frame(cx);
        let first = cx.debug_bounds("minimap-strip-0").expect("the strip's hit area is there at rest");
        assert!(cx.debug_bounds("minimap-mark-0").is_none(), "no strip is drawn at rest");
        cx.simulate_mouse_move(first.center(), None, gpui::Modifiers::none());
        cx.run_until_parked();
        frame(cx);
        assert!(cx.debug_bounds("minimap-mark-0").is_some(), "the pointer on the rail shows its strips");
    }

    /// The rail in a thread with two prompts: a strip per prompt, the hovered one previews its words, a click scrolls
    /// the thread to that prompt.
    #[gpui::test]
    fn the_minimap_previews_a_prompt_and_jumps_to_it(cx: &mut TestAppContext) {
        cx.update(nova_kit::init);
        let model = super::super::data::ChatSource::thread(&super::super::data::Fixtures, "site-launch");
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(model, cx));
        cx.simulate_resize(gpui::size(px(1440.), px(900.)));
        cx.run_until_parked();
        frame(cx);
        frame(cx);
        let es = view.read_with(cx, |v, _| entries(&v.model.items));
        assert!(es.len() >= MIN_ITEMS, "the fixture has prompts: {es:?}");
        assert!(cx.debug_bounds("minimap").is_some(), "the rail draws in the gutter");
        assert!(cx.debug_bounds("minimap-preview").is_none());
        let first = cx.debug_bounds("minimap-strip-0").expect("the first strip");
        cx.simulate_mouse_move(first.center(), None, gpui::Modifiers::none());
        cx.run_until_parked();
        frame(cx);
        assert_eq!(view.read_with(cx, |v, _| v.minimap_hover), Some(0));
        assert!(cx.debug_bounds("minimap-preview").is_some(), "hovering a strip previews its prompt");
        assert!(cx.debug_bounds("minimap-previous").is_some(), "the chevrons show while the pointer is on the rail");
        // Scrolled to the tail, then the first strip's click brings its prompt to the top.
        view.update(cx, |v, _| v.list.scroll_to(gpui::ListOffset { item_ix: v.model.items.len() - 1, offset_in_item: px(0.) }));
        frame(cx);
        assert_ne!(view.read_with(cx, |v, _| v.list.logical_scroll_top().item_ix), es[0].ix, "control: not on the prompt yet");
        cx.simulate_click(first.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        frame(cx);
        assert_eq!(view.read_with(cx, |v, _| v.list.logical_scroll_top().item_ix), es[0].ix, "the click scrolled to the prompt");
    }

    /// A thread with a thousand prompts: the rail draws one strip per strip's thickness of rail, not one per prompt (a
    /// strip each laid out every frame cost a keystroke 20 ms at 2,000 prompts); its last strip still sits at the rail's
    /// foot, and hovering it previews a prompt of its share.
    #[gpui::test]
    fn a_thousand_prompts_draw_no_more_strips_than_the_rail_holds(cx: &mut TestAppContext) {
        cx.update(nova_kit::init);
        let model = super::super::data::ChatSource::thread(&super::super::data::Fixtures, "site-launch");
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(model, cx));
        cx.simulate_resize(gpui::size(px(1440.), px(900.)));
        let ask = |i: usize| Item::Bubble { text: format!("ask {i}").into(), attachment: None, screenshot: false, id: None, reactions: vec![], quote: None, spans: vec![] };
        view.update(cx, |v, _| {
            v.model.items = (0..1000).map(ask).collect();
            v.list.reset(v.model.items.len());
        });
        cx.run_until_parked();
        frame(cx);
        frame(cx);
        let rail = cx.debug_bounds("minimap").expect("the rail draws");
        let drawn = (0..1000).take_while(|k| cx.debug_bounds(Box::leak(format!("minimap-strip-{k}").into_boxed_str())).is_some()).count();
        let room = (f32::from(rail.size.height) / f32::from(u(STRIP_H))) as usize;
        assert!(drawn >= MIN_ITEMS && drawn <= room, "{drawn} strips on a rail with room for {room}");
        assert!(drawn < 1000, "control: fewer strips than prompts: {drawn}");
        let last = cx.debug_bounds(Box::leak(format!("minimap-strip-{}", drawn - 1).into_boxed_str())).expect("the last strip");
        assert!((f32::from(last.center().y) - f32::from(rail.bottom())).abs() <= 1.0, "the last strip at the rail's foot: {last:?} {rail:?}");
        cx.simulate_mouse_move(last.center(), None, gpui::Modifiers::none());
        cx.run_until_parked();
        frame(cx);
        assert_eq!(view.read_with(cx, |v, _| v.minimap_hover), Some(drawn - 1));
        assert!(cx.debug_bounds("minimap-preview").is_some(), "the strip previews a prompt of its share");
    }

    /// A DM with a person is a conversation, not a run of prompts: no rail, however many messages (the same messages in
    /// a channel draw one).
    #[gpui::test]
    fn a_dm_draws_no_rail(cx: &mut TestAppContext) {
        cx.update(nova_kit::init);
        let items = || (0..40).map(|i| if i % 2 == 0 { Item::bubble(&format!("ask {i}")) } else { Item::message(super::super::data::Who::priya(), "10:12", vec![super::super::data::Span::Text(format!("reply {i}").into())]) }).collect::<Vec<_>>();
        for (model, rail) in [(super::super::data::dm("Priya Shah", items()), false), (super::super::data::ChatSource::thread(&super::super::data::Fixtures, "site-launch"), true)] {
            let model = super::super::data::ThreadModel { items: items(), ..model };
            let (_view, cx) = cx.add_window_view(|_, cx| ThreadView::new(model, cx));
            cx.simulate_resize(gpui::size(px(1440.), px(900.)));
            cx.run_until_parked();
            frame(cx);
            frame(cx);
            assert_eq!(cx.debug_bounds("minimap").is_some(), rail, "rail drawn in the {} thread", if rail { "channel" } else { "DM" });
        }
    }

    /// A narrow thread (a pane beside it) has no gutter: no rail over the messages.
    #[gpui::test]
    fn a_thread_with_no_gutter_draws_no_rail(cx: &mut TestAppContext) {
        cx.update(nova_kit::init);
        let model = super::super::data::ChatSource::thread(&super::super::data::Fixtures, "site-launch");
        let (_view, cx) = cx.add_window_view(|_, cx| ThreadView::new(model, cx));
        cx.simulate_resize(gpui::size(px(nova_kit::units::CHAT_COLUMN + 40.), px(900.)));
        cx.run_until_parked();
        frame(cx);
        frame(cx);
        assert!(cx.debug_bounds("minimap").is_none());
    }
}
