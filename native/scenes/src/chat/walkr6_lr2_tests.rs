//! Walk r6 lane LR, round 2 (Max, Nov 30 11:38, on the live run's shot): "instead of showing thinking and then the text
//! under it just ... show the brain for thinking and then the text there"; "if it's in a thinking stage, instead of
//! saying working, it's just saying thinking ... and if we can have the actual words also change and not just snap
//! change, but like stream shimmer change"; and of the side pane: "it usually takes up almost like 60 of the page ...
//! make sure you actually save whatever ... if they want to keep it at 25 we keep opening it at 25".
#![cfg(test)]
use std::time::{Duration, Instant};

use gpui::{point, px, size, Bounds, Entity, Modifiers, MouseButton, Pixels, TestAppContext, VisualTestContext};
use nova_kit::icons::Mark;
use nova_kit::motion::{set_rest, set_virtual_now};
use nova_kit::MarkState;
use nova_shell::{Chrome, Route};

use super::data::{self, ChatSource, Item, Step};
use super::items::{work_words, THOUGHT, WORK_LINE_H};
use super::view::ThreadView;

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
}

fn frames(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
}

fn at(cx: &mut VisualTestContext, sel: String) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(Box::leak(sel.into_boxed_str()))
}

fn thread<'a>(cx: &'a mut TestAppContext, key: &str) -> (Entity<ThreadView>, &'a mut VisualTestContext) {
    init(cx);
    let key = key.to_string();
    let (view, vcx) = cx.add_window_view(move |_, cx| ThreadView::new(data::Fixtures.thread(&key), cx));
    view.update(vcx, |v, _| v.coding = true);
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

fn read() -> serde_json::Value {
    serde_json::json!({ "type": "step", "kind": "read", "label": "Read", "target": "src/signup/SignupForm.tsx", "status": "done" })
}

fn run_ix(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |v, _| v.model.items.iter().position(|i| matches!(i, Item::Message { work: Some(_), .. } | Item::Activity { .. }))).expect("the run's row")
}

/// A thought long enough to wrap past three lines in the run's column.
const LONG: &str = "Both pass. The error should sit under the password field, not over the form, so a screen reader reads it with \
the field. Next, the field's aria-describedby. The reset in onError clears every field, so the email goes too; it should \
keep the email and clear only the password. The test for a wrong password only checks the message, so it never saw the \
email go. I will add a check that the email stays, then move the reset so it touches the password alone, and run the \
form's tests and the lint again before I say it is done.";

/// Max, 11:38: the live thought is one step row, the brain then its words on that row, in the finished rows' text, with
/// no "Thinking" title over a paragraph. It shows its newest words, at most three lines; its chevron opens it whole; and
/// once said it keeps the same glyph and the same text column.
#[gpui::test]
fn a_live_thought_is_its_brain_and_its_newest_words_on_one_row(cx: &mut TestAppContext) {
    set_rest(true);
    let (view, vcx) = thread(cx, "site-launch");
    view.update(vcx, |v, cx| live_turn(v, &[read(), think(LONG)], cx));
    frames(vcx);
    let ix = run_ix(&view, vcx);
    let glyph = at(vcx, format!("step-thought-glyph-{ix}-1")).expect("the live thought's brain");
    let text = at(vcx, format!("step-thought-text-{ix}-1")).expect("its words beside it");
    assert!((f32::from(text.top()) - f32::from(glyph.top())).abs() <= 1.0, "the words start on the brain's row: {glyph:?} {text:?}");
    assert!(text.left() > glyph.right(), "right of the brain: {glyph:?} {text:?}");
    assert!(at(vcx, format!("step-thought-whole-{ix}-1")).is_none(), "no paragraph under a title while it streams");
    let h = f32::from(text.size.height);
    assert!(h > WORK_LINE_H + 1.0, "a long thought wraps: {h}");
    assert!(h <= 3.0 * WORK_LINE_H + 0.5, "to three lines at most: {h}");
    let words = at(vcx, format!("step-thought-words-{ix}-1")).expect("the words themselves");
    assert!(f32::from(words.size.height) > h + 1.0, "control: the thought is longer than its three lines: {words:?}");
    assert!((f32::from(words.bottom()) - f32::from(text.bottom())).abs() <= 0.5, "the newest words show, the oldest go over the top: {words:?} {text:?}");
    // Its chevron opens it whole, as a said thought's does.
    let row = at(vcx, format!("step-thought-{ix}-1")).expect("the row");
    vcx.simulate_click(point(row.right() - px(6.), row.top() + px(6.)), Modifiers::none());
    frames(vcx);
    let whole = at(vcx, format!("step-thought-whole-{ix}-1")).expect("opened, the whole thought");
    assert!(f32::from(whole.size.height) > 3.0 * WORK_LINE_H, "whole, every line: {whole:?}");
    vcx.simulate_click(point(row.right() - px(6.), row.top() + px(6.)), Modifiers::none());
    frames(vcx);
    // Said: the same brain, the same text column, one line.
    view.update(vcx, |v, cx| v.demo_event(ran("npm test", "t1", "running"), cx));
    frames(vcx);
    let glyph2 = at(vcx, format!("step-thought-glyph-{ix}-1")).expect("the said thought's brain");
    let text2 = at(vcx, format!("step-thought-text-{ix}-1")).expect("its words");
    assert!((glyph2.left() - glyph.left()).abs() < px(0.5) && (text2.left() - text.left()).abs() < px(0.5), "live and said rows match: {glyph:?} {glyph2:?} {text:?} {text2:?}");
    assert!((f32::from(text2.size.height) - WORK_LINE_H).abs() <= 0.5, "said, one line: {text2:?}");
    set_rest(false);
}

