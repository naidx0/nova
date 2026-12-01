//! Walk r4, lane F1: a run's tool rows (23), and the chat box's model (its provider's logo came out again in walk r5).
//! Each test failed on main 784c0d1e3.
#![cfg(test)]
use gpui::{TestAppContext, VisualTestContext};
use nova_kit::icons::Mark;

use super::data::{self, ChatSource, Item, Step, Who};
use super::view::ThreadView;

fn step(text: &str, failed: bool) -> Step {
    Step { glyph: "wrench", text: text.to_string().into(), meta: None, running: false, failed, opens: None, call: None }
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

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
}

/// 23 ("Loaded tools select:mcp__seq__delegate,..." ran off the line): a tool load reads as how many, stored before the
/// provider said so or after; the names wait in the opened row.
#[test]
fn a_tool_load_reads_as_how_many() {
    use super::items::step_said;
    let said = |t: &str| step_said(&step(t, false)).to_string();
    assert_eq!(said("Loaded tools select:mcp__seq__delegate,mcp__seq__await,mcp__seq__whereami"), "Loaded 3 tools");
    assert_eq!(said("Loaded tools select:WebFetch"), "Loaded 1 tool");
    assert_eq!(said("Loaded 3 tools delegate, await, whereami"), "Loaded 3 tools");
    assert_eq!(said("Loaded 1 tool WebFetch"), "Loaded 1 tool");
    assert_eq!(said("Searched for tools notebook jupyter"), "Searched for tools notebook jupyter", "control: a search keeps its words");
}

/// 23 ("set tone"): every tool row is one calm tone; a failed one says so in its glyph only, in a muted tint.
#[test]
fn tool_rows_are_one_calm_tone() {
    use super::items::step_ink;
    for t in [nova_kit::theme::Theme::light(), nova_kit::theme::Theme::dark()] {
        let (ok_glyph, ok_words) = step_ink(false, &t);
        let (bad_glyph, bad_words) = step_ink(true, &t);
        assert_eq!(bad_words, ok_words, "a failed row's words are the same calm ink");
        assert_eq!(ok_words, t.text3);
        assert_ne!(bad_glyph, t.bad, "no alarm red on a run's row");
        assert_ne!(bad_glyph, ok_glyph, "control: the glyph still tells a failure");
    }
}

/// 23 (the row ran past the window): an open run's rows stay on one line inside the window, each cut with an ellipsis,
/// on a Pilot's chat and a channel.
#[gpui::test]
fn an_open_runs_rows_stay_inside_the_window(cx: &mut TestAppContext) {
    init(cx);
    let long = "Loaded tools select:mcp__seq__delegate,mcp__seq__await,mcp__seq__whereami,mcp__seq__workspace,mcp__seq__memory_read,mcp__seq__memory_write,mcp__seq__pages";
    let path = "Edited src/a/very/long/path/that/keeps/going/through/many/folders/and/more/folders/until/it/is/far/wider/than/the/column.rs";
    let steps = || vec![step(long, false), step(path, false), step("Ran a command", true)];
    for (key, activity) in [("dm:Lead", false), ("dm:Lead", true), ("site-launch", false), ("site-launch", true)] {
        let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread(key), cx));
        vcx.simulate_resize(gpui::size(gpui::px(720.), gpui::px(800.)));
        let person = Who::Person { name: "Sam".into(), initials: "S".into(), fill: 0 };
        let answer = if activity {
            Item::Activity { mark: Mark::Lead, verb: "worked".into(), duration: "18s".into(), steps: steps(), closing: None, collapsed: false }
        } else {
            let mut m = Item::message(Who::Pilot(Mark::Lead), "6:50 PM", vec![data::t("On it.")]);
            if let Item::Message { work, .. } = &mut m {
                *work = Some(data::Work { duration: "18s".into(), steps: steps(), collapsed: false });
            }
            m
        };
        let key = format!("{key}{}", if activity { " (a run)" } else { "" });
        view.update(vcx, |v, _| v.set_items(vec![Item::message(person, "6:48 PM", vec![data::t("make some coding threads")]), answer]));
        frames(vcx);
        let window = vcx.update(|w, _| w.viewport_size().width);
        let rows: Vec<&'static str> = vec![
            Box::leak(format!("step-words-{path}").into_boxed_str()),
            Box::leak("step-press-1-0".to_string().into_boxed_str()),
        ];
        for sel in rows {
            let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{key}: {sel} is drawn"));
            assert!(b.right() <= window, "{key}: {sel} ends inside the window: {b:?}, window {window:?}");
            assert!(f32::from(b.size.height) <= 30., "{key}: {sel} is one line: {b:?}");
        }
    }
}

/// Contract change (walk r5, owner Nov 29: "Model in the chat box should be like Reason Machines. It just says the model
/// name and then it just says the effort level ... neither of those do you see the logo. So the model picker should be
/// more prominent, not the actual model inside of the chat box"; walk r4 had led New's model with its provider's logo,
/// on "make it pop up more prominently in the actual chat box"): with Claude Code connected, New's box names its model
/// in words alone and draws no logo.
#[gpui::test]
fn the_chat_box_names_its_model_in_words_with_no_logo(cx: &mut TestAppContext) {
    init(cx);
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_data::install(nova_data::testing::boot_fakes("chat-f1-logo"), cx);
        crate::chat::real::add_test_provider(cx);
    });
    let (_view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
    vcx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(800.)));
    frames(vcx);
    let model = vcx.debug_bounds("composer-new-model").expect("the model is in the box");
    let name = vcx.debug_bounds("composer-new-model-name").expect("the model's name");
    assert!(vcx.debug_bounds("composer-new-model-logo").is_none(), "no logo in the box");
    assert!(name.left() - model.left() <= gpui::px(nova_kit::controls::composer::TAIL_PAD + 0.5), "the name leads the control: {model:?} {name:?}");
}
