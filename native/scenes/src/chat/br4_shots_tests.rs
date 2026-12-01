//! Screenshots in the transcript, sent back while an agent uses the browser or the computer: a computer or browser
//! step carries the screenshot it took, under its own row, and steps in a row that drove the same thing fold into one
//! "Used the computer, 3 steps" row that opens.
#![cfg(test)]
use std::sync::Arc;

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_data::serde_json::{json, Value};
use nova_kit::icons::Mark;

use super::data::{self, Call, ChatSource, Drove, Item, Shot, Step, Who};
use super::real::Builder;
use super::view::ThreadView;

/// A small one-colour PNG: two of them are two different screenshots.
fn png(rgb: [u8; 3]) -> Arc<[u8]> {
    let img = image::RgbaImage::from_pixel(16, 10, image::Rgba([rgb[0], rgb[1], rgb[2], 255]));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner().into()
}

fn b64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            s.push(if k <= c.len() { A[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' });
        }
    }
    s
}

fn feed(b: &mut Builder, items: &mut Vec<Item>, events: &[Value]) {
    for (i, v) in events.iter().enumerate() {
        b.event(items, v, 10_000 + i as i64 * 500);
    }
}

fn steps_of(items: &[Item]) -> Vec<Step> {
    items
        .iter()
        .filter_map(|i| match i {
            Item::Activity { steps, .. } => Some(steps.clone()),
            Item::Message { work: Some(w), .. } => Some(w.steps.clone()),
            _ => None,
        })
        .flatten()
        .collect()
}

fn shot_of(s: &Step) -> Option<&Shot> {
    s.call.as_ref().and_then(|c| c.shot.as_ref())
}

/// Two calls in the same words, each with its own screenshot: two rows, each carrying its own, told apart by the
/// provider's call id (they read as one row before, the second call's update taking the first one's place).
#[test]
fn two_steps_with_two_shots_each_keep_their_own() {
    for dm in [true, false] {
        let mut b = Builder::new(dm, Mark::Lead);
        b.live = true;
        let mut items = vec![];
        let step = |id: &str, status: &str| json!({"type": "step", "kind": "computer", "label": "Took a screenshot of Numbers", "target": "", "status": status, "id": id});
        let screen = |frame: u64| json!({"type": "widget", "kind": "screen", "data": {"run": "t7-lead-1", "frame": frame, "width": 1280, "height": 800, "app": "Numbers"}});
        feed(&mut b, &mut items, &[step("c1", "running"), screen(1), step("c1", "done"), step("c2", "running"), screen(2), step("c2", "done"), json!({"type": "done"})]);
        let steps = steps_of(&items);
        assert_eq!(steps.len(), 2, "two calls, two rows (dm {dm}): {items:?}");
        for (k, (id, frame)) in [("c1", 1), ("c2", 2)].into_iter().enumerate() {
            let call = steps[k].call.as_ref().unwrap_or_else(|| panic!("row {k} names its call: {:?}", steps[k]));
            assert_eq!(call.id.as_ref(), id);
            assert_eq!(call.drove, Some(Drove::Computer));
            assert_eq!(shot_of(&steps[k]), Some(&Shot::Frame { run: "t7-lead-1".into(), frame }), "row {k} keeps its own frame (dm {dm})");
        }
    }

    // The browser's screenshot rides in its event: each row keeps its own picture, and reads as a browser step.
    let (red, blue) = (png([220, 40, 40]), png([40, 40, 220]));
    let mut b = Builder::new(true, Mark::Lead);
    let mut items = vec![];
    let step = |id: &str, status: &str| json!({"type": "step", "kind": "tool", "label": "Took a screenshot of the page", "target": "", "status": status, "id": id});
    let page = |img: &[u8]| json!({"type": "widget", "kind": "browser", "data": {"action": "screenshot", "url": "https://example.com/", "title": "Example", "src": format!("data:image/png;base64,{}", b64(img))}});
    feed(&mut b, &mut items, &[step("b1", "running"), page(&red), step("b1", "done"), step("b2", "running"), page(&blue), step("b2", "done")]);
    let steps = steps_of(&items);
    assert_eq!(steps.len(), 2, "{items:?}");
    assert_eq!(shot_of(&steps[0]), Some(&Shot::Image(red)));
    assert_eq!(shot_of(&steps[1]), Some(&Shot::Image(blue)));
    assert!(steps.iter().all(|s| s.call.as_ref().and_then(|c| c.drove) == Some(Drove::Browser)), "{steps:?}");
}

