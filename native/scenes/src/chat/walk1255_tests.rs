//! Max's walk of Nov 27 12:55, lane T (the transcript): each test fails on main 86a785af3.
#![cfg(test)]
use gpui::{Entity, TestAppContext, VisualTestContext};
use nova_kit::icons::Mark;
use nova_kit::MarkState;

use super::data::{self, Item, Step, Who};
use super::view::ThreadView;
use super::data::ChatSource;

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

const RAW: &str = "cd \"/Users/sam/Projects/site\" && pwd && find . -not -path '*/.git*' -not -path '*/node_modules*' | head -50";

fn step(glyph: &'static str, text: &str, running: bool) -> Step {
    Step { glyph, text: text.to_string().into(), meta: None, running, failed: false, opens: None, call: None }
}

fn work(mark: Mark, steps: Vec<Step>, collapsed: bool) -> Item {
    Item::Activity { mark, verb: "worked".into(), duration: "4s".into(), steps, closing: None, collapsed }
}

fn thinking(mark: Mark) -> Item {
    Item::Thinking { mark, state: MarkState::Working, label: "Thinking".into(), subs: vec![] }
}

/// T2 (07, 16): the live line under a turn repeated the step the Worked row already held ("Ran cd ..." twice). After a
/// step it says only that the turn is working. Contract change, walk r6: in a room the line also says who, as
/// the Pilots "do their thinking inside [their own] chat ... and they report back in the group chat" (Max): the room's
/// one quiet line is "Lead is working".
#[gpui::test]
fn t2_the_live_line_never_repeats_a_step(cx: &mut TestAppContext) {
    for (key, says) in [("dm:Lead", "Working"), ("site-launch", "Lead is working")] {
        let (view, cx) = open(cx, key);
        view.update(cx, |v, cx| {
            v.set_items(vec![thinking(Mark::Lead)]);
            let mut b = super::real::Builder::new(v.model.kind.direct(), Mark::Lead);
            b.live = true;
            v.live = Some(b);
            v.demo_event(serde_json::json!({ "type": "step", "kind": "term", "label": "Ran", "target": RAW, "status": "done" }), cx);
        });
        let items = view.read_with(cx, |v, _| v.model.items.clone());
        let label = items.iter().find_map(|i| match i {
            Item::Thinking { label, .. } => Some(label.to_string()),
            _ => None,
        });
        assert_eq!(label.as_deref(), Some(says), "{key}: the live line after a step: {items:?}");
    }
}

/// T2 (07, 14, 16): a command step reads as a short human label; its raw command waits for the row to be opened.
#[test]
fn t2_a_command_step_reads_as_a_short_human_label() {
    use super::items::step_said;
    let said = |t: &str, running: bool| step_said(&step("play", t, running)).to_string();
    assert_eq!(said(&format!("Ran {RAW}"), false), "Listed the folder");
    assert_eq!(said("Ran ls -lat \"/Users/sam/Projects/site\" | head -30", false), "Listed the folder");
    assert_eq!(said("Ran cd /Users/sam/Projects/app && sed -n 1,50p AGENTS.md; echo \"-----\"", false), "Read a file");
    assert_eq!(said("Ran rg -n working_line native", false), "Searched the code");
    assert_eq!(said("Ran npm test", false), "Ran a command");
    assert_eq!(said("Ran npm test", true), "Running a command");
    assert_eq!(said(r"Ran C:\tools\rg.exe -n signup src", false), "Searched the code");
    // A command that may write, or one it cannot read for sure, never names a read or a listing.
    for may_write in [
        "Ran cat > index.html <<'EOF'\n<html></html>\nEOF",
        "Ran sed -i s/a/b/ file",
        "Ran sed -n 'w out.txt' file",
        "Ran find . -name '*.log' -delete",
        "Ran find . -name '*.tmp' -exec rm {} \\;",
        "Ran ls | tee out.txt",
        "Ran echo hi > a.txt",
        "Ran cat build.sh | sh",
        "Ran tree -o tree.txt",
        "Ran grep -rl old src | xargs sed -i s/old/new/",
        "Ran cat a.txt >> b.txt",
        "Ran ls && rm -rf dist",
    ] {
        assert_eq!(said(may_write, false), "Ran a command", "{may_write}");
    }
    assert_eq!(said(&format!("Ran {RAW}"), true), "Listing the folder");
    // Words that are already human stay as they are.
    assert_eq!(step_said(&step("code", "Edited src/signup/SignupForm.tsx", false)).as_ref(), "Edited src/signup/SignupForm.tsx");
    assert_eq!(step_said(&step("file", "Read AGENTS.md", false)).as_ref(), "Read AGENTS.md");
}