fn step(glyph: &'static str, text: &str, running: bool) -> Step {
    Step { glyph, text: text.to_string().into(), meta: None, running, failed: false, opens: None, call: None }
}

/// Max, 11:38: "if it's in a thinking stage, instead of saying working, it's just saying thinking". The open run's line
/// names its stage: thinking while a thought streams, working while a tool runs or nothing yet; "Worked for" once done.
#[test]
fn the_run_line_names_its_stage() {
    let d: gpui::SharedString = "3s".into();
    let thinking = [step("file", "Read src/a.rs", false), step(THOUGHT, "The reset clears the email.", true)];
    let working = [step(THOUGHT, "The reset clears the email.", false), step("play", "Ran npm test", true)];
    assert_eq!(work_words(&d, &thinking, false, true), ("Thinking for 3s".into(), true), "a thought streaming");
    assert_eq!(work_words(&d, &working, false, true), ("Working for 3s".into(), true), "a tool running");
    assert_eq!(work_words(&d, &working[..1], false, true), ("Working for 3s".into(), true), "between steps");
    assert_eq!(work_words(&"".into(), &thinking, false, true), ("Thinking".into(), true), "before a second has passed");
    assert!(work_words(&d, &working[..1], true, false).0.starts_with("Worked for 3s"), "done");
}

/// Max, 11:38: "not just snap change, but like stream shimmer change". The new stage word streams in on the kit's motion
/// clock: mid-way 60 ms after the change, at rest once the sweep has run; under reduced motion it swaps at once.
#[gpui::test]
fn a_stage_change_streams_the_new_word_in_on_the_kits_motion(cx: &mut TestAppContext) {
    let (view, vcx) = thread(cx, "site-launch");
    let t0 = Instant::now();
    set_virtual_now(Some(t0));
    view.update(vcx, |v, cx| live_turn(v, &[read(), think("The reset clears the email.")], cx));
    frames(vcx);
    let ix = run_ix(&view, vcx);
    let sweep = format!("work-row-{ix}-sweep");
    let says = |vcx: &mut VisualTestContext, w: &str| at(vcx, format!("work-row-{ix}-says-{w}")).is_some();
    assert!(says(vcx, "Thinking"), "control: the line says Thinking");
    assert!(at(vcx, sweep.clone()).is_none(), "control: first drawn, it is at rest");
    view.update(vcx, |v, cx| v.demo_event(ran("npm test", "t1", "running"), cx));
    set_virtual_now(Some(t0 + Duration::from_millis(60)));
    frames(vcx);
    assert!(says(vcx, "Working"), "the stage changed");
    assert!(at(vcx, sweep.clone()).is_some(), "60 ms in, the new word is still coming in");
    set_virtual_now(Some(t0 + Duration::from_millis(1000)));
    frames(vcx);
    assert!(at(vcx, sweep.clone()).is_none(), "then it rests");
    // Reduced motion: the word swaps, with no sweep.
    vcx.update(|_, cx| cx.set_reduce_motion(true));
    view.update(vcx, |v, cx| v.demo_event(ran("npm test", "t1", "done"), cx));
    view.update(vcx, |v, cx| v.demo_event(think("Now the lint."), cx));
    set_virtual_now(Some(t0 + Duration::from_millis(1060)));
    frames(vcx);
    assert!(says(vcx, "Thinking"), "the stage changed back");
    assert!(at(vcx, sweep).is_none(), "under reduced motion it swaps at once");
    vcx.update(|_, cx| cx.set_reduce_motion(false));
    set_virtual_now(None);
}