/// A shot whose run is not a plain id is never a path.
#[test]
fn a_frame_with_a_strange_run_is_no_shot() {
    let mut b = Builder::new(true, Mark::Lead);
    let mut items = vec![];
    feed(&mut b, &mut items, &[
        json!({"type": "step", "kind": "computer", "label": "Took a screenshot", "target": "", "status": "running", "id": "c1"}),
        json!({"type": "widget", "kind": "screen", "data": {"run": "../../etc", "frame": 1}}),
        json!({"type": "step", "kind": "computer", "label": "Took a screenshot", "target": "", "status": "done", "id": "c1"}),
    ]);
    let steps = steps_of(&items);
    assert_eq!(steps.len(), 1);
    assert_eq!(shot_of(&steps[0]), None, "{steps:?}");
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

fn shot_step(glyph: &'static str, text: &str, id: &str, drove: Drove, shot: Arc<[u8]>) -> Step {
    Step {
        glyph,
        text: text.to_string().into(),
        meta: None,
        running: false,
        failed: false,
        opens: None,
        call: Some(Call { id: id.to_string().into(), drove: Some(drove), shot: Some(Shot::Image(shot)), said: None }),
    }
}

/// A Pilot's reply in the sample channel whose work row is open on `steps`.
fn thread_with(steps: Vec<Step>, cx: &mut TestAppContext) -> (gpui::Entity<ThreadView>, &mut VisualTestContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("site-launch"), cx));
    let person = Who::Person { name: "Sam".into(), initials: "S".into(), fill: 0 };
    let mut reply = Item::message(Who::Pilot(Mark::Lead), "6:50 PM", vec![data::t("Here is the page.")]);
    if let Item::Message { work, .. } = &mut reply {
        *work = Some(data::Work { duration: "12s".into(), steps, collapsed: false });
    }
    view.update(vcx, |v, _| v.set_items(vec![Item::message(person, "6:48 PM", vec![data::t("check the signup page")]), reply]));
    frames(vcx);
    (view, vcx)
}

/// Each step's shot sits under its own row: the first between the two rows, the second under the second.
#[gpui::test]
fn each_step_shows_its_own_shot_under_its_row(cx: &mut TestAppContext) {
    let steps = vec![
        shot_step("monitor", "Took a screenshot of Numbers", "c1", Drove::Computer, png([220, 40, 40])),
        shot_step("monitor", "Took a screenshot of Numbers", "c2", Drove::Computer, png([40, 40, 220])),
    ];
    let (_view, vcx) = thread_with(steps, cx);
    let fold = vcx.debug_bounds("step-fold-1-0").expect("two computer steps fold into one row");
    vcx.simulate_click(fold.center(), Modifiers::none());
    frames(vcx);
    let at = |id: &'static str, vcx: &mut VisualTestContext| vcx.debug_bounds(id).unwrap_or_else(|| panic!("{id}"));
    let (row0, shot0) = (at("step-row-1-0", vcx), at("step-shot-1-0", vcx));
    let (row1, shot1) = (at("step-row-1-1", vcx), at("step-shot-1-1", vcx));
    assert!(row0.top() < shot0.top() && shot0.bottom() <= row1.top(), "the first shot under the first row: {row0:?} {shot0:?} {row1:?}");
    assert!(row1.top() < shot1.top(), "the second under the second: {row1:?} {shot1:?}");
    assert!(shot0.size.width > gpui::px(40.) && shot0.size.width <= gpui::px(super::shots::THUMB_W), "small: {shot0:?}");
}