/// T2: the command itself shows only once its row is opened, in full, never clipped at the window edge.
#[gpui::test]
fn t2_the_raw_command_shows_only_when_its_row_is_opened(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "site-launch");
    cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(800.)));
    view.update(cx, |v, _| {
        v.coding = true;
        v.set_items(vec![work(Mark::Lead, vec![step("play", &format!("Ran {RAW}"), false)], false)]);
    });
    frames(cx);
    if cx.debug_bounds("step-press-0-0").is_none() {
        view.update(cx, |v, cx| v.toggle_activity(0, cx));
        frames(cx);
    }
    let row = cx.debug_bounds("step-press-0-0").expect("the step's row");
    assert!(cx.debug_bounds("step-cmd-0-0").is_none(), "control: the command is folded");
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    frames(cx);
    let cmd = cx.debug_bounds("step-cmd-0-0").expect("opened, the command shows");
    assert!(f32::from(cmd.right()) <= 900.0, "the command wraps inside the window: {cmd:?}");
}

/// T2 (07, 16): a live run's closed line, a long command running, ends inside the column with an ellipsis.
#[gpui::test]
fn t2_a_running_line_stays_inside_the_column(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "dm:Lead");
    cx.simulate_resize(gpui::size(gpui::px(720.), gpui::px(700.)));
    view.update(cx, |v, _| v.set_items(vec![work(Mark::Lead, vec![step("play", &format!("Ran {RAW} {RAW}"), true)], true)]));
    frames(cx);
    let line = cx.debug_bounds("work-row-0").expect("the working line");
    assert!(f32::from(line.right()) <= 720.0, "inside the window: {line:?}");
}

/// T1 (04, 07, 12): a coding thread and a plain agent chat draw no face on the live line or a run; a Pilot chat draws
/// one face per turn, never a second. Rewritten for Max's walk, Nov 27 17:39 (T1, "one clean track"): the live line
/// folds into the turn's work row, so the one face leads that row.
#[gpui::test]
fn t1_activity_rows_carry_no_face(cx: &mut TestAppContext) {
    let running = || work(Mark::Lead, vec![step("play", "Ran npm test", true)], true);
    {
        let (view, cx) = open(cx, "dm:Lead");
        view.update(cx, |v, _| v.set_items(vec![running(), thinking(Mark::Lead)]));
        frames(cx);
        assert!(cx.debug_bounds("dm-thinking-face-0").is_some(), "control: the Pilot chat's live track has its face");
        assert!(cx.debug_bounds("dm-thinking-face-1").is_none(), "no second face on a second line");
    }
    {
        let (view, cx) = open(cx, "dm:Priya Shah");
        view.update(cx, |v, _| v.set_items(vec![running(), thinking(Mark::Lead)]));
        frames(cx);
        assert!(cx.debug_bounds("work-row-0").is_some(), "control: the live track draws");
        for ix in 0..2 {
            assert!(cx.debug_bounds(sel(format!("dm-thinking-face-{ix}"))).is_none(), "a chat with no Pilot: no face on row {ix}");
        }
    }
}

/// T1 (14, 16): in a channel the Pilot's post names it once per turn; the live line under its own post draws no
/// second face.
#[gpui::test]
fn t1_a_channel_names_the_pilot_once_per_turn(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "site-launch");
    let post = || Item::message(Who::Pilot(Mark::Lead), "1:01 PM", vec![data::t("Going fine.")]);
    view.update(cx, |v, _| v.set_items(vec![thinking(Mark::Lead)]));
    frames(cx);
    assert!(cx.debug_bounds("live-face").is_some(), "control: a live line that opens the turn has its face");
    view.update(cx, |v, _| v.set_items(vec![post(), thinking(Mark::Lead)]));
    frames(cx);
    assert!(cx.debug_bounds("live-face").is_none(), "under its own post the live line has no second face");
}

