//! Fluid motion (B1): what still snapped in a chat moves on the kit's tokens. A tool group's rows fold open and shut
//! (`present::fold`), the Scroll to end and New messages pills fade in and out and their jump glides to the newest line
//! (`ease::JUMP`), a stage's new word sweeps in on the cached view's stage rather than redrawing the whole thread, and a
//! toggle inside one row leaves the reader where they were. Each lands at once under reduced motion and asks for no
//! frame once it rests.
#![cfg(test)]
use std::time::{Duration, Instant};

use gpui::{point, px, size, AppContext, Bounds, Entity, IntoElement, Modifiers, ParentElement, Pixels, Render, ScrollDelta, ScrollEvent, Styled, TestAppContext, VisualTestContext};
use nova_kit::icons::Mark;
use nova_kit::motion::{self, set_virtual_now};
use nova_kit::MarkState;

use super::data::{self, spans, ChatSource, Item, Who};
use super::view::ThreadView;

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
}

/// One frame with the clock where it is, everything drawn again.
fn draw(vcx: &mut VisualTestContext) {
    vcx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    });
    vcx.run_until_parked();
}

/// The frames the last draw asked for, delivered: how many there were.
fn asked(vcx: &mut VisualTestContext) -> usize {
    vcx.update(|w, cx| w.simulate_next_frame(cx))
}

/// The clock moves on 50 ms a frame until a frame asks for no other.
fn settle(vcx: &mut VisualTestContext, t: &mut Instant) {
    for _ in 0..60 {
        *t += Duration::from_millis(50);
        set_virtual_now(Some(*t));
        draw(vcx);
        if asked(vcx) == 0 {
            return;
        }
    }
    panic!("the thread never came to rest");
}

fn at(vcx: &mut VisualTestContext, sel: impl Into<String>) -> Option<Bounds<Pixels>> {
    vcx.debug_bounds(Box::leak(sel.into().into_boxed_str()))
}

fn h(b: Bounds<Pixels>) -> f32 {
    f32::from(b.size.height)
}

fn coding(cx: &mut TestAppContext) -> (Entity<ThreadView>, &mut VisualTestContext) {
    init(cx);
    let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
    view.update(vcx, |v, _| v.coding = true);
    vcx.simulate_resize(size(px(1280.), px(800.)));
    (view, vcx)
}

fn live_turn(v: &mut ThreadView, events: &[serde_json::Value], cx: &mut gpui::Context<ThreadView>) {
    let mark = Mark::Lead;
    v.set_items(vec![Item::bubble("Keep the email when the password is wrong."), Item::Thinking { mark, state: MarkState::Thinking, label: "Thinking".into(), subs: vec![] }]);
    let mut b = super::real::Builder::new(v.model.kind.direct(), mark);
    b.live = true;
    v.live = Some(b);
    for e in events {
        v.demo_event(e.clone(), cx);
    }
}

fn think(text: &str) -> serde_json::Value {
    serde_json::json!({ "type": "thinking", "text": text })
}

fn ran(cmd: &str, id: &str, status: &str) -> serde_json::Value {
    serde_json::json!({ "type": "step", "kind": "term", "label": "Ran", "target": cmd, "status": status, "id": id })
}

fn read(path: &str) -> serde_json::Value {
    serde_json::json!({ "type": "step", "kind": "read", "label": "Read", "target": path, "status": "done" })
}

fn run_ix(view: &Entity<ThreadView>, vcx: &mut VisualTestContext) -> usize {
    view.read_with(vcx, |v, _| v.model.items.iter().position(|i| matches!(i, Item::Message { work: Some(_), .. } | Item::Activity { .. }))).expect("the run's row")
}