/// Three browser steps in a row read as one "Used the browser, 3 steps" row; opened, it lists the three, each with its
/// shot, and a shot opens full size.
#[gpui::test]
fn a_fold_of_n_steps_lists_n(cx: &mut TestAppContext) {
    let steps = vec![
        shot_step("globe", "Opened staging.example.com/signup", "b1", Drove::Browser, png([220, 40, 40])),
        shot_step("globe", "Typed on the page", "b2", Drove::Browser, png([40, 160, 40])),
        shot_step("globe", "Clicked on the page", "b3", Drove::Browser, png([40, 40, 220])),
    ];
    let (_view, vcx) = thread_with(steps, cx);
    let fold = vcx.debug_bounds("step-fold-1-0").expect("one row for the three");
    assert!(vcx.debug_bounds("step-fold-words-Used the browser, 3 steps").is_some(), "it says what and how many");
    assert!(vcx.debug_bounds("step-row-1-0").is_none() && vcx.debug_bounds("step-shot-1-0").is_none(), "folded until opened");
    vcx.simulate_click(fold.center(), Modifiers::none());
    frames(vcx);
    for k in 0..3 {
        assert!(vcx.debug_bounds(Box::leak(format!("step-row-1-{k}").into_boxed_str())).is_some(), "row {k} listed");
        assert!(vcx.debug_bounds(Box::leak(format!("step-shot-1-{k}").into_boxed_str())).is_some(), "shot {k} under it");
    }
    assert!(vcx.debug_bounds("step-row-1-3").is_none(), "three, no more");
    // Contract change (Max, Nov 30: "as soon as its done it has to close or minimze asap", walk r6 lane LR): the run's
    // steps box grows to the opened fold on the kit's size motion, so the press waits out the motion to reach the
    // third shot.
    nova_kit::motion::run_out();
    frames(vcx);
    let shot = vcx.debug_bounds("step-shot-1-2").unwrap();
    vcx.simulate_click(shot.center(), Modifiers::none());
    frames(vcx);
    assert!(vcx.update(|_, cx| nova_kit::overlays::is_open(super::shots::FULL, cx)), "a shot opens full size");
}

/// A computer call's step event, in core's own words for `args`.
fn computer_step(id: &str, status: &str, args: &Value) -> Value {
    let (label, target) = nova_data::sequence_core::event::computer_phrase(args);
    json!({"type": "step", "kind": "computer", "label": label, "target": target, "status": status, "id": id})
}

/// A browser tool call's step event, in core's own words for `args`.
fn browser_step(id: &str, status: &str, tool: &str, args: &Value) -> Value {
    let (label, target) = nova_data::sequence_core::event::mcp_call_phrase("seq", tool, args);
    json!({"type": "step", "kind": "tool", "label": label, "target": target, "status": status, "id": id})
}

/// What a browser call sent back to the chat; `label` is what a click on a ref clicked.
fn page(action: &str, label: Option<&str>) -> Value {
    let mut d = json!({"action": action, "url": "https://staging.example.com/signup", "title": "Signup"});
    if let Some(l) = label {
        d["label"] = json!(l);
    }
    json!({"type": "widget", "kind": "browser", "data": d})
}

/// One computer call from start to end.
fn computer_call(id: &str, args: Value) -> Vec<Value> {
    vec![computer_step(id, "running", &args), computer_step(id, "done", &args)]
}

/// One browser call from start to end, with what it sent back between.
fn browser_call(id: &str, tool: &str, args: Value, back: Value) -> Vec<Value> {
    vec![browser_step(id, "running", tool, &args), back, browser_step(id, "done", tool, &args)]
}

/// The rows a reply's events draw, as their words.
fn said(events: Vec<Vec<Value>>) -> Vec<String> {
    let mut b = Builder::new(true, Mark::Lead);
    b.live = true;
    let mut items = vec![];
    feed(&mut b, &mut items, &events.concat());
    steps_of(&items).into_iter().map(|s| s.text.to_string()).collect()
}

