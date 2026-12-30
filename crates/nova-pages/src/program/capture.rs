use std::cell::Cell;
use std::sync::{Weak, mpsc};

use serde_json::{Value, json};

use super::*;
use crate::{PageId, Uuid, line::Jobs};

const LIMIT: Duration = Duration::from_secs(10);
const JPEG: &str = "anBlZw==";
const PNG: &str = "cG5n";

#[derive(Clone, Copy, PartialEq)]
enum Cut {
    Never,
    AfterLook,
    AfterShot,
    /// Nobody cuts it, but the page puts its form away in the moment of the picture.
    Swaps,
    /// Nor here, but one frame lets nobody in.
    Shut,
    /// Nor here, on a wide screen with two dots for each point. The picture says how many it has.
    Wide,
}

// Only the fake worker that handled back() arms this callback.
thread_local! {
    static CUT_AFTER_LOOK: Cell<bool> = const { Cell::new(false) };
    static SHOT: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn after_look(line: &Line) {
    if CUT_AFTER_LOOK.replace(false) {
        replace(&line.shared);
    }
}

fn launch(page: &Arc<Shared>, run: u64, want: Want) {
    page.note(|b| {
        (b.open, b.run, b.cut) = (true, run, None);
        b.answers.clear();
        b.lines.clear();
        b.pictures.clear();
        b.did = Default::default();
    });
    assert!(start(page.clone(), run, Ask { by: Uuid::nil(), want, limit: LIMIT }, false));
}

fn replace(page: &Arc<Shared>) {
    assert_eq!(page.board().run, 1);
    let first = answer(page, End::Cut);
    assert_eq!((first.seen, first.now, first.pictures), (None, None, Vec::new()));
    launch(page, 2, Want::Look { all: false, picture: false });
}

pub(crate) fn reply_to(page: &Arc<Shared>, method: &str, params: &Value) -> Value {
    if method == "Runtime.evaluate" && params["expression"] == "nova.wipe()" {
        return json!({"result": {"value": true}});
    }
    reply(page, method, params, Cut::Never)
}

fn reply(page: &Arc<Shared>, method: &str, params: &Value, cut: Cut) -> Value {
    match method {
        "Page.getFrameTree" if cut == Cut::Shut => {
            json!({"frameTree": {"frame": {"id": "main"}, "childFrames": [{"frame": {"id": "shut"}}]}})
        }
        "DOM.getFrameOwner" => json!({"backendNodeId": 7}),
        "Page.createIsolatedWorld" if params["frameId"] == "shut" => json!({}),
        "Page.getFrameTree" => json!({"frameTree": {"frame": {"id": "main"}}}),
        "Page.createIsolatedWorld" => json!({"executionContextId": 1}),
        "Page.getLayoutMetrics" | "Runtime.releaseObjectGroup" => json!({}),
        "DOMSnapshot.captureSnapshot" => json!({"strings": [], "documents": []}),
        "Accessibility.getFullAXTree" => json!({"nodes": []}),
        "Page.captureScreenshot" if cut == Cut::Swaps && !SHOT.replace(true) => json!({"data": PNG}),
        "Page.captureScreenshot" if cut == Cut::Wide => {
            let part = |of: &str, all: f64| params["clip"][of].as_f64().unwrap_or(all);
            let dots = |of: &str, all: f64| (part(of, all) * part("scale", 1.0) * 2.0).round();
            json!({"data": format!("{} x {}", dots("width", 1440.0), dots("height", 900.0))})
        }
        "Page.captureScreenshot" => match params["format"].as_str() {
            Some("jpeg") => json!({"data": JPEG}),
            Some("png") => json!({"data": PNG}),
            _ => panic!("unexpected screenshot format"),
        },
        "Runtime.evaluate" => {
            let value = match params["expression"].as_str().expect("expression") {
                "typeof nova" => json!("object"),
                "nova.secrets([])" => json!([]),
                "nova.rests()" | "nova.cover(true)" => Value::Null,
                "nova.stands()" => json!(false),
                "nova.asksIn()" if cut == Cut::Swaps && !SHOT.get() => json!(true),
                "nova.asksIn()" => json!("https://shop.example/till"),
                "[scrollX, scrollY, innerWidth, innerHeight, devicePixelRatio]" if cut == Cut::Wide => {
                    json!([0, 300, 1440, 900, 2])
                }
                "[scrollX, scrollY, innerWidth, innerHeight, devicePixelRatio]" => json!([0, 0, 800, 600, 1]),
                "nova.cover(false)" => {
                    // Both checks and the screenshot have returned. Cleanup is best effort.
                    if cut == Cut::AfterShot {
                        replace(page);
                    }
                    Value::Null
                }
                other => panic!("unexpected expression {other}"),
            };
            json!({"result": {"value": value}})
        }
        other => panic!("unexpected method {other}"),
    }
}

fn capture(want: Want, cut: Cut) -> Answer {
    let (tx, rx) = mpsc::channel();
    let (ready, waiting) = mpsc::channel();
    let page = Arc::new_cyclic(|weak: &Weak<Shared>| {
        let weak = weak.clone();
        let jobs = Jobs::new(move || {
            let page = weak.upgrade().expect("live page");
            match page.jobs().next().expect("queued job") {
                Job::Go { run: 1, address: None, .. } => {
                    CUT_AFTER_LOOK.set(cut == Cut::AfterLook);
                    page.note(|b| b.begun += 1);
                }
                Job::Call { run: 1, call, method, params, .. } => {
                    let result = reply(&page, method, &params, cut);
                    page.note(|b| {
                        if b.run == 1 {
                            b.answers.insert(call, Ok(result));
                        }
                    });
                }
                // B waits on its first frame until the test cuts it.
                Job::Call { run: 2, method: "Page.getFrameTree", .. } => ready.send(()).expect("B waiting"),
                Job::Over { run, end, .. } => tx.send((run, end)).expect("completion"),
                _ => panic!("unexpected page job"),
            }
        });
        Shared::new(PageId(1), Arc::new(jobs))
    });
    page.note(|b| b.title = "Page A".into());
    launch(&page, 1, want);
    let (run, end) = rx.recv_timeout(LIMIT).expect("A finished");
    assert_eq!(run, 1);
    if matches!(cut, Cut::Never | Cut::Swaps | Cut::Shut | Cut::Wide) {
        assert_eq!(end, End::Done);
        return answer(&page, end);
    }
    assert_eq!(page.board().run, 2, "the cut must have started B before A finished");
    waiting.recv_timeout(LIMIT).expect("B asked for its first frame");
    let second = answer(&page, End::Cut);
    assert_eq!(rx.recv_timeout(LIMIT).expect("B finished").0, 2);
    second
}

fn program(source: &str) -> Want {
    Want::Run { program: source.into(), folder: None }
}

#[test]
fn live_captures_reach_their_own_answer() {
    let look = capture(Want::Look { all: false, picture: true }, Cut::Never);
    assert_eq!(look.seen.as_deref(), Some(JPEG));
    let finished = capture(program("return 'done'"), Cut::Never);
    assert_eq!(finished.seen.as_deref(), Some(JPEG));
    let run = capture(program("back()"), Cut::Never);
    assert!(run.now.as_deref().is_some_and(|text| text.contains("Page A")));
    assert_eq!(run.seen.as_deref(), Some(JPEG));
    let explicit = capture(program("picture()"), Cut::Never);
    assert_eq!(explicit.pictures, [PNG]);
    assert_eq!(explicit.seen, None);
}

/// It had all 2880 x 1800 dots of the screen, and an agent pays for each of them.
#[test]
fn a_picture_of_a_page_on_a_wide_screen_has_no_side_with_more_than_1568_dots() {
    assert_eq!(capture(program("picture()"), Cut::Wide).pictures, ["1568 x 980"]);
}

/// Whoever does not know says that one signs in there.
#[test]
fn a_form_that_goes_in_that_moment_and_a_frame_that_lets_nobody_in_count_as_a_sign_in() {
    let all = [Cut::Never, Cut::Swaps, Cut::Shut].map(|how| capture(program("picture()"), how).sign_in);
    assert_eq!(all, [Some(false), Some(true), Some(true)]);
}

#[test]
fn a_cut_look_cannot_supply_the_next_shot() {
    let second = capture(Want::Look { all: false, picture: true }, Cut::AfterShot);
    assert_eq!(second.seen, None);
}

#[test]
fn a_cut_program_cannot_supply_the_next_shot() {
    let second = capture(program("return 'done'"), Cut::AfterShot);
    assert_eq!(second.seen, None);
}

#[test]
fn a_cut_program_cannot_supply_the_next_view() {
    let second = capture(program("back()"), Cut::AfterLook);
    assert_eq!(second.now, None);
}

#[test]
fn a_cut_picture_cannot_reach_the_next_answer() {
    let second = capture(program("picture()"), Cut::AfterShot);
    assert!(second.pictures.is_empty(), "B received {:?}", second.pictures);
}
