//! Max's walk, Nov 27 17:39 and 17:54, lane T (the transcript): each test fails on main 2285f44ee.
#![cfg(test)]
use gpui::{Entity, TestAppContext, VisualTestContext};
use nova_kit::icons::Mark;
use nova_kit::MarkState;

use super::data::{self, ChatSource, Item, Step, Who, Work};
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

fn open<'a>(cx: &'a mut TestAppContext, key: &str) -> (Entity<ThreadView>, &'a mut VisualTestContext) {
    init(cx);
    let key = key.to_string();
    cx.add_window_view(move |_, cx| ThreadView::new(data::Fixtures.thread(&key), cx))
}

fn sel(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn step(glyph: &'static str, text: &str, running: bool) -> Step {
    Step { glyph, text: text.to_string().into(), meta: None, running, failed: false, opens: None, call: None }
}

fn thinking(mark: Mark) -> Item {
    Item::Thinking { mark, state: MarkState::Thinking, label: "Thinking".into(), subs: vec![] }
}

fn live_turn(v: &mut ThreadView, events: &[serde_json::Value], cx: &mut gpui::Context<ThreadView>) {
    v.set_items(vec![thinking(Mark::Lead)]);
    let mut b = super::real::Builder::new(v.model.kind.direct(), Mark::Lead);
    b.live = true;
    v.live = Some(b);
    for e in events {
        v.demo_event(e.clone(), cx);
    }
}

/// T1 (16, 19, 20): "I don't want to see a double working thing." A turn that ran a step and then spoke kept its run's
/// row ("Worked for 1s", "Looked up artifact types") and a second live "Working" row under it. One track: the live row
/// folds into the turn's work row, in a Pilot DM and in a channel alike.
#[gpui::test]
fn t1_a_live_turn_is_one_track(cx: &mut TestAppContext) {
    for key in ["dm:Lead", "site-launch"] {
        let (view, cx) = open(cx, key);
        let events = [
            serde_json::json!({ "type": "step", "kind": "search", "label": "Looked up", "target": "artifact types", "status": "done" }),
            serde_json::json!({ "type": "text", "delta": "I'll take this to be codeforge." }),
        ];
        view.update(cx, |v, cx| live_turn(v, &events, cx));
        frames(cx);
        let (items, folded) = view.read_with(cx, |v, _| {
            let k = v.thinking_ix().expect("the turn still runs");
            (v.model.items.clone(), v.hidden(k))
        });
        assert!(folded, "{key}: the live row is folded into the turn's track: {items:?}");
        assert!(cx.debug_bounds("live-label").is_none(), "{key}: no second working line is drawn");
    }
}

/// T7 (22) and T2 (22: raw backticks in the thread panel): a thread opened from a channel's post showed the post's first
/// line as plain text and nothing else. It shows the post as the conversation does: its track, its words as Markdown and
/// what it made.
#[gpui::test]
fn t7_a_thread_opened_from_a_post_shows_its_whole_reply(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "site-launch");
    cx.simulate_resize(gpui::size(gpui::px(1600.), gpui::px(1000.)));
    let mut post = Item::message(
        Who::Pilot(Mark::Lead),
        "5:48 PM",
        vec![data::t("I'll take this to be `codeforge`.\n\nConfirmed it has no changes.\n\n- `README.md`\n- `MISSION.md`")],
    );
    if let Item::Message { work, products, .. } = &mut post {
        *work = Some(Work { duration: "15s".into(), steps: vec![step("file", "Read README.md", false)], collapsed: true });
        products.push(super::products::file_chip("/tmp/site/brief.html").expect("a page"));
    }
    view.update(cx, |v, _| v.set_items(vec![post]));
    frames(cx);
    cx.update(|w, cx| view.update(cx, |v, cx| v.open_thread_panel(0, None, w, cx)));
    frames(cx);
    let panel = cx.debug_bounds("thread-panel").expect("the thread panel");
    for sel in ["work-row-0", "md-list", "made-0-0"] {
        let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel}"));
        assert!(panel.contains(&b.center()), "{sel} is drawn in the panel: {b:?} in {panel:?}");
    }
}