/// T4 (10, 18): an answer in the prompt's shape drew through a second renderer: raw backticks, no wrapping, and
/// chips cut from its lines (`tree-sketch.html"` (exit 0)`, an artifact id). Every reply is the one Markdown body; a
/// chip comes only from a real file or link and shows its clean name.
#[gpui::test]
fn t4_a_shaped_answer_draws_through_markdown_with_clean_chips(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "site-launch");
    cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(800.)));
    let shaped = "Opened `tree-sketch.html` in your default browser, and the layout and the light and dark themes are still unchecked because I have not looked at the rendered page yet.\nDid: ran `open` on the file; it exited 0 with no error.\n- `open \"/Users/sam/Projects/site/tree-sketch.html\"` (exit 0)\n- 1pEQx2huSfwBvtaA79iXyS` (private, only you can open it)\nNext: say if it looks wrong.";
    view.update(cx, |v, _| v.set_items(vec![Item::message(Who::Pilot(Mark::Lead), "1:01 PM", vec![data::t(shaped)])]));
    frames(cx);
    assert!(cx.debug_bounds("msg-text-0").is_some(), "the reply's own body");
    for k in 0..4 {
        assert!(cx.debug_bounds(sel(format!("answer-out-0-{k}"))).is_none(), "no chip cut from line {k}");
    }
    assert!(cx.debug_bounds("answer-verdict-0").is_none(), "no second renderer");
    let body = cx.debug_bounds("msg-text-0").unwrap();
    assert!(f32::from(body.right()) <= 900.0, "the words wrap in the column: {body:?}");
    let chips = super::products::page_refs(&super::markdown::doc(shaped));
    assert!(!chips.is_empty(), "control: the page it names is a chip");
    for c in &chips {
        assert!(!c.name.contains(['`', '"', '(', ' ']), "a clean name: {:?}", c.name);
    }
}

/// T3 (08): a page the run wrote showed twice, its chip and a second "Page Open" card floating over the live line.
/// One chip, in flow: a page named in the words that is also the run's product is not drawn again, and hovering a
/// chip with nothing more to say opens no second card.
#[gpui::test]
fn t3_a_made_page_is_one_chip(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "site-launch");
    let mut post = Item::message(Who::Pilot(Mark::Lead), "1:01 PM", vec![data::t("Made a new tree page at `tree-sketch.html`.")]);
    if let Item::Message { products, .. } = &mut post {
        products.push(super::products::file_chip("/tmp/site/tree-sketch.html").expect("a page is a product"));
    }
    view.update(cx, |v, _| v.set_items(vec![post]));
    frames(cx);
    assert!(cx.debug_bounds("made-0-0").is_some(), "control: the product's chip");
    assert!(cx.debug_bounds("page-ref-0-0").is_none(), "the same page is not a second chip");
    view.update(cx, |v, cx| {
        v.hover_at = Some((3, 0));
        cx.notify();
    });
    frames(cx);
    let chip = cx.debug_bounds("made-0-0").expect("the chip");
    let card = cx.debug_bounds("link-card").expect("the hover card");
    let mid = |b: gpui::Bounds<gpui::Pixels>| f32::from(b.top() + b.size.height / 2.0);
    assert!((mid(card) - mid(chip)).abs() <= 1.0 && card.size.height <= chip.size.height, "the card is the chip grown, not a second one under it: {card:?} {chip:?}");
}

/// T7 (12): after the answer the question showed three times; Claude's AskUserQuestion step is the card itself, never
/// also a step row, in whichever order the two arrive. A question with no card keeps its step.
#[test]
fn t7_a_vendor_question_is_not_a_step() {
    use serde_json::json;
    let question = "What color do you want the tree to be?";
    let asked = json!({ "type": "step", "kind": "tool", "label": "Asked", "target": question, "status": "done" });
    let card = json!({ "type": "approval", "id": "ap1", "label": "Ask", "tool": "AskUserQuestion",
        "input": { "questions": [{ "question": question, "options": [{ "label": "Green" }, { "label": "Blue" }] }] } });
    let ran = json!({ "type": "step", "kind": "term", "label": "Ran", "target": "npm test", "status": "done" });
    let run = |events: &[&serde_json::Value]| {
        let (mut b, mut items) = (super::real::Builder::new(true, Mark::Lead), Vec::new());
        b.live = true;
        for e in events {
            b.event(&mut items, e, 0);
        }
        items
    };
    let asked_rows = |items: &[Item]| items.iter().filter(|i| matches!(i, Item::Activity { steps, .. } if steps.iter().any(|s| s.text.starts_with("Asked")))).count();
    let cards = |items: &[Item]| items.iter().filter(|i| matches!(i, Item::PilotLine { question: Some(_), .. })).count();
    for order in [[&card, &asked, &ran], [&asked, &card, &ran]] {
        let items = run(&order);
        assert_eq!((asked_rows(&items), cards(&items)), (0, 1), "one card, no Asked step: {items:?}");
        assert!(items.iter().any(|i| matches!(i, Item::Activity { steps, .. } if steps.iter().any(|s| s.text.contains("npm test")))), "control: another step still draws");
    }
    assert_eq!(asked_rows(&run(&[&asked, &ran])), 1, "a question whose card never came keeps its step");
}