/// A tool group ("Ran 2 commands") opened on the first frame with all of its rows and shut the same way. Its rows now
/// fold open and shut on the size spring with the content fading, as the run's own "Worked for" fold does: part way 60
/// ms in, whole once it rests, and no frame asked after that. Under reduced motion it opens at once.
#[gpui::test]
fn a_tool_group_folds_open_and_shut(cx: &mut TestAppContext) {
    let (view, vcx) = coding(cx);
    let mut t = Instant::now();
    set_virtual_now(Some(t));
    let events = [think("Reading the form first."), read("src/signup/SignupForm.tsx"), think("Now the tests and the lint."), ran("npm test", "t1", "done"), ran("npm run lint", "t2", "done")];
    view.update(vcx, |v, cx| live_turn(v, &events, cx));
    draw(vcx);
    view.update(vcx, |v, cx| v.end_turn(cx));
    settle(vcx, &mut t);
    let ix = run_ix(&view, vcx);
    view.update(vcx, |v, cx| v.toggle_activity(ix, cx));
    settle(vcx, &mut t);
    let group = at(vcx, format!("step-group-{ix}-3")).expect("control: the opened run shows the commands' group");
    let (rows, first) = (format!("step-group-rows-{ix}-3"), format!("step-row-{ix}-3"));
    assert!(at(vcx, &first).is_none(), "control: the group stands closed");

    vcx.simulate_click(group.center(), Modifiers::none());
    draw(vcx);
    set_virtual_now(Some(t + Duration::from_millis(60)));
    draw(vcx);
    let mid = h(at(vcx, &rows).expect("the group's rows fold open in a box of their own"));
    assert!(at(vcx, &first).is_some(), "its rows are drawn while it opens");
    settle(vcx, &mut t);
    let whole = h(at(vcx, &rows).expect("the open group's rows"));
    assert!(whole > 20.0, "control: open, the rows have their height ({whole})");
    assert!(mid > 1.0 && mid < whole - 1.0, "60 ms in it is part way open, not whole at once: {mid} of {whole}");

    let group = at(vcx, format!("step-group-{ix}-3")).expect("the group row");
    vcx.simulate_click(group.center(), Modifiers::none());
    draw(vcx);
    set_virtual_now(Some(t + Duration::from_millis(60)));
    draw(vcx);
    let closing = h(at(vcx, &rows).expect("the rows' box"));
    assert!(closing > 1.0 && closing < whole - 1.0, "60 ms in it is part way shut: {closing} of {whole}");
    assert!(at(vcx, &first).is_some(), "its rows draw until it has shut");
    settle(vcx, &mut t);
    assert!(at(vcx, &first).is_none() && at(vcx, &rows).is_none_or(|b| h(b) < 1.0), "shut once it rests");

    vcx.update(|_, cx| cx.set_reduce_motion(true));
    let group = at(vcx, format!("step-group-{ix}-3")).expect("the group row");
    vcx.simulate_click(group.center(), Modifiers::none());
    draw(vcx);
    draw(vcx);
    let now = h(at(vcx, &rows).expect("the open rows"));
    assert!((now - whole).abs() < 1.0, "less motion: whole on its first frames ({now} of {whole})");
    // The row's hover wash still fades under reduced motion: the thread comes to rest once it has.
    settle(vcx, &mut t);
    vcx.update(|_, cx| cx.set_reduce_motion(false));
    set_virtual_now(None);
}

/// A thread long enough to scroll, on its tail.
fn long(cx: &mut TestAppContext) -> (Entity<ThreadView>, &mut VisualTestContext) {
    init(cx);
    let (view, vcx) = cx.add_window_view(|_, cx| {
        let mut v = ThreadView::new(data::source(cx).thread("site-launch"), cx);
        v.set_items((0..80).map(|i| Item::message(if i % 2 == 0 { Who::priya() } else { Who::me() }, "11:42", spans(&format!("Message {i}")))).collect());
        v
    });
    vcx.simulate_resize(size(px(1280.), px(800.)));
    (view, vcx)
}

fn scroll_up(view: &Entity<ThreadView>, vcx: &mut VisualTestContext) {
    let c = view.read_with(vcx, |v, _| v.list.viewport_bounds().center());
    vcx.simulate_event(ScrollEvent { position: c, delta: ScrollDelta::Pixels(point(px(0.), px(1600.))), ..Default::default() });
    draw(vcx);
}