fn built(dm: bool, events: &[serde_json::Value]) -> Vec<Item> {
    let mut b = super::real::Builder::new(dm, Mark::Lead);
    b.live = true;
    let mut items = vec![Item::bubble("check my email tools")];
    for (k, e) in events.iter().enumerate() {
        b.event(&mut items, e, 1_000 * k as i64);
    }
    items
}

fn tracks(items: &[Item]) -> Vec<Vec<String>> {
    items.iter().filter_map(|i| match i {
        Item::Activity { steps, .. } => Some(steps.iter().map(|s| s.text.to_string()).collect()),
        _ => None,
    }).collect()
}

/// T12 (1754/05): one action drew two rows, Nova's own ("Opened a sub-thread", "Asked the person") and the agent's
/// with its words. One row per action, the fuller words kept.
#[test]
fn t12_one_action_is_one_row() {
    let ev = |kind: &str, label: &str, target: &str| serde_json::json!({ "type": "step", "kind": kind, "label": label, "target": target, "status": "done" });
    let items = built(true, &[
        ev("tool", "Opened a sub-thread", ""),
        ev("tool", "Opened a sub-thread", "Check email tools and report the five most recent emails"),
        ev("tool", "Asked the person", ""),
        ev("tool", "Asked the person", "Which email provider should I use?"),
    ]);
    assert_eq!(
        tracks(&items),
        [vec!["Opened a sub-thread Check email tools and report the five most recent emails".to_string(), "Asked the person Which email provider should I use?".to_string()]],
        "{items:?}"
    );
}

/// T12: a tool's raw name ("plugin_management.search_plugins in codex_apps") reads as words; the raw name waits for the
/// row to be opened.
#[test]
fn t12_a_raw_tool_name_reads_as_words() {
    let said = super::items::step_said(&step("wrench", "Used plugin_management.search_plugins in codex_apps", false));
    assert_eq!(said.as_ref(), "Used search plugins");
    assert_eq!(super::items::step_said(&step("wrench", "Checked workspace", false)).as_ref(), "Checked workspace", "human words stay");
}

/// T12 and T11 (1754/03, 04, 05): one turn drew "Worked for 1s", a lone "Always allow" pill, then "Worked for 2s". The
/// turn is one track, and the answered approval is a quiet line in it.
#[test]
fn t11_an_answered_approval_is_a_line_in_the_one_track() {
    let ev = |label: &str| serde_json::json!({ "type": "step", "kind": "read", "label": label, "target": "", "status": "done" });
    let approval = serde_json::json!({ "type": "approval", "id": "ap1", "label": "Run a command?", "tool": "Bash", "input": { "command": "ls" } });
    let mut items = built(true, &[ev("Read the thread"), approval, ev("Checked workspace")]);
    for i in items.iter_mut() {
        if let Item::PilotLine { question: Some(q), .. } = i {
            q.other = "".into();
            q.picked = Some(1);
        }
    }
    super::real::fold_work(&mut items);
    let t = tracks(&items);
    assert_eq!(t.len(), 1, "one track: {items:?}");
    assert!(t[0].iter().any(|s| s.starts_with("Always allowed")), "the answer is a line in it: {t:?}");
    assert!(!items.iter().any(|i| matches!(i, Item::PilotLine { question: Some(_), .. })), "no pill: {items:?}");
}