/// Each step wears its action's glyph (a screenshot an image, a click a pointer, typing a keyboard); only the fold row
/// wears the computer's or the browser's. The phrases come from core's own phrase code, so a new action cannot slip by.
#[test]
fn each_step_wears_its_actions_glyph_not_its_groups() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/core/src/event.rs")).unwrap();
    let body = |from: &str, to: &str| -> String {
        let at = src.find(from).unwrap_or_else(|| panic!("{from}"));
        let rest = &src[at..];
        rest[..rest.find(to).unwrap_or_else(|| panic!("{to}"))].to_string()
    };
    let quoted = |text: String, mark: &str| -> Vec<String> {
        text.lines().filter_map(|l| l.split_once(mark)).map(|(_, r)| r.split('"').next().unwrap_or_default().to_string()).filter(|s| !s.is_empty()).collect()
    };
    let mut phrases = quoted(body("pub fn computer_phrase(", "let app"), "=> \"");
    phrases.extend(quoted(body("fn browser_phrase(", "\n}\n"), "=> (\""));
    // Controls: the scan finds a computer phrase and a browser phrase it must, and a catch-all keeps its group's glyph.
    assert!(phrases.iter().any(|p| p == "Typed") && phrases.iter().any(|p| p == "Clicked on the page"), "{phrases:?}");
    const CATCH_ALL: [&str; 3] = ["Used the computer", "Acted on the page", "Browsed"];
    assert!(CATCH_ALL.iter().all(|c| phrases.iter().any(|p| p == c)), "{phrases:?}");
    for p in &phrases {
        let g = super::shots::action_glyph(p);
        if CATCH_ALL.contains(&p.as_str()) {
            assert_eq!(g, None, "{p}: a catch-all keeps its group's glyph");
            continue;
        }
        let g = g.unwrap_or_else(|| panic!("{p}: no glyph of its own"));
        assert!(!["monitor", "globe"].contains(&g), "{p}: wears its group's glyph");
        // The closed line counts these glyphs as searches, reads, edits and commands, and a read or edit opens a file.
        assert!(!["search", "file", "code", "play"].contains(&g), "{p}: {g} would read as another kind of step");
        assert!(nova_kit::icons::path(g).is_some(), "{p}: {g} is no kit icon");
    }

    // A run: each row wears its action's glyph and still folds with its group, whose row keeps the group's glyph.
    let app = json!({"app": "Numbers"});
    let mut b = Builder::new(true, Mark::Lead);
    b.live = true;
    let mut items = vec![];
    let events = [
        computer_call("c1", json!({"action": "screenshot", "target": app})),
        computer_call("c2", json!({"action": "left_click", "coordinate": [640, 410], "target": app})),
        computer_call("c3", json!({"action": "type", "text": "761", "target": app})),
        browser_call("b1", "browser_open", json!({"url": "https://staging.example.com/signup"}), page("open", None)),
        browser_call("b2", "browser_screenshot", json!({}), page("screenshot", None)),
        browser_call("b3", "browser_click", json!({"ref": "e3"}), page("click", None)),
        vec![json!({"type": "done"})],
    ];
    feed(&mut b, &mut items, &events.concat());
    let steps = steps_of(&items);
    assert_eq!(steps.iter().map(|s| s.glyph).collect::<Vec<_>>(), ["image", "pointer", "keyboard", "link", "image", "pointer"], "{steps:?}");
    use super::shots::Run;
    assert_eq!(super::shots::runs(&steps), [Run::Fold(Drove::Computer, 0..3), Run::Fold(Drove::Browser, 3..6)], "{steps:?}");
}

/// A type step quotes what it typed, cut at [`super::shots::SAID_MAX`] characters with an ellipsis, before the app it
/// typed in; the browser's write quotes its text too.
#[test]
fn a_type_step_shows_what_it_typed_cut_past_the_limit() {
    let app = json!({"app": "Numbers"});
    let long = "Quarterly signups from the launch page and the newsletter";
    assert!(long.chars().count() > super::shots::SAID_MAX);
    let got = said(vec![
        computer_call("c1", json!({"action": "type", "text": "761", "target": app})),
        computer_call("c2", json!({"action": "type", "text": long, "target": app})),
    ]);
    let cut: String = long.chars().take(super::shots::SAID_MAX - 1).collect();
    assert_eq!(got, ["Typed \"761\" in Numbers".to_string(), format!("Typed \"{}\u{2026}\" in Numbers", cut.trim_end())]);
    let quote = got[1].split('"').nth(1).unwrap();
    assert!(quote.chars().count() <= super::shots::SAID_MAX, "{quote}");
    let w = json!({"ref": "e2", "text": "maya@example.com"});
    assert_eq!(said(vec![browser_call("b1", "browser_write", w, page("write", None))]), ["Typed \"maya@example.com\""]);
}

/// A click names its element only when the tool gave one: the computer's named control, or what a browser click on a
/// ref clicked. A click at a point keeps "Clicked in Numbers"; nothing is made up.
#[test]
fn a_coordinate_only_click_keeps_the_app_name() {
    let app = json!({"app": "Numbers"});
    let got = said(vec![
        computer_call("c1", json!({"action": "left_click", "coordinate": [640, 410], "target": app})),
        computer_call("c2", json!({"action": "left_click", "element": "Save", "target": app})),
    ]);
    assert_eq!(got, ["Clicked in Numbers", "Clicked \"Save\" in Numbers"]);
    let got = said(vec![
        browser_call("b1", "browser_click", json!({"ref": "e3"}), page("click", Some("Updates"))),
        browser_call("b2", "browser_click", json!({"x": 5.0, "y": 5.0}), page("click", None)),
    ]);
    assert_eq!(got, ["Clicked \"Updates\"", "Clicked on the page"], "the name outlives the call's end; a point names nothing");
}