const WIN_W: f32 = 1400.;

fn coding_window(cx: &mut TestAppContext, w: f32) -> &mut VisualTestContext {
    init(cx);
    let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::Thread("site-launch".into(), "signup-form".into()), Chrome::Mac));
    vcx.simulate_resize(size(px(w), px(900.)));
    set_rest(true);
    frames(vcx);
    set_rest(false);
    vcx
}

fn page_w(w: f32) -> f32 {
    w - (nova_kit::units::sidebar_w() + 1.)
}

/// The side pane's share of the page, from the chat column beside it.
#[track_caller]
fn pane_share(vcx: &mut VisualTestContext, w: f32) -> f32 {
    let chat = f32::from(at(vcx, "pane-chat".into()).expect("the chat beside the pane").size.width);
    1.0 - chat / page_w(w)
}

/// Max, 11:38 ("it usually takes up almost like 60 of the page"): the pane opens at 40% of the page, never past half,
/// and the chat keeps the rest; on a narrow window it keeps its least and still leaves the chat its own.
#[gpui::test]
fn the_pane_first_opens_at_forty_percent_of_the_page(cx: &mut TestAppContext) {
    use crate::pages::surfaces::frame::{chat_w_at, PANE_MIN, SIDE_MIN};
    let vcx = coding_window(cx, WIN_W);
    let s = pane_share(vcx, WIN_W);
    assert!((s - 0.40).abs() < 0.005, "40% of a 1400 window's page: {s}");
    for page in [700.0, 900.0, 1140.0, 1660.0, 2300.0] {
        let pane = page - chat_w_at(None, page);
        assert!(pane <= 0.5 * page + 0.5, "never past half: {pane} of {page}");
        assert!(pane >= SIDE_MIN.min(page / 2.0) - 0.5 && page - pane >= SIDE_MIN - 0.5, "both sides keep their least: {pane} of {page}");
        if page >= PANE_MIN / 0.40 {
            assert!((pane / page - 0.40).abs() < 0.005 || pane < 0.40 * page, "40%, or less on a very wide page: {pane} of {page}");
        }
    }
}

/// A full-screen window: a quarter of its page is past the pane's least.
const WIDE: f32 = 1920.;

