use std::cell::Cell;
use std::sync::{Weak, mpsc};

use serde_json::{Value, json};

use super::*;
use crate::{PageId, Uuid, line::Jobs, log::Sort};
use nova_model::sources::{Print, Seen, Unread};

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
    assert!(start(page.clone(), run, Ask { by: Uuid::nil(), want, limit: LIMIT, alone: None }, false));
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
                "nova.follows(null, false), nova.text() + nova.fields()" => json!("Its words"),
                "nova.source()" => json!({}),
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
    capture_on(want, cut, Value::Null, |_| {})
}

/// `says`: what this page says of itself. `is`: what it is before anybody comes to it.
fn capture_on(want: Want, cut: Cut, says: Value, is: impl FnOnce(&mut crate::line::Board)) -> Answer {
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
                    let result = if params["expression"] == "nova.source()" {
                        json!({"result": {"value": says.clone()}})
                    } else {
                        reply(&page, method, &params, cut)
                    };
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
    page.note(|b| {
        b.title = "Page A".into();
        is(b);
    });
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

const FERRY: &str = "The ferry over the harbour leaves every 20 minutes from the old pier. On Sundays it does not run after \
    eight in the evening. A ticket for one person costs 4 euros and is sold on board.";

/// What this program read on a page at this address, for which the server answered this.
fn read_at(want: Want, address: &str, status: Option<u16>, says: Value) -> Vec<Seen> {
    let answer = capture_on(want, Cut::Never, says, |b| {
        b.log.sends(1, Sort::Page, "GET", "https://harbour.example/way");
        b.log.moves(1, address);
        b.log.answers(1, status, None, false);
        // The line of its request is gone by then.
        (2..300).for_each(|n| b.log.sends(n, Sort::Fetch, "GET", "https://harbour.example/news"));
        b.address = address.into();
    });
    answer.read
}

fn look_at(address: &str, status: Option<u16>, says: Value) -> Seen {
    let mut all = read_at(Want::Look { all: false, picture: false }, address, status, says);
    assert_eq!(all.len(), 1);
    all.remove(0)
}

#[test]
fn what_a_look_read_goes_on_with_what_the_server_answered() {
    let says = json!({"text": FERRY, "dated": "2026-05-14T10:00:00Z", "first": "https://harbour.example/first"});
    let it = look_at("https://harbour.example/ferry?day=1#top", Some(200), says.clone());
    let is = Seen {
        address: "https://harbour.example/ferry?day=1#top".into(),
        title: "Page A".into(),
        status: Some(200),
        dated: "2026-05-14T10:00:00Z".into(),
        first: "https://harbour.example/first".into(),
        print: Print::of(FERRY),
        ..Seen::default()
    };
    assert_eq!(it, is);
    // However much a page that is not there says, it says nothing.
    let it = look_at("https://harbour.example/old", Some(404), says.clone());
    assert_eq!((it.status, it.print.is_empty(), &*it.dated), (Some(404), true, ""));
    let here = Want::Look { all: false, picture: false };
    assert_eq!(read_at(here, "file:///shop/a.html", None, says), [], "a file has no server");
}

#[test]
fn a_page_that_only_asks_who_one_is_or_for_money_was_not_read() {
    let few = "Welcome back. Sign in with the address that you gave us when you came here for the first time.";
    let of = |address: &str, says: Value| look_at(address, Some(200), says).no;
    let plain = "https://club.example/ferry";
    assert_eq!(of(plain, json!({"text": few, "password": true, "asksIn": true})), Some(Unread::SignIn));
    assert_eq!(of("https://club.example/login", json!({"text": few, "asksIn": true})), Some(Unread::SignIn));
    assert_eq!(of(plain, json!({"text": few, "asksIn": true})), None, "a search field that remembers names is no door");
    let long = FERRY.repeat(5);
    assert_eq!(of(plain, json!({"text": long, "password": true, "asksIn": true})), None, "it can be read all the same");
    assert_eq!(of(plain, json!({"text": long, "costs": true})), Some(Unread::Payment));
}

#[test]
fn a_program_says_each_page_that_it_read_once_and_one_that_it_did_not_read_never() {
    let at = |source: &str| {
        read_at(program(source), "https://harbour.example/ferry", Some(200), json!({"text": FERRY})).len()
    };
    assert_eq!(at("say(read()); say(look()); return read()"), 1);
    assert_eq!(at("return 'nothing'"), 0);
    assert_eq!(at("back()"), 1, "what is in sight then it hears by itself");
    let gone = read_at(program("back(); return 'x'"), "https://harbour.example/old", Some(410), Value::Null);
    assert_eq!(gone.iter().map(|it| it.status).collect::<Vec<_>>(), [Some(410)], "that nothing is there counts");
}

/// A page can go on by itself, and the answer for the one before is none for this one.
#[test]
fn an_answer_is_only_for_the_address_that_was_asked_for() {
    let mut log = crate::log::Log::default();
    log.sends(1, Sort::Page, "GET", "https://a.example/old");
    log.moves(1, "https://a.example/new/");
    log.answers(1, Some(404), None, false);
    let of = ["https://a.example/new?page=2#top", "https://a.example/old", "https://a.example/other"]
        .map(|it| log.status(it));
    assert_eq!(of, [Some(404), None, None]);
    log.sends(2, Sort::Page, "GET", "https://a.example/new");
    log.answers(1, Some(200), None, false);
    assert_eq!(log.status("https://a.example/new"), None, "that was the answer for the one before");
}