/// How far down the list is, and how far it goes.
fn depth(view: &Entity<ThreadView>, vcx: &mut VisualTestContext) -> (f32, f32) {
    view.read_with(vcx, |v, _| (f32::from(v.list.scroll_px_offset_for_scrollbar().y).abs(), f32::from(v.list.max_offset_for_scrollbar().y)))
}

/// The quiet Scroll to end pill popped in and out in one frame, and its press cut to the tail. It rises into place as it
/// fades in, and its press glides the thread down on `ease::JUMP` while the pill fades out; at rest nothing asks for a
/// frame. Under reduced motion it is in place at once and the press lands on the tail at once.
#[gpui::test]
fn the_scroll_to_end_pill_fades_in_and_out_and_its_jump_glides(cx: &mut TestAppContext) {
    let (view, vcx) = long(cx);
    let mut t = Instant::now();
    set_virtual_now(Some(t));
    settle(vcx, &mut t);
    assert!(at(vcx, "scroll-to-end-pill").is_none(), "control: on the tail, no pill");
    scroll_up(&view, vcx);
    let first = at(vcx, "scroll-to-end-pill").expect("up the thread, the pill comes in");
    settle(vcx, &mut t);
    let rest = at(vcx, "scroll-to-end-pill").expect("the pill at rest");
    assert!(first.top() > rest.top() + px(1.), "it rises into place rather than popping: {first:?} then {rest:?}");

    let (from, max) = depth(&view, vcx);
    assert!(max - from > 200.0, "control: well up the thread ({from} of {max})");
    vcx.simulate_click(rest.center(), Modifiers::none());
    draw(vcx);
    set_virtual_now(Some(t + motion::ease::TOAST_OUT.dur / 2));
    draw(vcx);
    assert!(at(vcx, "scroll-to-end-pill").is_some(), "the pill fades out as the thread starts down, it is not cut");
    set_virtual_now(Some(t + motion::ease::JUMP.dur / 2));
    draw(vcx);
    let (mid, max) = depth(&view, vcx);
    assert!(mid > from + 1.0 && mid < max - 1.0, "half way through the jump the thread is between where it was and its end: {from}, {mid}, {max}");
    settle(vcx, &mut t);
    assert!(view.read_with(vcx, |v, _| v.follows_tail()), "the jump lands on the tail and follows it");
    assert!(at(vcx, "scroll-to-end-pill").is_none(), "and the pill has gone");

    vcx.update(|_, cx| cx.set_reduce_motion(true));
    scroll_up(&view, vcx);
    let now = at(vcx, "scroll-to-end-pill").expect("the pill");
    assert!((now.top() - rest.top()).abs() < px(1.), "less motion: in place on its first frame ({now:?} vs {rest:?})");
    vcx.simulate_click(now.center(), Modifiers::none());
    draw(vcx);
    draw(vcx);
    assert!(view.read_with(vcx, |v, _| v.follows_tail()) && at(vcx, "scroll-to-end-pill").is_none(), "less motion: on the tail at once, the pill gone");
    settle(vcx, &mut t);
    vcx.update(|_, cx| cx.set_reduce_motion(false));
    set_virtual_now(None);
}