/// Max, 11:38 ("make sure you actually save whatever ... if they want to keep it at 25 we keep opening it at 25"): a
/// drag is saved as the pane's share of the page in the person's settings, and the pane opens at it next time, after
/// the app has started again. A double-click puts it back to the first-open width and forgets it.
#[gpui::test]
fn a_pane_dragged_to_a_quarter_opens_at_a_quarter_next_time(cx: &mut TestAppContext) {
    use crate::pages::foundations::settings;
    use crate::pages::surfaces::frame::{PaneSplit, PANE_SHARE_KEY};
    let dir = std::env::temp_dir().join(format!("lr2-pane-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("SEQUENCE_DATA", &dir);
    settings::enable_for_this_test();
    assert_eq!(settings::get(PANE_SHARE_KEY), None, "control: nothing saved yet");
    let vcx = coding_window(cx, WIDE);
    assert!((pane_share(vcx, WIDE) - 0.40).abs() < 0.005, "control: first open at 40%: {}", pane_share(vcx, WIDE));
    let left = nova_kit::units::sidebar_w() + 1.;
    let divider = at(vcx, "pane-divider".into()).expect("the divider");
    let y = px(400.);
    let to = point(px(left + 0.75 * page_w(WIDE)), y);
    vcx.simulate_mouse_move(point(divider.center().x, y), None, Modifiers::none());
    frames(vcx);
    vcx.simulate_mouse_down(point(divider.center().x, y), MouseButton::Left, Modifiers::none());
    vcx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    frames(vcx);
    assert_eq!(settings::get(PANE_SHARE_KEY), None, "control: nothing saved while it is held");
    vcx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    set_rest(true);
    frames(vcx);
    set_rest(false);
    assert!((pane_share(vcx, WIDE) - 0.25).abs() < 0.005, "dragged to a quarter: {}", pane_share(vcx, WIDE));
    assert_eq!(settings::get(PANE_SHARE_KEY).as_deref(), Some("0.25"), "saved as the pane's share");
    // The app starts again: the session's split is gone, the saved one is read.
    vcx.update(|w, cx| {
        cx.remove_global::<PaneSplit>();
        w.remove_window();
    });
    let vcx = coding_window(cx, WIDE);
    assert!((pane_share(vcx, WIDE) - 0.25).abs() < 0.005, "it opens at a quarter again: {}", pane_share(vcx, WIDE));
    // On a narrower window the saved quarter still leaves the pane its least.
    vcx.simulate_resize(size(px(WIN_W), px(900.)));
    set_rest(true);
    frames(vcx);
    set_rest(false);
    let pane = page_w(WIN_W) * pane_share(vcx, WIN_W);
    assert!((pane - crate::pages::surfaces::frame::SIDE_MIN).abs() <= 1.0, "clamped to its least: {pane}");
    // A double-click puts it back and forgets the drag.
    vcx.simulate_resize(size(px(WIDE), px(900.)));
    frames(vcx);
    let d = at(vcx, "pane-divider".into()).expect("the divider");
    let p = point(d.center().x, y);
    vcx.simulate_mouse_move(p, None, Modifiers::none());
    vcx.simulate_event(gpui::MouseDownEvent { button: MouseButton::Left, position: p, modifiers: Modifiers::none(), click_count: 2, first_mouse: false });
    vcx.simulate_mouse_up(p, MouseButton::Left, Modifiers::none());
    set_rest(true);
    frames(vcx);
    set_rest(false);
    assert!((pane_share(vcx, WIDE) - 0.40).abs() < 0.005, "back at 40%: {}", pane_share(vcx, WIDE));
    assert!(settings::get(PANE_SHARE_KEY).and_then(|v| v.parse::<f32>().ok()).is_none(), "and nothing kept");
    let _ = std::fs::remove_dir_all(&dir);
}

fn settle(vcx: &mut VisualTestContext) {
    for _ in 0..4 {
        vcx.run_until_parked();
        nova_kit::motion::run_out();
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }
}

fn scene<'a>(cx: &'a mut TestAppContext, id: &str) -> &'a mut VisualTestContext {
    init(cx);
    let s = crate::registry::find(id).expect("the scene is registered");
    let route = (s.route)();
    let (_nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route.clone(), Chrome::Mac));
    vcx.simulate_resize(size(px(s.width), px(s.height)));
    settle(vcx);
    vcx
}

/// The shots' scenes: 201lv's run streams a thought and its line says Thinking; 201lw's has gone on to a command and
/// its line says Working.
#[gpui::test]
fn the_live_run_scenes_show_each_stage(cx: &mut TestAppContext) {
    let run = 3;
    let vcx = scene(cx, "201lv");
    assert!(at(vcx, format!("work-row-{run}-says-Thinking")).is_some(), "201lv: thinking");
    assert!(at(vcx, format!("step-thought-words-{run}-8")).is_some(), "201lv: the thought streams on its row");
    let vcx = scene(cx, "201lw");
    assert!(at(vcx, format!("work-row-{run}-says-Working")).is_some(), "201lw: working");
    assert!(at(vcx, format!("step-thought-words-{run}-8")).is_none(), "201lw: the thought is said, one line");
    assert!(at(vcx, "step-mono-Ran npm test -- a11y".into()).is_some(), "201lw: the command it runs, after the thought");
}

/// At its new first-open width the pane's header still holds its open tab under its highlight, on a laptop and a full
/// screen alike (the tabs short of room go to More, as before).
#[gpui::test]
fn the_pane_header_holds_its_open_tab_at_the_new_width(cx: &mut TestAppContext) {
    for w in [WIN_W, WIDE] {
        let vcx = coding_window(cx, w);
        set_rest(true);
        frames(vcx);
        frames(vcx);
        set_rest(false);
        let tab = at(vcx, "pane-tab-Changes".into()).unwrap_or_else(|| panic!("{w}: the open Changes tab is drawn"));
        let glide = at(vcx, "pane-tab-glide".into()).unwrap_or_else(|| panic!("{w}: its highlight"));
        assert!((glide.left() - tab.left()).abs() < px(1.) && (glide.size.width - tab.size.width).abs() < px(1.), "{w}: the highlight is on the tab: {glide:?} {tab:?}");
        let close = at(vcx, "pane-close".into()).unwrap_or_else(|| panic!("{w}: the pane's close"));
        assert!(tab.right() < close.left(), "{w}: the tab ends before the buttons");
        vcx.update(|w, _| w.remove_window());
    }
}