/// T4 and T13 (18, 1754/06): the hover actions sat on a post's words and on its chips. On hover they stand clear of the
/// words: on the name line for a post under its name, beside the column for a post that continues its speaker's run.
#[gpui::test]
fn t4_the_hover_actions_never_sit_on_the_words(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "site-launch");
    cx.simulate_resize(gpui::size(gpui::px(1600.), gpui::px(1000.)));
    let long = "I read the README and the mission, checked the build and the open branches, and wrote the brief for the launch page so you can look it over before it goes out.";
    view.update(cx, |v, _| {
        v.set_items(vec![
            Item::message(Who::Pilot(Mark::Lead), "5:48 PM", vec![data::t(long)]),
            Item::message(Who::Pilot(Mark::Lead), "5:48 PM", vec![data::t(long)]),
        ])
    });
    frames(cx);
    for ix in [0usize, 1] {
        let row = cx.debug_bounds(sel(format!("msg-row-{ix}"))).expect("the row");
        cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
        frames(cx);
        let words = cx.debug_bounds(sel(format!("msg-text-{ix}"))).expect("the words");
        let reply = cx.debug_bounds(sel(format!("reply-{ix}"))).unwrap_or_else(|| panic!("row {ix}: the actions show on hover"));
        assert!(!reply.intersects(&words), "row {ix}: the actions stand clear of the words: {reply:?} on {words:?}");
    }
}

/// T9 (17): "Output something and then hid the output again. When hovering it, I don't like the hover." A made page's
/// chip opened a card under the pointer and dropped it when the pointer left. A hover opens nothing; a click opens it.
#[gpui::test]
fn t9_a_hover_on_a_made_chip_opens_no_card(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "site-launch");
    let mut post = Item::message(Who::Pilot(Mark::Lead), "5:48 PM", vec![data::t("Made the brief.")]);
    if let Item::Message { products, .. } = &mut post {
        products.push(super::products::file_chip("/tmp/site/brief.html").expect("a page"));
    }
    view.update(cx, |v, _| v.set_items(vec![post]));
    frames(cx);
    let chip = cx.debug_bounds("made-0-0").expect("the chip");
    cx.simulate_mouse_move(chip.center(), None, gpui::Modifiers::none());
    frames(cx);
    assert!(cx.debug_bounds("link-card").is_none() && cx.debug_bounds("doc-peek").is_none(), "a hover opens no card");
}

/// T5 (03, 11): "some of the text looks either too big or too wide." On a wide window an answer's words ran the whole
/// coding column (about 950 wide in 03). They stop at BRAND's reading measure: 680, a coding thread 800.
#[gpui::test]
fn t5_an_answer_reads_at_the_reading_measure(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "site-launch");
    cx.simulate_resize(gpui::size(gpui::px(2000.), gpui::px(1000.)));
    let long = "I read the README and the mission, checked the build and the open branches, and wrote the brief for the launch page so you can look it over before it goes out to the team this week.";
    for coding in [false, true] {
        view.update(cx, |v, _| {
            v.coding = coding;
            v.set_items(vec![Item::message(Who::Pilot(Mark::Lead), "5:48 PM", vec![data::t(&format!("{long} {long}"))])]);
        });
        frames(cx);
        let words = cx.debug_bounds("msg-text-0").expect("the words");
        let most = if coding { 800.0 } else { 680.0 }; // BRAND §6, "Reading column"
        assert!(f32::from(words.size.width) <= most + 0.5, "coding {coding}: {words:?} wider than {most}");
    }
}

/// T8 (1255/08, 1739/03): "I can't click anything like preview, files." A file an answer names in code (`src/lib.rs`,
/// `README.md`) drew as dead text. It is a link that opens the file in Nova.
#[gpui::test]
fn t8_a_file_named_in_an_answer_opens(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "site-launch");
    view.update(cx, |v, _| {
        v.coding = true;
        v.set_items(vec![Item::message(Who::Pilot(Mark::Lead), "5:48 PM", vec![data::t("Read `src/lib.rs` and `README.md`.")])]);
    });
    frames(cx);
    assert!(cx.debug_bounds("md-link").is_some(), "the names are links");
}