/// The New messages pill came in on its spring but was cut the moment it was pressed, and its press cut to the tail. It
/// fades out while the thread glides down to the new message.
#[gpui::test]
fn the_new_messages_pill_fades_out_as_its_jump_glides(cx: &mut TestAppContext) {
    let (view, vcx) = long(cx);
    let mut t = Instant::now();
    set_virtual_now(Some(t));
    settle(vcx, &mut t);
    scroll_up(&view, vcx);
    view.update(vcx, |v, cx| v.push(Item::message(Who::Pilot(Mark::Lead), "11:44", spans("below the fold")), cx));
    settle(vcx, &mut t);
    let pill = at(vcx, "new-messages").expect("control: new content below a reader up the thread raises the pill");
    assert!(at(vcx, "scroll-to-end-pill").is_none(), "control: never both pills");
    let (from, _) = depth(&view, vcx);
    vcx.simulate_click(pill.center(), Modifiers::none());
    draw(vcx);
    set_virtual_now(Some(t + motion::ease::TOAST_OUT.dur / 2));
    draw(vcx);
    assert!(at(vcx, "new-messages").is_some(), "the pill fades out, it is not cut");
    set_virtual_now(Some(t + motion::ease::JUMP.dur / 2));
    draw(vcx);
    let (mid, max) = depth(&view, vcx);
    assert!(mid > from + 1.0 && mid < max - 1.0, "half way the thread is on its way down: {from}, {mid}, {max}");
    assert!(at(vcx, "scroll-to-end-pill").is_none(), "and the quiet pill does not show while it goes");
    settle(vcx, &mut t);
    assert!(view.read_with(vcx, |v, _| v.follows_tail()), "on the tail");
    assert!(at(vcx, "new-messages").is_none(), "gone");
    set_virtual_now(None);
}

/// Up the thread, the Scroll to end pill pressed and the jump a quarter of its way down: the clock stands there.
fn mid_jump(view: &Entity<ThreadView>, vcx: &mut VisualTestContext, t: &mut Instant) {
    settle(vcx, t);
    scroll_up(view, vcx);
    settle(vcx, t);
    let pill = at(vcx, "scroll-to-end-pill").expect("control: up the thread, the pill");
    let (from, _) = depth(view, vcx);
    vcx.simulate_click(pill.center(), Modifiers::none());
    draw(vcx);
    *t += motion::ease::JUMP.dur / 4;
    set_virtual_now(Some(*t));
    draw(vcx);
    let (mid, max) = depth(view, vcx);
    assert!(mid > from + 1.0 && max - mid > super::view::SCROLL_END_SLACK, "control: the jump is on its way down, well short of the end: {from}, {mid}, {max}");
}

/// A trackpad scroll during a pill's jump left the jump running: only a mouse wheel's notch cancelled it, so the glide
/// went on down and its landing pulled the reader back to the tail. Any scroll of the reader's own stands: the jump and
/// its glide stop where the scroll left the thread.
#[gpui::test]
fn a_trackpad_scroll_during_the_jump_stands(cx: &mut TestAppContext) {
    let (view, vcx) = long(cx);
    let mut t = Instant::now();
    set_virtual_now(Some(t));
    mid_jump(&view, vcx, &mut t);
    let c = view.read_with(vcx, |v, _| v.list.viewport_bounds().center());
    vcx.simulate_event(ScrollEvent { position: c, delta: ScrollDelta::Pixels(point(px(0.), px(300.))), ..Default::default() });
    draw(vcx);
    let (after, _) = depth(&view, vcx);
    settle(vcx, &mut t);
    let (rest, max) = depth(&view, vcx);
    assert!(!view.read_with(vcx, |v, _| v.follows_tail()), "the reader's scroll stands: the jump does not land them on the tail ({rest} of {max})");
    assert!((rest - after).abs() < 1.0, "the thread stays where the scroll left it: {after} then {rest}");
    set_virtual_now(None);
}

/// A wheel notch up during a pill's jump cancelled the jump but kept the rest of its glide, adding the notch to it: the
/// thread went on down. The notch alone moves it: up.
#[gpui::test]
fn a_wheel_notch_up_during_the_jump_goes_up(cx: &mut TestAppContext) {
    let (view, vcx) = long(cx);
    let mut t = Instant::now();
    set_virtual_now(Some(t));
    mid_jump(&view, vcx, &mut t);
    let (mid, _) = depth(&view, vcx);
    let c = view.read_with(vcx, |v, _| v.list.viewport_bounds().center());
    vcx.simulate_event(ScrollEvent { position: c, delta: ScrollDelta::Lines(point(0., 3.)), ..Default::default() });
    draw(vcx);
    settle(vcx, &mut t);
    let (rest, max) = depth(&view, vcx);
    assert!(rest < mid - 30.0, "a notch up takes the thread up from where the jump had it, not on down: {mid} then {rest} of {max}");
    assert!(!view.read_with(vcx, |v, _| v.follows_tail()), "and the reader is not on the tail");
    set_virtual_now(None);
}