/// Max, Nov 30 13:09 (his drawing on 201lw: the run's rows ran past where the answer's words wrap): every row of a run,
/// a streaming thought and a command alike, ends at the message text's right edge, its chevron inside it, with the
/// panel open and shut on a full-screen window.
#[gpui::test]
fn a_runs_rows_end_where_the_message_text_ends(cx: &mut TestAppContext) {
    let run = 3;
    let vcx = scene(cx, "201lw");
    vcx.simulate_resize(size(px(WIDE), px(1080.)));
    settle(vcx);
    for open in [true, false] {
        let line = at(vcx, format!("work-row-{run}")).expect("the run's line");
        let edge = line.left() + px(nova_kit::units::reading_measure(true));
        let answer = at(vcx, "msg-text-1".into()).expect("control: the answer above the run");
        assert!(answer.right() <= edge + px(0.5) && answer.right() > edge - px(80.), "control: the answer wraps at that edge: {answer:?} {edge:?}");
        let mut rows = 0;
        for k in 0..16 {
            for sel in [format!("step-row-{run}-{k}"), format!("step-thought-{run}-{k}"), format!("step-group-{run}-{k}")] {
                if let Some(b) = at(vcx, sel.clone()) {
                    rows += 1;
                    // A pressable row's hover wash reaches the kit's 4 past its words and chevron, as on every row.
                    assert!(b.right() <= edge + px(nova_kit::units::sp_2 + 0.5), "panel open {open}: {sel} ends at {:?}, past the text's {edge:?}", b.right());
                }
            }
        }
        assert!(rows >= 6, "control: the run's rows are drawn: {rows}");
        if open {
            let close = at(vcx, "pane-close".into()).expect("the panel's close");
            vcx.simulate_click(close.center(), Modifiers::none());
            settle(vcx);
            assert!(at(vcx, "pane-tabs".into()).is_none(), "control: the panel is shut");
        }
    }
}

/// Max, Nov 30 13:09 (his crop of the quarter-wide pane: a wide grey box round "[changes] 3 ..."): short of room the
/// open page is its icon and count in a tight chip, then the dots, with no highlight wider than the chip; at a quarter
/// and at the first-open width, on the first frame after the width changes.
#[gpui::test]
fn a_narrow_pane_shows_its_page_as_a_tight_icon_then_the_dots(cx: &mut TestAppContext) {
    use crate::pages::surfaces::frame::PaneSplit;
    let vcx = coding_window(cx, WIDE);
    for (share, words) in [(None, true), (Some(0.75), false), (None, true)] {
        vcx.update(|w, cx| {
            match share {
                Some(s) => cx.set_global(PaneSplit(Some(s))),
                None => cx.set_global(PaneSplit(None)),
            }
            w.refresh();
        });
        set_rest(true);
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        vcx.run_until_parked();
        set_rest(false);
        let tab = at(vcx, "pane-tab-Changes".into()).unwrap_or_else(|| panic!("{share:?}: the open page's tab"));
        let glide = at(vcx, "pane-tab-glide".into()).unwrap_or_else(|| panic!("{share:?}: its highlight"));
        assert!((glide.left() - tab.left()).abs() < px(1.) && (glide.size.width - tab.size.width).abs() < px(1.), "{share:?}: the highlight is the chip, on the first frame: {glide:?} {tab:?}");
        let more = at(vcx, "pane-tab-More".into()).unwrap_or_else(|| panic!("{share:?}: the dots"));
        assert!(more.left() >= glide.right(), "{share:?}: the dots after the chip, outside it");
        let icon = at(vcx, "pane-tab-Changes-icon".into()).expect("its icon");
        if words {
            assert!(tab.right() - icon.right() > px(40.), "{share:?}: with room, the page's word follows its icon");
        } else {
            assert!(tab.right() - icon.right() < px(30.), "{share:?}: a quarter wide, the icon and its count alone: {tab:?} {icon:?}");
        }
    }
}