/// T8 (16): opening a message's thread drew the empty channel title ("# Thread") in the panel and kept the chat box's
/// "Replying to Lead" bar. One of them: the panel, with the parent on top and no empty title.
#[gpui::test]
fn t8_a_thread_opened_from_a_message_is_the_one_reply_place(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "site-launch");
    let post = Item::message(Who::Pilot(Mark::Lead), "1:01 PM", vec![data::t("Going fine. This chat has no research task yet.")]);
    view.update(cx, |v, _| v.set_items(vec![post]));
    frames(cx);
    view.update(cx, |v, _| v.replying = super::data::Quote::of(&v.model.items[0]));
    frames(cx);
    assert!(cx.debug_bounds("reply-quote").is_some(), "control: the quote bar");
    cx.update(|w, cx| view.update(cx, |v, cx| v.open_thread_panel(0, None, w, cx)));
    frames(cx);
    assert!(cx.debug_bounds("thread-panel-parent").is_some(), "the parent on top");
    assert!(cx.debug_bounds("reply-quote").is_none(), "not also the chat box's quote");
    assert!(cx.debug_bounds("thread-empty-title").is_none(), "no empty channel title in the panel");
}

/// Guard: a reply draws only through `reply_text`, and a run's row is built only in items.rs.
#[test]
fn guard_one_reply_renderer_and_one_activity_row_builder() {
    let items = include_str!("items.rs");
    let body = |name: &str| -> &str {
        let at = items.find(&format!("\nfn {name}(")).unwrap_or_else(|| panic!("fn {name}"));
        let rest = &items[at..];
        &rest[..rest.find("\n}\n").expect("its end")]
    };
    let bypass = |src: &str| ["refs::flow(", "doc_view(", "markdown::view(", "answer_of(", "label(text"].iter().any(|p| src.contains(p));
    assert!(bypass("fn message() { div().child(super::refs::flow(ix, body, view, window, cx)) }"), "control: a hand renderer is caught");
    for f in ["message", "pilot_line"] {
        let b = body(f);
        assert!(b.contains("reply_text("), "{f}: its words go through reply_text");
        assert!(!bypass(b), "{f}: draws words around the one renderer");
    }
    assert!(!items.contains("fn answer_card("), "no second renderer for shaped answers");
    // A hand-built working line is a chevron and shimmering words in one file; only the kit's items.rs may hold both.
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    let mut found = Vec::new();
    let mut dirs = vec![std::path::PathBuf::from(root)];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let src = std::fs::read_to_string(&p).unwrap();
                let live = src.split("#[cfg(test)]\nmod ").next().unwrap_or_default();
                if live.contains("shimmer_text(") && live.contains("\"chevron-right\"") {
                    found.push(p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    assert_eq!(found, ["chat/items.rs"], "control and rule: the kit holds the one working line, no other file builds one");
}

/// T5 (08, 10: "pills are thin, not consistent"; CHECK T-8): a reply's product chip, the page chip under its words and a
/// file attached in the same column are one chip: BRAND's File, grey, 32 high, corners 12, no outline.
#[gpui::test]
fn t5_the_transcripts_chips_are_one_chip_look(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "site-launch");
    let mut post = Item::message(Who::Pilot(Mark::Lead), "1:01 PM", vec![data::t("Made `tree-sketch.html` and `tree-gallery.html`.")]);
    if let Item::Message { products, .. } = &mut post {
        products.push(super::products::file_chip("/tmp/site/tree-sketch.html").expect("a page"));
    }
    view.update(cx, |v, _| v.set_items(vec![post]));
    frames(cx);
    let tile = super::refs::FILE_TILE_H;
    for s in ["made-0-0", "page-ref-0-0"] {
        let b = cx.debug_bounds(s).unwrap_or_else(|| panic!("{s}"));
        assert!((f32::from(b.size.height) - tile).abs() < 0.5, "{s}: the file chip's height, not {:?}", b.size);
    }
    assert_eq!((super::items::DOC_CHIP_H, super::items::DOC_CHIP_R), (tile, super::refs::FILE_TILE_R), "the File chip's height and corners");
    let src = include_str!("items.rs");
    let body = src.split("\nfn doc_chip(").nth(1).expect("doc_chip");
    let body = &body[..body.find("\nfn ").unwrap_or(body.len())];
    assert!(!body.contains(".border("), "a grey chip, no outline");
}

/// T6 (09): the last answer sat 10 over the chat box; the end of the talk keeps the kit's 24.
#[gpui::test]
fn t6_the_transcript_ends_the_kit_gap_over_the_box(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "site-launch");
    let talk = (0..40).map(|k| Item::message(Who::Pilot(Mark::Lead), "1:01 PM", vec![data::t(&format!("Line {k}: say if you want me to render it."))])).collect();
    view.update(cx, |v, _| v.set_items(talk));
    frames(cx);
    let row = cx.debug_bounds("msg-row-39").expect("the last answer");
    let boxed = cx.debug_bounds("composer-site-launch-box").expect("the chat box");
    let gap = f32::from(boxed.top() - row.bottom());
    assert!((gap - nova_kit::units::sp_12).abs() < 0.5, "the last row ends {gap} over the box");
}