/// The New messages pill's count went to nothing the moment it was pressed or the reader reached the tail, so the pill
/// read "New messages" and changed its width as it faded out. It keeps the words it showed until it has gone.
#[gpui::test]
fn the_new_messages_pill_keeps_its_words_as_it_fades(cx: &mut TestAppContext) {
    let (view, vcx) = long(cx);
    let mut t = Instant::now();
    set_virtual_now(Some(t));
    settle(vcx, &mut t);
    scroll_up(&view, vcx);
    for words in ["one below", "two below"] {
        view.update(vcx, |v, cx| v.push(Item::message(Who::Pilot(Mark::Lead), "11:44", spans(words)), cx));
    }
    settle(vcx, &mut t);
    let pill = at(vcx, "new-messages-pill").expect("control: the pill");
    assert!(at(vcx, "new-messages-count-2").is_some(), "control: it reads 2 new messages");
    vcx.simulate_click(pill.center(), Modifiers::none());
    draw(vcx);
    set_virtual_now(Some(t + motion::ease::TOAST_OUT.dur / 2));
    draw(vcx);
    let fading = at(vcx, "new-messages-pill").expect("control: pressed, it fades out");
    assert!(at(vcx, "new-messages-count-2").is_some(), "half way out it still reads 2 new messages");
    assert!((fading.size.width - pill.size.width).abs() < px(0.5), "and keeps its width: {pill:?} then {fading:?}");
    settle(vcx, &mut t);

    // Caught up by the reader's own scroll to the tail: the same.
    scroll_up(&view, vcx);
    view.update(vcx, |v, cx| v.push(Item::message(Who::Pilot(Mark::Lead), "11:45", spans("three below")), cx));
    settle(vcx, &mut t);
    assert!(at(vcx, "new-messages-count-1").is_some(), "control: it reads 1 new message");
    view.update(vcx, |v, _| v.list.scroll_to_end());
    draw(vcx);
    set_virtual_now(Some(t + motion::ease::TOAST_OUT.dur / 2));
    draw(vcx);
    assert!(at(vcx, "new-messages-pill").is_some(), "control: on the tail, it fades out");
    assert!(at(vcx, "new-messages-count-1").is_some(), "half way out it still reads 1 new message");
    settle(vcx, &mut t);
    set_virtual_now(None);
}

/// A view drawn as a page is: cached, its stage's moving parts drawn over it.
struct Paged(Entity<ThreadView>);

impl Render for Paged {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let stage = self.0.read(cx).stage.clone();
        gpui::div().size_full().relative().child(self.0.clone().cached(gpui::StyleRefinement::default().size_full())).child(stage.layer())
    }
}