/// T1: the track's words. A finished run reads "Worked for", the same row while its turn goes on "Working for".
#[test]
fn t1_the_track_reads_working_until_the_turn_ends() {
    use super::items::work_words;
    let steps = [step("search", "Looked up artifact types", false)];
    let d: gpui::SharedString = "3s".into();
    assert_eq!(work_words(&d, &steps, true, true), ("Working for 3s".into(), true));
    let (done, live) = work_words(&d, &steps, true, false);
    assert!(done.starts_with("Worked for 3s") && !live, "{done}");
}

/// T10 (1754/03, 04: "in the Shipper c", "your five la"): the run settled while the pacer still held the end of the
/// answer, and the turn's end dropped it. A settled run shows all of it.
#[gpui::test]
fn t10_a_settled_run_shows_the_text_its_pacer_still_held(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "dm:Lead");
    view.update(cx, |v, cx| {
        live_turn(v, &[serde_json::json!({ "type": "text", "delta": "Hi! You're in the Personal workspace, in the Shipper c" })], cx);
        v.hold_paced(vec![serde_json::json!({ "type": "text", "delta": "hat Harbor set up." }), serde_json::json!({ "type": "done" })]);
        v.settle_stream(cx);
        v.end_turn(cx);
    });
    let said: String = view.read_with(cx, |v, _| {
        v.model.items.iter().filter_map(|i| match i {
            Item::PilotLine { text, .. } => Some(text.to_string()),
            _ => None,
        }).collect()
    });
    assert!(said.ends_with("in the Shipper chat Harbor set up."), "{said:?}");
}

/// T8: which words in code are a file (a path or a name with a file's extension) and which are not.
#[test]
fn t8_a_file_name_in_code_is_told_from_code() {
    use super::items::named_file;
    for f in ["src/lib.rs", "README.md", "./notes.txt", "/Users/me/Site Plans/brief.md", "Cargo.toml"] {
        assert!(named_file(f).is_some(), "{f} is a file");
    }
    for c in ["ui.coding", "1.2.3", "cargo test", "tree.html", "https://x.dev/a.md", "*.rs", "e.g.", "foo.bar()"] {
        assert!(named_file(c).is_none(), "{c} is not a file to open here");
    }
}

/// T6 (15 against Grok's 12): inline code in a Pilot's bubble had no fill of its own (the bubble and the code fill are
/// one grey), so `thread_child` read as loose words with gaps. Its fill differs from the page and the bubble in both
/// themes.
#[test]
fn t6_inline_code_shows_on_a_bubble() {
    for t in [nova_kit::Theme::light(), nova_kit::Theme::dark()] {
        let fill = nova_kit::markdown::code_fill(&t);
        assert!(fill != t.bubble && fill != t.bg, "{fill:?} on bubble {:?} and page {:?}", t.bubble, t.bg);
    }
}

/// Walk r6, 05 (coordinator on burst-light-1): the reply streamed while a "Thinking" row trailed under it. Once the
/// Pilot's words arrive the live row folds away: the reply is the turn's live line, and the box's stop says it runs.
#[gpui::test]
fn the_thinking_row_folds_away_once_the_reply_streams(cx: &mut TestAppContext) {
    for key in ["dm:Lead", "site-launch"] {
        let (view, cx) = open(cx, key);
        view.update(cx, |v, cx| live_turn(v, &[], cx));
        frames(cx);
        assert!(cx.debug_bounds("live-label").is_some(), "{key} control: before any words the live row draws");
        let text = serde_json::json!({ "type": "text", "delta": "Here is the plan for this week." });
        view.update(cx, |v, cx| v.demo_event(text, cx));
        frames(cx);
        let (items, hidden) = view.read_with(cx, |v, _| {
            let k = v.thinking_ix().expect("the turn still runs");
            (v.model.items.clone(), v.hidden(k))
        });
        assert!(hidden, "{key}: the live row under the streaming reply is folded: {items:?}");
        assert!(cx.debug_bounds("live-label").is_none(), "{key}: no Thinking row trails the reply");
    }
}