/// T4 (10, 18; CHECK T-1): an answer in the prompt's shape draws as the verdict, what it did and the next step as
/// paragraphs of their own, each output a list item by its name. Raw, "Next:" fell into the last bullet, "Did:" read
/// as a form label and a whole Windows path was a bullet.
#[test]
fn t4_a_shaped_answer_reads_as_prose_a_list_and_its_next_step() {
    use nova_kit::markdown::{Block, Doc};
    let shaped = "The signup form is live on staging.\nDid: built the form and ran the checks.\n- C:/Users/sam/OneDrive/Documents/Projects/LAW TEST/launch-site/\n- `signup.html`\n- `cargo test -p signup`\n- https://staging.example.com/signup\nNext: point the main site at it.";
    let doc = super::items::reply_doc(&[data::t(shaped)], &nova_kit::Theme::light());
    let text = |b: &Block| Doc(vec![b.clone()]).text().trim().to_string();
    let blocks = &doc.0;
    assert_eq!(blocks.len(), 4, "verdict, did, outputs, next: {blocks:#?}");
    assert!(matches!(&blocks[0], Block::Paragraph(_)) && text(&blocks[0]) == "The signup form is live on staging.");
    assert!(matches!(&blocks[1], Block::Paragraph(_)) && text(&blocks[1]) == "Built the form and ran the checks.", "no raw Did: label");
    let Block::List { start: None, items } = &blocks[2] else { panic!("the outputs are a list: {:?}", blocks[2]) };
    let names: Vec<String> = items.iter().map(|i| Doc(i.clone()).text().trim().to_string()).collect();
    assert_eq!(names, ["launch-site", "signup.html", "cargo test -p signup", "staging.example.com/signup"], "each output by its name, never a whole path");
    let Block::Paragraph(next) = &blocks[3] else { panic!("Next is its own paragraph, not in the last bullet: {:?}", blocks[3]) };
    assert!(next[0].style.strong && next[0].text.starts_with("Next"), "a bold lead-in: {next:?}");
    assert_eq!(text(&blocks[3]), "Next: point the main site at it.");
    let plain = [data::t("Two pages link to the old domain.\nI can fix both.")];
    let t = nova_kit::Theme::light();
    assert_eq!(super::items::reply_doc(&plain, &t), super::items::message_doc(&plain, &t), "control: a reply in no shape draws as written");
}

/// T3 (08; CHECK T-9): past five products a chip's hover card still opens over that chip, never under it.
#[gpui::test]
fn t3_the_sixth_products_card_opens_over_it(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "site-launch");
    let mut post = Item::message(Who::Pilot(Mark::Lead), "1:01 PM", vec![data::t("Made six pages.")]);
    if let Item::Message { products, .. } = &mut post {
        for k in 0..6 {
            products.push(super::products::file_chip(&format!("/tmp/site/page-{k}.html")).expect("a page"));
        }
    }
    view.update(cx, |v, _| v.set_items(vec![post]));
    frames(cx);
    view.update(cx, |v, cx| {
        v.hover_at = Some((8, 0));
        cx.notify();
    });
    frames(cx);
    let chip = cx.debug_bounds("made-0-5").expect("the sixth chip");
    let card = cx.debug_bounds("link-card").expect("its hover card");
    let mid = |b: gpui::Bounds<gpui::Pixels>| f32::from(b.top() + b.size.height / 2.0);
    assert!((mid(card) - mid(chip)).abs() <= 1.0, "over the chip: {card:?} {chip:?}");
}