/// A stage's new word ("Thinking" to "Working") swept in place, so each frame of its sweep drew the whole cached thread
/// again, every row on screen. It sweeps on the view's stage, as the shimmer under it does: the frames go to the moving
/// words alone and the thread is built once for the change.
#[gpui::test]
fn a_stage_word_sweeps_on_the_stage_without_redrawing_the_thread(cx: &mut TestAppContext) {
    init(cx);
    let view = cx.update(|cx| cx.new(|cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx)));
    let (_page, vcx) = cx.add_window_view({
        let view = view.clone();
        move |_, _| Paged(view)
    });
    view.update(vcx, |v, _| v.coding = true);
    vcx.simulate_resize(size(px(1280.), px(800.)));
    let t = Instant::now();
    set_virtual_now(Some(t));
    view.update(vcx, |v, cx| live_turn(v, &[read("src/signup/SignupForm.tsx"), think("The reset clears the email.")], cx));
    let mut t1 = t;
    settle(vcx, &mut t1);
    let ix = run_ix(&view, vcx);
    assert!(at(vcx, format!("work-row-{ix}-says-Thinking")).is_some(), "control: the line says Thinking");
    view.update(vcx, |v, cx| v.demo_event(ran("npm test", "t1", "running"), cx));
    set_virtual_now(Some(t1));
    draw(vcx);
    assert!(at(vcx, format!("work-row-{ix}-sweep")).is_some(), "control: the new word sweeps in");
    // Past the new row's own arrival (its last frame, at 155 ms, is the arrival's), while the word still sweeps: frames
    // as the app takes them, nothing refreshed.
    set_virtual_now(Some(t1 + Duration::from_millis(155)));
    asked(vcx);
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    vcx.run_until_parked();
    let mut built = vec![];
    let loops = motion::renders().0;
    for ms in [165, 175, 190] {
        set_virtual_now(Some(t1 + Duration::from_millis(ms)));
        super::view::take_row_builds();
        let n = asked(vcx);
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        vcx.run_until_parked();
        assert!(n > 0, "control: {ms} ms in, the sweep still asks for frames");
        built.extend(super::view::take_row_builds());
    }
    assert!(motion::renders().0 > loops, "the sweeping words are drawn on the stage");
    assert!(built.is_empty(), "no row of the thread is built again for the sweep's frames: {built:?}");
    set_virtual_now(Some(t1 + Duration::from_secs(1)));
    for _ in 0..3 {
        asked(vcx);
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        vcx.run_until_parked();
    }
    assert_eq!(asked(vcx), 0, "at rest the sweep asks for nothing");
    set_virtual_now(None);
}

/// A press inside one row (a group opened, a command shown whole) told the list that row was new, which put the
/// reader back at that row's top when they were part way down it. Now the list measures that one row again and the
/// reader stays where they were.
#[gpui::test]
fn opening_a_group_inside_a_tall_row_keeps_the_readers_place(cx: &mut TestAppContext) {
    let (view, vcx) = coding(cx);
    vcx.simulate_resize(size(px(1280.), px(420.)));
    let mut t = Instant::now();
    set_virtual_now(Some(t));
    let mut events = vec![];
    for k in 0..12 {
        events.push(think(&format!("Thought {k}.")));
        events.push(read(&format!("src/file{k}.ts")));
    }
    events.push(ran("npm test", "t1", "done"));
    events.push(ran("npm run lint", "t2", "done"));
    view.update(vcx, |v, cx| live_turn(v, &events, cx));
    draw(vcx);
    view.update(vcx, |v, cx| v.end_turn(cx));
    settle(vcx, &mut t);
    let ix = run_ix(&view, vcx);
    view.update(vcx, |v, cx| v.toggle_activity(ix, cx));
    settle(vcx, &mut t);
    view.update(vcx, |v, _| v.list.scroll_to(gpui::ListOffset { item_ix: ix, offset_in_item: px(120.) }));
    settle(vcx, &mut t);
    let place = |vcx: &mut VisualTestContext| view.read_with(vcx, |v, _| v.list.logical_scroll_top());
    let before = place(vcx);
    assert_eq!(before.item_ix, ix, "control: the run's row is the one on top");
    assert!(before.offset_in_item > px(100.), "control: the reader is part way down it ({:?})", before.offset_in_item);
    // Twelve thoughts and reads are steps 0 to 23; the two commands after them are the group at 24.
    assert!(at(vcx, format!("step-group-{ix}-24")).is_some() || at(vcx, format!("step-row-{ix}-23")).is_none(), "control: the group stands where the commands start");
    view.update(vcx, |v, cx| v.set_fold(ix, 24, true, cx));
    draw(vcx);
    let after = place(vcx);
    assert_eq!((after.item_ix, after.offset_in_item), (before.item_ix, before.offset_in_item), "the reader stays where they were");
    view.update(vcx, |v, cx| v.toggle_command(ix, 1, cx));
    draw(vcx);
    let after = place(vcx);
    assert_eq!((after.item_ix, after.offset_in_item), (before.item_ix, before.offset_in_item), "a command shown whole keeps the place too");
    settle(vcx, &mut t);
    set_virtual_now(None);
}
